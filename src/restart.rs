//! When to restart a capture ffmpeg that died, and what to say about it. Pure.
//!
//! A ffmpeg that dies at every start was restarted every 2 s for as long as the cause lasted:
//! 1,598 times in 54 min under a fullscreen-exclusive game, 3 log lines each, which pushed every
//! save line out of the capped log, while each press said "Not enough footage yet". A death is
//! counted in a streak of quick ones (the capture lived under LIVED_S); the restart waits longer
//! as the streak grows, only a few deaths of a streak are logged, and from DOWN deaths on a press
//! says the capture is interrupted.

use std::time::Duration;

/// A capture that lived this long ended any streak: its death is a first one again.
pub const LIVED_S: f64 = 30.0;
/// The longest wait before a restart.
pub const MAX_DELAY: Duration = Duration::from_secs(30);
/// Quick deaths in a row from which the capture counts as down.
pub const DOWN: u32 = 3;

/// The streak once a capture that lived `lived_s` died.
pub fn after_death(streak: u32, lived_s: f64) -> u32 {
    if lived_s >= LIVED_S {
        1
    } else {
        streak.saturating_add(1)
    }
}

/// How long to wait before restarting: 1 s for a first death, then doubling, up to MAX_DELAY.
pub fn delay(streak: u32) -> Duration {
    let doublings = streak.saturating_sub(1).min(5);
    Duration::from_secs(1 << doublings).min(MAX_DELAY)
}

/// Whether this death of the streak is logged: the 1st, 2nd, 4th, 8th...
pub fn logs(streak: u32) -> bool {
    streak.is_power_of_two()
}

/// Whether the capture counts as down: a press then says so instead of "not enough footage".
/// `running_for`: how long the live ffmpeg has run, None when none runs. One that has run past
/// TOO_SOON_S is recovering, and a press saves what it has.
pub fn down(streak: u32, running_for: Option<f64>) -> bool {
    streak >= DOWN && running_for.is_none_or(|t| t < crate::selection::TOO_SOON_S)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_life_starts_a_new_streak_and_a_quick_death_extends_it() {
        assert_eq!(after_death(0, 0.5), 1, "the first death");
        assert_eq!(after_death(1, 0.5), 2);
        assert_eq!(after_death(7, 29.9), 8);
        assert_eq!(after_death(7, LIVED_S), 1, "it had lived: a first death again");
        assert_eq!(
            after_death(u32::MAX, 0.5),
            u32::MAX,
            "never wraps back to a first death"
        );
    }

    #[test]
    fn the_wait_doubles_from_one_second_up_to_its_cap() {
        let secs: Vec<u64> = (1..=8).map(|s| delay(s).as_secs()).collect();
        assert_eq!(secs, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(delay(u32::MAX), MAX_DELAY);
        assert_eq!(delay(0), Duration::from_secs(1), "no streak: as before");
    }

    #[test]
    fn only_a_few_deaths_of_a_streak_are_logged() {
        let logged: Vec<u32> = (1..=64).filter(|&s| logs(s)).collect();
        assert_eq!(logged, [1, 2, 4, 8, 16, 32, 64]);
    }

    /// An hour of a capture dying at every start (1 s of life each time, as under Worms W.M.D):
    /// the save lines, what a desync report is solved from, stay in the capped log. Logging every
    /// death every 2 s pushed them out in 43 min. Worst case: the log already half full.
    #[test]
    fn a_save_outlives_an_hour_of_capture_restarts() {
        use crate::log::{LOG_MAX_BYTES, append_capped};
        let path = std::env::temp_dir().join(format!("crtest_restartflood_{}.log", std::process::id()));
        std::fs::write(&path, "x".repeat((LOG_MAX_BYTES / 2) as usize) + "\n").unwrap();
        let save = "[2026-12-15T18:00:06.667Z] [98bf] done: saved=true output=C:\\Clip.mp4 took=14.2s";
        append_capped(&path, save, LOG_MAX_BYTES).unwrap();
        // The three lines a logged death writes, at their real lengths.
        let lines = ["e".repeat(640), "d".repeat(62), "s".repeat(122)];
        let (mut t, mut streak, mut deaths) = (0.0, 0, 0);
        while t < 3600.0 {
            streak = after_death(streak, 1.0);
            deaths += 1;
            if logs(streak) {
                lines
                    .iter()
                    .for_each(|l| append_capped(&path, l, LOG_MAX_BYTES).unwrap());
            }
            t += 1.0 + delay(streak).as_secs_f64();
        }
        let kept = std::fs::read_to_string(&path).unwrap().contains(save);
        std::fs::remove_file(&path).unwrap();
        assert!(deaths < 200, "{deaths} restarts in an hour: no backoff");
        assert!(kept, "the save line was pushed out by an hour of restarts");
    }

    #[test]
    fn the_capture_is_down_from_the_third_quick_death_until_one_runs() {
        assert!(!down(0, None), "stopped, never died");
        assert!(!down(2, None));
        assert!(down(DOWN, None), "dead, waiting for its restart");
        assert!(down(500, Some(0.5)), "restarted, not a frame yet");
        assert!(
            !down(500, Some(crate::selection::TOO_SOON_S)),
            "it runs: save what it has"
        );
    }
}
