//! Подсказки «прогреваются»: первая ждёт, чтобы не выскакивать от случайного пролёта мыши,
//! а соседние, пока человек их читает, открываются сразу. Время передаётся снаружи ради тестов.

pub struct Warmup {
    wait: u32,
    cool: u32,
    open: u32,
    closed_at: Option<f64>,
}

impl Warmup {
    /// Миллисекунды: сколько ждёт первая и сколько «тепло» держится после закрытия.
    pub const fn new(wait: u32, cool: u32) -> Warmup {
        Warmup { wait, cool, open: 0, closed_at: None }
    }

    /// Сколько ждать перед показом; 0 значит «сразу и без движения».
    pub fn delay(&self, now: f64) -> u32 {
        let warm = self.open > 0 || self.closed_at.is_some_and(|at| now - at < f64::from(self.cool));
        if warm {
            0
        } else {
            self.wait
        }
    }

    pub fn shown(&mut self) {
        self.open += 1;
    }

    pub fn hidden(&mut self, now: f64) {
        self.open = self.open.saturating_sub(1);
        self.closed_at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_tip_waits_a_neighbour_opens_at_once_and_after_a_pause_it_waits_again() {
        let mut now = 1000.0;
        let mut warm = Warmup::new(400, 300);
        assert_eq!(warm.delay(now), 400);
        warm.shown();
        assert_eq!(warm.delay(now), 0);
        warm.hidden(now);
        now += 200.0;
        assert_eq!(warm.delay(now), 0);
        now += 200.0;
        assert_eq!(warm.delay(now), 400);
    }
}
