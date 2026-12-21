//! Shared easing, damped spring physics, and staggered micro-motion helpers.

use egui::{Color32, Context, Id};

/// Decelerating curve used for fades and small colour transitions.
pub fn cubic_out(t: f32) -> f32 {
    egui::emath::easing::cubic_out(t.clamp(0.0, 1.0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringConfig {
    /// Crisp interactive response for tabs, segmented pills, switches, and hover washes.
    pub const SNAPPY: Self = Self {
        stiffness: 520.0,
        damping: 32.0,
    };
    /// A touch more overshoot, for confirmation pops and the restore spin.
    pub const BOUNCY: Self = Self {
        stiffness: 420.0,
        damping: 27.0,
    };
    /// Fluid interpolation for live preview metrics, colours, and numeric readouts.
    pub const SMOOTH: Self = Self {
        stiffness: 240.0,
        damping: 30.0,
    };
}

/// Longest first step (seconds) after a spring has been at rest.
const FIRST_STEP: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, Debug)]
pub struct SpringState {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub last_time: f64,
}

impl SpringState {
    pub fn settled(value: f32, now: f64) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            last_time: now,
        }
    }

    /// Advance the damped harmonic oscillator toward `target` at `now`.
    /// Returns `true` while motion is still active and needs another frame.
    pub fn step(&mut self, target: f32, now: f64, cfg: SpringConfig, instant: bool) -> bool {
        if instant || !target.is_finite() || !self.value.is_finite() {
            let resolved = if target.is_finite() { target } else { 0.0 };
            self.value = resolved;
            self.velocity = 0.0;
            self.target = resolved;
            self.last_time = now;
            return false;
        }
        // egui is reactive: between interactions no frame is painted, so the time since
        // the last step is idle time, not motion. A spring leaving rest starts gently.
        let leaving_rest = self.velocity == 0.0 && self.value == self.target;
        self.target = target;
        let raw_dt = if now > self.last_time {
            (now - self.last_time) as f32
        } else {
            0.0
        };
        self.last_time = now;
        let dt = raw_dt.clamp(0.0, if leaving_rest { FIRST_STEP } else { 0.05 });
        if dt > 0.0 {
            let steps = ((dt / (1.0 / 120.0)).ceil() as usize).clamp(1, 8);
            let h = dt / steps as f32;
            for _ in 0..steps {
                let acc = -cfg.stiffness * (self.value - target) - cfg.damping * self.velocity;
                self.velocity += acc * h;
                self.value += self.velocity * h;
            }
        }
        if (self.value - target).abs() < 0.001 && self.velocity.abs() < 0.01 {
            self.value = target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Drive a stateful damped spring stored in `egui`'s temporary data map.
/// Requests a repaint only while the spring has not yet settled.
pub fn spring_value(ctx: &Context, id: Id, target: f32, cfg: SpringConfig, instant: bool) -> f32 {
    let now = ctx.input(|i| i.time);
    let mut state = ctx
        .data(|data| data.get_temp::<SpringState>(id))
        .unwrap_or_else(|| SpringState::settled(target, now));
    let moving = state.step(target, now, cfg, instant);
    ctx.data_mut(|data| data.insert_temp(id, state));
    if moving {
        ctx.request_repaint();
    }
    state.value
}

/// Smoothly interpolate a `Color32` channel-by-channel using a spring.
pub fn spring_color(
    ctx: &Context,
    id: Id,
    target: Color32,
    cfg: SpringConfig,
    instant: bool,
) -> Color32 {
    if instant {
        // Keep stored spring channels synchronized on instant transitions.
        for (channel, byte) in target.to_array().into_iter().enumerate() {
            let _ = spring_value(ctx, id.with(channel), f32::from(byte), cfg, true);
        }
        return target;
    }
    let [r, g, b, a] = target.to_array();
    let ch = |channel: usize, byte: u8| {
        spring_value(ctx, id.with(channel), f32::from(byte), cfg, false)
            .clamp(0.0, 255.0)
            .round() as u8
    };
    Color32::from_rgba_unmultiplied(ch(0, r), ch(1, g), ch(2, b), ch(3, a))
}

/// Staggered decelerating progress (`0.0..=1.0`) for item `index`.
pub fn stagger_progress(elapsed: f32, index: usize, step_s: f32, duration_s: f32) -> f32 {
    if duration_s <= 0.0 {
        return if elapsed >= index as f32 * step_s {
            1.0
        } else {
            0.0
        };
    }
    cubic_out((elapsed - index as f32 * step_s) / duration_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target_and_stops_when_settled() {
        let mut s = SpringState::settled(0.0, 0.0);
        let mut t = 0.0;
        let mut active = true;
        for _ in 0..120 {
            t += 1.0 / 60.0;
            active = s.step(1.0, t, SpringConfig::SNAPPY, false);
            if !active {
                break;
            }
        }
        assert!(!active);
        assert_eq!(s.value, 1.0);
        assert_eq!(s.velocity, 0.0);
        assert!(!s.step(1.0, t + 0.5, SpringConfig::SNAPPY, false));
    }

    #[test]
    fn idle_time_never_leaks_into_the_first_frame_of_motion() {
        for cfg in [
            SpringConfig::SNAPPY,
            SpringConfig::BOUNCY,
            SpringConfig::SMOOTH,
        ] {
            let mut fresh = SpringState::settled(0.0, 0.0);
            fresh.step(1.0, f64::from(FIRST_STEP), cfg, false);
            let mut idle = SpringState::settled(0.0, 0.0);
            assert!(idle.step(1.0, 5.0, cfg, false));
            assert!((idle.value - fresh.value).abs() < 1e-6);
            assert!(idle.value > 0.0 && idle.value < 0.05, "{}", idle.value);
        }
    }

    #[test]
    fn overshoot_stays_slight() {
        for (cfg, limit) in [
            (SpringConfig::SNAPPY, 1.06),
            (SpringConfig::BOUNCY, 1.09),
            (SpringConfig::SMOOTH, 1.01),
        ] {
            let mut s = SpringState::settled(0.0, 0.0);
            let mut peak = 0.0_f32;
            for frame in 1..240 {
                s.step(1.0, f64::from(frame) / 144.0, cfg, false);
                peak = peak.max(s.value);
            }
            assert!(peak < limit, "{cfg:?} peaked at {peak}");
        }
    }

    #[test]
    fn changing_target_mid_flight_preserves_momentum() {
        let mut s = SpringState::settled(0.0, 0.0);
        assert!(s.step(1.0, 0.016, SpringConfig::SNAPPY, false));
        assert!(s.step(1.0, 0.032, SpringConfig::SNAPPY, false));
        let vel_before = s.velocity;
        assert!(vel_before > 0.0);
        assert!(s.step(0.0, 0.048, SpringConfig::SNAPPY, false));
        assert!(s.target == 0.0);
        // Momentum prevented an immediate jump to 0 and decelerates smoothly.
        assert!(s.value > 0.0 && s.velocity < vel_before);
    }

    #[test]
    fn instant_mode_snaps_immediately_with_zero_velocity() {
        let mut s = SpringState::settled(0.0, 0.0);
        assert!(s.step(10.0, 0.016, SpringConfig::BOUNCY, false));
        assert!(!s.step(2.5, 0.032, SpringConfig::BOUNCY, true));
        assert_eq!(s.value, 2.5);
        assert_eq!(s.velocity, 0.0);
        assert_eq!(s.target, 2.5);
    }

    #[test]
    fn spring_value_stops_requesting_repaints_once_settled() {
        let ctx = Context::default();
        let id = Id::unique("anim-test-spring");
        let mut time = 0.0;
        let mut val = 0.0;
        for step in 0..90 {
            time += 1.0 / 60.0;
            let target = if step == 0 { 0.0 } else { 1.0 };
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    val = spring_value(ui.ctx(), id, target, SpringConfig::SNAPPY, false);
                },
            );
            out.textures_delta.clear();
        }
        assert_eq!(val, 1.0);
        let mut settled = ctx.run_ui(
            egui::RawInput {
                time: Some(time + 0.1),
                ..Default::default()
            },
            |ui| {
                let v = spring_value(ui.ctx(), id, 1.0, SpringConfig::SNAPPY, false);
                assert_eq!(v, 1.0);
            },
        );
        settled.textures_delta.clear();
        assert_eq!(
            settled.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            std::time::Duration::MAX
        );
    }

    #[test]
    fn stagger_progress_is_monotonic_and_bounded() {
        assert_eq!(stagger_progress(0.0, 1, 0.016, 0.12), 0.0);
        let a = stagger_progress(0.05, 0, 0.016, 0.12);
        let b = stagger_progress(0.05, 1, 0.016, 0.12);
        let c = stagger_progress(0.05, 2, 0.016, 0.12);
        assert!(a > b && b > c);
        assert_eq!(stagger_progress(1.0, 8, 0.016, 0.12), 1.0);
    }
}
