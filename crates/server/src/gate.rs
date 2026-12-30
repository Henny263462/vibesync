use crate::fault::{Result, need};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vibesync_talk::Fault;

#[derive(Default)]
pub struct Gate(Mutex<HashMap<String, (f64, Instant)>>);

const LONGEST: Duration = Duration::from_secs(3600);
const MANY: usize = 50_000;

impl Gate {
    pub fn pass(&self, purpose: &str, who: &str, most: u32, within: Duration) -> Result<()> {
        let mut all = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        let now = Instant::now();
        if all.len() > MANY {
            all.retain(|_, (_, last)| now.duration_since(*last) < LONGEST);
        }
        let most = f64::from(most);
        let (left, last) = all.entry(format!("{purpose}/{who}")).or_insert((most, now));
        *left = (*left + most * now.duration_since(*last).as_secs_f64() / within.as_secs_f64()).min(most);
        *last = now;
        let fine = *left >= 1.0;
        if fine {
            *left -= 1.0;
        }
        need(fine, Fault::Often)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_after_the_limit_and_opens_again() {
        let gate = Gate::default();
        let try_it = |who| gate.pass("login", who, 3, Duration::from_millis(60)).is_ok();
        assert!((0..3).all(|_| try_it("a")) && !try_it("a") && try_it("b"));
        std::thread::sleep(Duration::from_millis(40));
        assert!(try_it("a"));
    }
}
