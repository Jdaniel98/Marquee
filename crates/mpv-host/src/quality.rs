//! Render quality that adapts to the GPU.
//!
//! mpv's default renderer settings look best but can be too heavy for weak
//! GPUs: on an Intel MacBook Air, a 4K HDR clip drew 20 of 60 fps by
//! default and 61 with mpv's `fast` profile. The host picks a starting
//! level by chip, and [`DropMonitor`] steps down to `fast` mid-playback if
//! frames keep dropping anyway.

use std::time::{Duration, Instant};

/// How the renderer is set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// mpv's defaults.
    Default,
    /// mpv's `fast` profile: bilinear scaling, no dithering or HDR peak
    /// detection.
    Fast,
    /// mpv's `high-quality` profile.
    High,
}

impl Quality {
    /// The mpv profile to apply, if any.
    pub fn profile(self) -> Option<&'static str> {
        match self {
            Quality::Default => None,
            Quality::Fast => Some("fast"),
            Quality::High => Some("high-quality"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Quality::Default => "default",
            Quality::Fast => "fast",
            Quality::High => "high",
        }
    }
}

/// Ignore drops this long after a file starts or playback resumes, while
/// caches and the decoder warm up.
const WARMUP: Duration = Duration::from_secs(3);
/// Length of each measuring window.
const WINDOW: Duration = Duration::from_secs(5);
/// Dropped frames in one window that count as struggling (2 per second).
const MAX_DROPS: i64 = 10;

/// Watches the output's dropped-frame counter and says when to step down.
#[derive(Debug)]
pub struct DropMonitor {
    /// Set while playing: when measuring may start, and the window's start
    /// and baseline counter.
    started: Option<Instant>,
    window: Option<(Instant, i64)>,
}

impl Default for DropMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl DropMonitor {
    pub fn new() -> Self {
        Self {
            started: None,
            window: None,
        }
    }

    /// Feed one observation. `playing` means a file is loaded and neither
    /// paused nor buffering. Returns true once, when the player should step
    /// down.
    pub fn observe(&mut self, now: Instant, playing: bool, drops: Option<i64>) -> bool {
        let Some(drops) = drops.filter(|_| playing) else {
            // Stopped measuring; start over with a fresh warm-up next time.
            self.started = None;
            self.window = None;
            return false;
        };
        let started = *self.started.get_or_insert(now);
        if now.duration_since(started) < WARMUP {
            return false;
        }
        let (since, base) = *self.window.get_or_insert((now, drops));
        if drops < base {
            // Counter reset (new file): restart the window.
            self.window = Some((now, drops));
            return false;
        }
        if drops - base >= MAX_DROPS {
            self.window = None;
            return true;
        }
        if now.duration_since(since) >= WINDOW {
            self.window = Some((now, drops));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn ignores_startup_drops() {
        let t0 = Instant::now();
        let mut m = DropMonitor::new();
        assert!(!m.observe(t0, true, Some(0)));
        assert!(
            !m.observe(at(t0, 1000), true, Some(29)),
            "drops during warm-up don't count"
        );
        assert!(!m.observe(at(t0, 3000), true, Some(29)));
        assert!(
            !m.observe(at(t0, 9000), true, Some(31)),
            "2 drops in a window is fine"
        );
    }

    #[test]
    fn steps_down_on_sustained_drops() {
        let t0 = Instant::now();
        let mut m = DropMonitor::new();
        m.observe(t0, true, Some(0));
        m.observe(at(t0, 3000), true, Some(5));
        assert!(!m.observe(at(t0, 4000), true, Some(9)));
        assert!(m.observe(at(t0, 5000), true, Some(15)));
    }

    #[test]
    fn pausing_and_new_files_reset() {
        let t0 = Instant::now();
        let mut m = DropMonitor::new();
        m.observe(t0, true, Some(0));
        m.observe(at(t0, 3000), true, Some(0));
        assert!(!m.observe(at(t0, 3500), false, Some(50)), "paused");
        assert!(
            !m.observe(at(t0, 4000), true, Some(60)),
            "warm-up again after resuming"
        );
        m.observe(at(t0, 7000), true, Some(60));
        assert!(
            !m.observe(at(t0, 7500), true, Some(0)),
            "counter reset by a new file"
        );
        assert!(!m.observe(at(t0, 8000), true, Some(5)));
    }

    #[test]
    fn profiles() {
        assert_eq!(Quality::Fast.profile(), Some("fast"));
        assert_eq!(Quality::Default.profile(), None);
    }
}
