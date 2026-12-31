use std::time::Duration;

use gpui::{Rems, rems};
use gpui_base::{Easing, Spring};

/// Semantic motion policy shared by styled components.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MotionTokens {
    pub duration_instant: Duration,
    pub duration_fast: Duration,
    pub duration_normal: Duration,
    pub duration_slow: Duration,
    pub easing_enter: Easing,
    pub easing_exit: Easing,
    pub easing_move: Easing,
    pub spring_control: Spring,
    pub spring_move: Spring,
    pub distance_short: Rems,
    pub distance_medium: Rems,
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self {
            duration_instant: Duration::ZERO,
            duration_fast: Duration::from_millis(120),
            duration_normal: Duration::from_millis(180),
            duration_slow: Duration::from_millis(280),
            easing_enter: Easing::cubic_bezier(0.16, 1.0, 0.3, 1.0)
                .expect("static enter curve is valid"),
            easing_exit: Easing::cubic_bezier(0.4, 0.0, 1.0, 1.0)
                .expect("static exit curve is valid"),
            easing_move: Easing::cubic_bezier(0.2, 0.0, 0.0, 1.0)
                .expect("static move curve is valid"),
            spring_control: Spring::new(Duration::from_millis(180)),
            spring_move: Spring::new(Duration::from_millis(280))
                .with_damping(0.85)
                .with_epsilon(0.1),
            distance_short: rems(0.25),
            distance_medium: rems(0.5),
        }
    }
}

impl MotionTokens {
    /// Picks the easing policy shared by the kit's controls. Keeping it here
    /// means a setting change reaches every component (switches, dialogs,
    /// tabs, sliders) without touching each call site.
    pub fn apply_curve(&mut self, curve: &str) {
        let base = Self::default();
        match curve {
            "linear" => {
                self.easing_enter = Easing::Linear;
                self.easing_exit = Easing::Linear;
                self.easing_move = Easing::Linear;
                self.spring_control = base.spring_control.with_damping(1.0);
                self.spring_move = base.spring_move.with_damping(1.0);
            }
            "quick" => {
                self.duration_fast = Duration::from_millis(80);
                self.duration_normal = Duration::from_millis(120);
                self.duration_slow = Duration::from_millis(180);
                self.easing_enter = Easing::cubic_bezier(0.2, 0.9, 0.3, 1.0)
                    .expect("static enter curve is valid");
                self.easing_exit = Easing::cubic_bezier(0.3, 0.0, 0.7, 0.4)
                    .expect("static exit curve is valid");
                self.easing_move = Easing::cubic_bezier(0.25, 0.0, 0.2, 1.0)
                    .expect("static move curve is valid");
                self.spring_control = Spring::new(Duration::from_millis(120));
                self.spring_move = Spring::new(Duration::from_millis(170))
                    .with_damping(0.92)
                    .with_epsilon(0.1);
            }
            "spring" => {
                self.easing_enter = Easing::cubic_bezier(0.34, 1.42, 0.64, 1.0)
                    .expect("static enter curve is valid");
                self.easing_exit = Easing::cubic_bezier(0.36, 0.0, 0.66, -0.3)
                    .expect("static exit curve is valid");
                self.easing_move = Easing::cubic_bezier(0.22, 1.0, 0.36, 1.0)
                    .expect("static move curve is valid");
                self.spring_control = Spring::new(Duration::from_millis(320))
                    .with_damping(0.62)
                    .with_epsilon(0.05);
                self.spring_move = Spring::new(Duration::from_millis(420))
                    .with_damping(0.62)
                    .with_epsilon(0.05);
            }
            _ => {
                self.duration_fast = base.duration_fast;
                self.duration_normal = base.duration_normal;
                self.duration_slow = base.duration_slow;
                self.easing_enter = base.easing_enter;
                self.easing_exit = base.easing_exit;
                self.easing_move = base.easing_move;
                self.spring_control = base.spring_control;
                self.spring_move = base.spring_move;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_and_pixel_springs_use_unit_appropriate_tolerances() {
        let motion = MotionTokens::default();

        assert!(motion.spring_control.epsilon() < 0.01);
        assert_eq!(motion.spring_move.epsilon(), 0.1);
    }
}
