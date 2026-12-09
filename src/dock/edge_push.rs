//! Intent at the screen edge, read from relative-pointer motion. The edge stops the pointer, but
//! relative motion still reports how hard it pushes down and how far it slides along.

use crownui::prelude::Vector;

/// Sliding this far along the edge in one motion is passing through, not pushing.
const SLIDE_DISTANCE: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeIntent {
    /// The pointer pushed past the threshold: show the dock now.
    Push,
    /// The pointer slid along the edge: start the dwell again.
    Slide,
    /// Not enough to decide yet.
    Undecided,
}

/// The downward push added up since the last slide or reveal.
#[derive(Debug, Default)]
pub struct EdgePush {
    pushed: f32,
}

impl EdgePush {
    pub fn follow(&mut self, delta: Vector, threshold: f32) -> EdgeIntent {
        if delta.x.abs() > SLIDE_DISTANCE {
            self.pushed = 0.0;
            return EdgeIntent::Slide;
        }
        if delta.y <= 0.0 {
            return EdgeIntent::Undecided;
        }
        self.pushed += delta.y;
        if self.pushed < threshold {
            return EdgeIntent::Undecided;
        }
        self.pushed = 0.0;
        EdgeIntent::Push
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THRESHOLD: f32 = 40.0;

    #[test]
    fn pushes_add_up_to_the_threshold() {
        let mut edge = EdgePush::default();
        let down = Vector::new(0.0, 15.0);
        assert_eq!(edge.follow(down, THRESHOLD), EdgeIntent::Undecided);
        assert_eq!(edge.follow(down, THRESHOLD), EdgeIntent::Undecided);
        assert_eq!(edge.follow(down, THRESHOLD), EdgeIntent::Push);
        assert_eq!(edge.follow(down, THRESHOLD), EdgeIntent::Undecided);
    }

    #[test]
    fn a_slide_starts_the_count_again() {
        let mut edge = EdgePush::default();
        assert_eq!(
            edge.follow(Vector::new(0.0, 30.0), THRESHOLD),
            EdgeIntent::Undecided
        );
        assert_eq!(
            edge.follow(Vector::new(8.0, 2.0), THRESHOLD),
            EdgeIntent::Slide
        );
        assert_eq!(
            edge.follow(Vector::new(0.0, 30.0), THRESHOLD),
            EdgeIntent::Undecided
        );
    }

    #[test]
    fn upward_motion_is_not_a_push() {
        let mut edge = EdgePush::default();
        assert_eq!(
            edge.follow(Vector::new(0.0, -50.0), THRESHOLD),
            EdgeIntent::Undecided
        );
        assert_eq!(
            edge.follow(Vector::new(0.0, 39.0), THRESHOLD),
            EdgeIntent::Undecided
        );
    }
}
