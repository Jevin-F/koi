//! Holding back ctrl-c while a shell starts.
//!
//! When a program reports that it is gone, a shell may be starting in its
//! place. An interrupt reaching that shell while it reads its startup files
//! aborts them, so it comes up without the user's setup. Interrupts are held
//! back until the shell reads input, which it shows by turning on bracketed
//! paste, or until [`LIMIT`] passes for a shell that never does.

use std::time::{Duration, Instant};

/// Longest time interrupts are held back.
const LIMIT: Duration = Duration::from_secs(3);

/// The byte ctrl-c sends.
const INTERRUPT: &[u8] = b"\x03";

/// Whether typed interrupts are held back.
#[derive(Debug, Default)]
pub struct InterruptHold {
    /// When holding started; `None` while interrupts pass.
    since: Option<Instant>,
}

impl InterruptHold {
    /// Updates the hold after a piece of output: `program_gone` says whether
    /// it reported a program gone, `reading_input` whether bracketed paste is
    /// on once it is processed.
    pub fn after_output(&mut self, program_gone: bool, reading_input: bool, now: Instant) {
        if reading_input {
            self.since = None;
        } else if program_gone {
            self.since = Some(now);
        }
    }

    /// Whether `input` is an interrupt to drop.
    pub fn holds(&self, input: &[u8], now: Instant) -> bool {
        input == INTERRUPT
            && self
                .since
                .is_some_and(|since| now.duration_since(since) < LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupts_pass_until_a_program_is_gone() {
        let now = Instant::now();
        let mut hold = InterruptHold::default();
        assert!(!hold.holds(INTERRUPT, now));
        hold.after_output(false, false, now);
        assert!(!hold.holds(INTERRUPT, now));
        hold.after_output(true, false, now);
        assert!(hold.holds(INTERRUPT, now));
    }

    #[test]
    fn only_a_lone_interrupt_is_held() {
        let now = Instant::now();
        let mut hold = InterruptHold::default();
        hold.after_output(true, false, now);
        assert!(!hold.holds(b"a", now));
        assert!(!hold.holds(b"\x03\x03", now));
    }

    #[test]
    fn a_shell_reading_input_releases_interrupts() {
        let now = Instant::now();
        let mut hold = InterruptHold::default();
        hold.after_output(true, false, now);
        hold.after_output(false, true, now);
        assert!(!hold.holds(INTERRUPT, now));
        // A command the shell runs turns bracketed paste off again.
        hold.after_output(false, false, now);
        assert!(!hold.holds(INTERRUPT, now));
    }

    #[test]
    fn a_program_gone_into_a_shell_already_reading_input_holds_nothing() {
        let now = Instant::now();
        let mut hold = InterruptHold::default();
        hold.after_output(true, true, now);
        assert!(!hold.holds(INTERRUPT, now));
    }

    #[test]
    fn holding_ends_after_the_limit() {
        let now = Instant::now();
        let mut hold = InterruptHold::default();
        hold.after_output(true, false, now);
        assert!(hold.holds(INTERRUPT, now + LIMIT - Duration::from_millis(1)));
        assert!(!hold.holds(INTERRUPT, now + LIMIT));
    }
}
