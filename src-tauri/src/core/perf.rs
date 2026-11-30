//! Timing lines for the perf pass (kinetra-private `docs/PERF_PASS_PLAN.md`, phase 0).
//!
//! [`Phases`] times a sequence of named steps and formats them as ONE log line, e.g.
//! `open project: 41.2 ms (install 30.1, flows 6.0, server 3.2)`; steps under
//! [`SHOWN_STEP_MS`] are left out of the list (they still count in the total). Startup and
//! project open always write their line (a few `Instant::now()` calls); the detailed records
//! (every IPC call, page switches, preview loads) exist only in perf mode, [`enabled`]
//! (`KINETRA_PERF=1`), so a normal run pays nothing for them.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Steps shorter than this are not named in the line.
pub const SHOWN_STEP_MS: f64 = 1.0;

/// Perf mode: `KINETRA_PERF=1` in the environment (read once).
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("KINETRA_PERF").is_ok_and(|v| v == "1"))
}

/// Milliseconds with one decimal.
pub fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10_000.0).round() / 10.0
}

/// A run of named steps, timed back to back from [`Phases::start`].
#[derive(Debug)]
pub struct Phases {
    start: Instant,
    last: Instant,
    steps: Vec<(&'static str, Duration)>,
}

impl Phases {
    pub fn start() -> Self {
        let now = Instant::now();
        Self {
            start: now,
            last: now,
            steps: Vec::new(),
        }
    }

    /// Ends the current step (the time since the previous step, or the start) as `name`.
    pub fn step(&mut self, name: &'static str) {
        let now = Instant::now();
        self.steps.push((name, now - self.last));
        self.last = now;
    }

    /// From the start to the end of the last step.
    pub fn total(&self) -> Duration {
        self.last - self.start
    }

    /// `"<what>: <total> ms (<step> <ms>, …)"`, naming the steps of at least
    /// [`SHOWN_STEP_MS`]; without such steps, just the total.
    pub fn line(&self, what: &str) -> String {
        let shown: Vec<String> = self
            .steps
            .iter()
            .filter(|(_, d)| ms(*d) >= SHOWN_STEP_MS)
            .map(|(n, d)| format!("{n} {:.1}", ms(*d)))
            .collect();
        let total = format!("{what}: {:.1} ms", ms(self.total()));
        if shown.is_empty() {
            total
        } else {
            format!("{total} ({})", shown.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(steps: &[(&'static str, u64)]) -> Phases {
        let start = Instant::now();
        let mut last = start;
        let mut out = Vec::new();
        for (n, us) in steps {
            let d = Duration::from_micros(*us);
            out.push((*n, d));
            last += d;
        }
        Phases {
            start,
            last,
            steps: out,
        }
    }

    #[test]
    fn the_line_names_steps_of_a_millisecond_or_more() {
        let p = with(&[("open file", 400), ("install", 30_100), ("flows", 6_049)]);
        assert_eq!(
            p.line("open project"),
            "open project: 36.5 ms (install 30.1, flows 6.0)"
        );
    }

    #[test]
    fn without_long_steps_only_the_total() {
        let p = with(&[("a", 200), ("b", 300)]);
        assert_eq!(p.line("x"), "x: 0.5 ms");
    }

    #[test]
    fn steps_add_up_to_the_total() {
        let mut p = Phases::start();
        p.step("one");
        p.step("two");
        let sum: Duration = p.steps.iter().map(|(_, d)| *d).sum();
        assert_eq!(sum, p.total());
    }
}
