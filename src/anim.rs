//! Shared easing for short, decelerating motion.

/// Decelerating curve used for fades and small colour transitions.
pub fn cubic_out(t: f32) -> f32 {
    egui::emath::easing::cubic_out(t.clamp(0.0, 1.0))
}
