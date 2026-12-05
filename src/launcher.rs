use std::{
    fmt::Write as _,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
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
            let unit = scope_unit_name(&desktop_file);
            spawn(argv, gpu, Some(unit), &desktop_file);
        });
    if let Err(error) = launcher {
        log::warn!("could not start the launcher thread: {error}");
    }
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
    let mut name = String::with_capacity(app_id.len() + 32);
    name.push_str("app-crownos-");
    for ch in app_id.chars() {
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
            .arg(format!("--unit={unit}"))
            .arg("--");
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
}
