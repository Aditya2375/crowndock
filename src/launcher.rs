use std::{
    fmt::Write as _,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::desktop_entry::{self, DesktopEntry};

static SCOPE_SERIAL: AtomicU64 = AtomicU64::new(0);

/// Starts the application `desktop_file` describes, off the UI thread and in a systemd scope of
/// its own, so the compositor's dmemcg integration can hand device memory to it when it is
/// focused. `setsid --fork` returns at once, so the app outlives the dock and is never left
/// behind as the dock's zombie.
pub fn launch(desktop_file: PathBuf) {
    let launcher = std::thread::Builder::new()
        .name("crowndock-launch".into())
        .spawn(move || {
            let command = DesktopEntry::read(&desktop_file)
                .map(|entry| entry.command().map(|argv| (argv, entry.gpu)));
            let Ok(Some((argv, gpu))) = command else {
                log::warn!("{} has nothing to run", desktop_file.display());
                return;
            };
            let unit = scopes_available().then(|| scope_unit_name(&desktop_file));
            if unit.is_none() {
                log::info!("no user manager or no systemd-run; launching without scopes");
            }
            spawn(argv, gpu, unit, &desktop_file);
        });
    if let Err(error) = launcher {
        log::warn!("could not start the launcher thread: {error}");
    }
}

/// Whether this session can start scopes at all. `setsid --fork` reports success as soon as it
/// forks, so a `systemd-run` failure further down is invisible and the app never starts: without
/// the user bus (no manager running) or without the binary, go straight to the unscoped launch
/// instead. Checked once; a session cannot gain a manager mid-run.
fn scopes_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let bus = std::env::var_os("XDG_RUNTIME_DIR")
            .map(|dir| PathBuf::from(dir).join("bus").exists())
            .unwrap_or(false);
        let binary = Command::new("systemd-run")
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok();
        bus && binary
    })
}

/// The running systemd's major version, when scopes are available. From systemd 255,
/// `systemd-run --scope` expands `$` references in the command line unless told not to; older
/// releases do not know the flag, so it only goes out when accepted.
fn systemd_version() -> Option<u32> {
    static VERSION: OnceLock<Option<u32>> = OnceLock::new();
    *VERSION.get_or_init(|| {
        let output = Command::new("systemd-run").arg("--version").output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.split_whitespace().nth(1)?.parse().ok()
    })
}

/// Builds the scope unit name for one launch, `app-crownos-<app-id>-<pid>-<serial>`, from the
/// app_id the app's windows are expected to set. Anything systemd does not allow in a unit name
/// becomes a dash.
fn scope_unit_name(desktop_file: &std::path::Path) -> String {
    let fallback = desktop_file
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".into());
    let app_id = desktop_entry::app_id(desktop_file).unwrap_or(fallback);
    // systemd caps a unit name at 256 bytes including the ".scope" it appends; keep the id short
    // enough for the prefix, pid and serial. Sanitized characters are ASCII, so this is bytes.
    const APP_ID_CAP: usize = 200;
    let mut name = String::with_capacity(APP_ID_CAP + 32);
    name.push_str("app-crownos-");
    for ch in app_id.chars().take(APP_ID_CAP) {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-') {
            name.push(ch);
        } else {
            name.push('-');
        }
    }
    let serial = SCOPE_SERIAL.fetch_add(1, Ordering::Relaxed);
    let _ = write!(name, "-{}-{serial}", std::process::id());
    name
}

fn spawn(argv: Vec<String>, gpu: crate::util::non_default_gpu::GpuPreference, unit: Option<String>, desktop_file: &std::path::Path) {
    let desktop_file = desktop_file.to_path_buf();
    let mut command = Command::new("setsid");
    command.arg("--fork");
    if let Some(unit) = &unit {
        command
            .arg("systemd-run")
            .arg("--user")
            .arg("--scope")
            .arg("--quiet")
            .arg("--collect")
            .arg(format!("--unit={unit}"));
        if systemd_version().is_some_and(|version| version >= 255) {
            command.arg("--expand-environment=no");
        }
        command.arg("--");
    }
    command
        .args(&argv)
        .envs(gpu.environment().iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match command.status() {
        Ok(status) if unit.is_none() || status.success() => {}
        Ok(status) => {
            log::warn!("systemd-run {argv:?}: {status}; starting without a scope");
            spawn(argv, gpu, None, &desktop_file);
        }
        Err(error) if unit.is_some() => {
            log::warn!("systemd-run {argv:?}: {error}; starting without a scope");
            spawn(argv, gpu, None, &desktop_file);
        }
        Err(error) => {
            log::warn!("launch {}: {error}", desktop_file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scope_name_carries_the_sanitized_app_id() {
        let directory = std::env::temp_dir().join(format!("crowndock-scope-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let desktop_file = directory.join("org.example.Files.desktop");
        std::fs::write(
            &desktop_file,
            "[Desktop Entry]\nName=Files\nExec=files\nStartupWMClass=org.example.Files\n",
        )
        .unwrap();
        let name = scope_unit_name(&desktop_file);
        std::fs::remove_dir_all(&directory).ok();
        assert!(name.starts_with("app-crownos-org.example.Files-"));
    }

    #[test]
    fn the_scope_name_falls_back_to_the_file_stem_and_never_repeats() {
        let desktop_file = std::path::Path::new("/nonexistent/Weird App.desktop");
        let first = scope_unit_name(desktop_file);
        assert!(first.starts_with("app-crownos-Weird-App-"));
        assert_ne!(first, scope_unit_name(desktop_file));
    }

    #[test]
    fn the_scope_name_stays_within_systemds_limit() {
        let long = format!("/nonexistent/{}.desktop", "a".repeat(240));
        let name = scope_unit_name(std::path::Path::new(&long));
        assert!(name.len() + ".scope".len() <= 256, "{name} is too long");
    }
}
