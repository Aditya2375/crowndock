//! The mark of an app that has windows on an agent workspace: a window dot in the agent glow,
//! hero pink to sweep blue, on a soft halo of the same colours.

use crownui::{
    ext::{Kind, Paint},
    kit::GradientStops,
    prelude::{CornerRadii, Element, Point, Rect, Styled, canvas, rgb},
};

const AGENT_GLOW: GradientStops = GradientStops::new(rgb(0xf32462), rgb(0x2483ff));
const HALO_BLUR: f32 = 2.5;
const HALO_ALPHA: f32 = 0.7;

/// The agent dot, `width` by `height`, with its halo spread around it.
pub fn agent_dot(width: f32, height: f32) -> Element<impl Kind> {
    canvas(|_, bounds, list| {
        let dot = Rect::new(Point::ZERO, bounds);
        let radii = CornerRadii::uniform(bounds.height / 2.0);
        let halo = Paint {
            blur: Some(HALO_BLUR),
            ..AGENT_GLOW.fade(HALO_ALPHA).horizontal(0.0, bounds.width)
        };
        list.fill(dot, radii, halo);
        list.fill(dot, radii, AGENT_GLOW.horizontal(0.0, bounds.width));
    })
    .w(width)
    .h(height)
}
