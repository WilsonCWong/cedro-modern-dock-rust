//! Discreet mode idle tracking, independent of UI timers or the OS.

use std::time::{Duration, Instant};

#[derive(Default, Debug)]
pub struct DiscreetModeState {
    idle_since: Option<Instant>,
}

impl DiscreetModeState {
    pub fn new() -> Self {
        DiscreetModeState { idle_since: None }
    }

    /// Returns true when the dock has been idle (no interaction) for at least
    /// the configured delay (clamped to 0..=1000 ms). Any interaction or a
    /// disabled mode resets the idle timer.
    pub fn update(&mut self, enabled: bool, interacting: bool, delay_milliseconds: i64, now: Instant) -> bool {
        if !enabled || interacting {
            self.reset();
            return false;
        }
        let since = *self.idle_since.get_or_insert(now);
        let delay = delay_milliseconds.clamp(0, 1000) as u64;
        now.saturating_duration_since(since) >= Duration::from_millis(delay)
    }

    pub fn reset(&mut self) {
        self.idle_since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(base: Instant, m: u64) -> Instant {
        base + Duration::from_millis(m)
    }

    #[test]
    fn waits_for_uninterrupted_idle_delay() {
        let mut s = DiscreetModeState::new();
        let t = Instant::now();
        assert!(!s.update(true, false, 300, t));
        assert!(!s.update(true, false, 300, ms(t, 299)));
        assert!(s.update(true, false, 300, ms(t, 300)));
        assert!(s.update(true, false, 300, ms(t, 5000)));
    }

    #[test]
    fn interaction_wakes_and_restarts_delay() {
        let mut s = DiscreetModeState::new();
        let t = Instant::now();
        s.update(true, false, 300, t);
        assert!(s.update(true, false, 300, ms(t, 1000)));
        assert!(!s.update(true, true, 300, ms(t, 1000)));
        assert!(!s.update(true, false, 300, ms(t, 2000)));
        assert!(!s.update(true, false, 300, ms(t, 2299)));
        assert!(s.update(true, false, 300, ms(t, 2300)));
    }

    #[test]
    fn disabling_resets_pending_idle_time() {
        let mut s = DiscreetModeState::new();
        let t = Instant::now();
        s.update(true, false, 300, t);
        assert!(!s.update(false, false, 300, ms(t, 1000)));
        assert!(!s.update(true, false, 300, ms(t, 2000)));
        assert!(s.update(true, false, 300, ms(t, 2300)));
        s.reset();
        assert!(!s.update(true, false, 300, ms(t, 3000)));
    }

    #[test]
    fn zero_delay_still_keeps_interacting_dock_awake() {
        let mut s = DiscreetModeState::new();
        let t = Instant::now();
        assert!(!s.update(true, true, 0, t));
        assert!(s.update(true, false, 0, t));
    }
}
