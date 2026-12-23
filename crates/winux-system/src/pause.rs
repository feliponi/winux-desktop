use std::time::Duration;

pub const SHORTEST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);

/// How long to wait before trying again. Doubles each time.
pub struct Pause(Duration);

impl Default for Pause {
    fn default() -> Self {
        Self(SHORTEST)
    }
}

impl Pause {
    /// Starts anew if it had worked for a while.
    pub fn next(&mut self, worked: Duration) -> Duration {
        if worked > LONGEST {
            self.0 = SHORTEST;
        }
        let pause = self.0;
        self.0 = (pause * 2).min(LONGEST);
        pause
    }
}

#[test]
fn grows_up_to_a_limit_and_starts_anew() {
    let mut pause = Pause::default();
    let pauses: Vec<_> = (0..8).map(|_| pause.next(Duration::ZERO).as_secs()).collect();
    assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 60, 60]);
    assert_eq!(pause.next(LONGEST * 2), SHORTEST);
}
