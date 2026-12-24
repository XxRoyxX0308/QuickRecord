//! Time in a recording. It stands still while the recording is paused.

use std::sync::{Mutex, OnceLock};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// Times are counted in steps of 100 nanoseconds, like everywhere in Windows.
pub const SECOND: i64 = 10_000_000;

/// The time that Windows also writes on pictures and sound.
pub fn now() -> i64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    let mut count = 0;
    // These two never fail since Windows XP.
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut frequency = 1;
        let _ = unsafe { QueryPerformanceFrequency(&mut frequency) };
        frequency
    });
    let _ = unsafe { QueryPerformanceCounter(&mut count) };
    (count as i128 * SECOND as i128 / frequency as i128) as i64
}

pub struct Clock {
    start: i64,
    /// Begin and end of every pause. Only the last one can be without an end.
    pauses: Mutex<Vec<(i64, Option<i64>)>>,
}

impl Clock {
    pub fn start(moment: i64) -> Clock {
        Clock {
            start: moment,
            pauses: Mutex::default(),
        }
    }

    pub fn pause(&self, moment: i64) {
        let mut pauses = self.pauses.lock().unwrap();
        if pauses.last().is_none_or(|pause| pause.1.is_some()) {
            pauses.push((moment, None));
        }
    }

    pub fn resume(&self, moment: i64) {
        if let Some((_, end @ None)) = self.pauses.lock().unwrap().last_mut() {
            *end = Some(moment);
        }
    }

    pub fn is_paused(&self) -> bool {
        let pauses = self.pauses.lock().unwrap();
        pauses.last().is_some_and(|pause| pause.1.is_none())
    }

    /// How far the recording was at a moment.
    pub fn elapsed(&self, moment: i64) -> i64 {
        let pauses = self.pauses.lock().unwrap();
        let paused: i64 = pauses
            .iter()
            .map(|(from, to)| (to.unwrap_or(moment).min(moment) - from).max(0))
            .sum();
        moment - self.start - paused
    }

    /// The same, or `None` if the moment lies in a pause.
    pub fn at(&self, moment: i64) -> Option<i64> {
        let pauses = self.pauses.lock().unwrap();
        let paused = pauses
            .iter()
            .any(|(from, to)| (*from..to.unwrap_or(i64::MAX)).contains(&moment));
        drop(pauses);
        (!paused).then(|| self.elapsed(moment))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_take_no_time() {
        let clock = Clock::start(100);
        assert_eq!(clock.elapsed(150), 50);
        clock.pause(200);
        clock.pause(210);
        assert!(clock.is_paused());
        assert_eq!(clock.elapsed(900), 100);
        assert_eq!(clock.at(900), None);
        assert_eq!(clock.at(150), Some(50));
        clock.resume(1000);
        clock.resume(1010);
        assert!(!clock.is_paused());
        assert_eq!(clock.at(1000), Some(100));
        assert_eq!(clock.elapsed(1100), 200);
        clock.pause(1200);
        clock.resume(1300);
        assert_eq!(clock.elapsed(1400), 400);
        // Sound can arrive a little later than it was heard.
        assert_eq!(clock.at(1150), Some(250));
        assert_eq!(clock.at(1250), None);
        assert_eq!(clock.at(50), Some(-50));
    }

    #[test]
    fn time_goes_on() {
        let start = now();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let passed = now() - start;
        assert!((SECOND / 25..SECOND / 2).contains(&passed), "{passed}");
    }
}
