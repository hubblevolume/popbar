//! Shared easing for the interface motion.
//!
//! The interface follows the macOS feel: short, soft, and with a little
//! overshoot on things that appear or move — never a linear slide.

/// Decelerating curve used for fades and small colour transitions.
pub fn cubic_out(t: f32) -> f32 {
    egui::emath::easing::cubic_out(t.clamp(0.0, 1.0))
}

/// Overshoots a little before settling, like a light spring. `0 → 1`.
pub fn spring_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    // easeOutBack, softened so controls never visibly wobble.
    let c1 = 1.15_f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}
