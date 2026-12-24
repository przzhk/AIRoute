//! Одно время на всё поле: заливка, линия, посадка станций и иней считаются из одной пары чисел.
//! Поэтому движение можно развернуть в любой момент с того места, где его застали. Без DOM.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// Насколько разлился цвет состояния из выключателя, 0…1.
    pub flood: f64,
    /// До какого расстояния от компьютера по линии дошли чернила, в пикселях.
    pub reach: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flood,
    Drain,
    Snap,
    Recover,
    /// Анимации отключены: линия уже на месте, цвет проявляется на всём поле.
    Fade,
    /// Двигаться нечему.
    Rest,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub kind: Kind,
    pub from: Scene,
    pub to: Scene,
    /// Миллисекунды.
    pub duration: f64,
}

type Ease = fn(f64) -> f64;

/// Кривая cubic-bezier как в CSS.
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let at = |a: f64, b: f64, t: f64| ((1.0 - 3.0 * b + 3.0 * a) * t + (3.0 * b - 6.0 * a)) * t * t + 3.0 * a * t;
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

fn out(x: f64) -> f64 {
    bezier(0.23, 1.0, 0.32, 1.0, x)
}

fn flow(x: f64) -> f64 {
    bezier(0.4, 0.0, 0.2, 1.0, x)
}

fn linear(x: f64) -> f64 {
    x
}

/// Сроки движения: всего, потом начало, длина и кривая заливки и линии.
struct Spec {
    duration: f64,
    flood: (f64, f64, Ease),
    reach: (f64, f64, Ease),
}

fn spec(kind: Kind) -> Option<Spec> {
    Some(match kind {
        // включение: цвет от бегунка, следом линия через выключатель к прокси и веткам
        Kind::Flood => Spec { duration: 880.0, flood: (0.0, 600.0, out), reach: (90.0, 790.0, flow) },
        // выключение быстрее: линия убирается к компьютеру, цвет стекает в бегунок
        Kind::Drain => Spec { duration: 350.0, flood: (40.0, 310.0, out), reach: (0.0, 300.0, out) },
        // опасность: быстро и жёстко
        Kind::Snap => Spec { duration: 200.0, flood: (0.0, 200.0, out), reach: (0.0, 200.0, out) },
        // восстановление мягче
        Kind::Recover => Spec { duration: 700.0, flood: (0.0, 300.0, out), reach: (0.0, 700.0, flow) },
        Kind::Fade => Spec { duration: 200.0, flood: (0.0, 200.0, linear), reach: (0.0, 200.0, linear) },
        Kind::Rest => return None,
    })
}

pub fn plan(from: Scene, to: Scene) -> Move {
    let kind = if to.flood < from.flood {
        Kind::Drain
    } else if to.flood > from.flood {
        Kind::Flood
    } else if to.reach < from.reach - 0.5 {
        Kind::Snap
    } else if to.reach > from.reach + 0.5 {
        Kind::Recover
    } else {
        Kind::Rest
    };
    movement(kind, from, to)
}

/// То же, когда человек отключил анимации.
pub fn plan_fade(from: Scene, to: Scene) -> Move {
    let kind = if to.flood == from.flood { Kind::Rest } else { Kind::Fade };
    movement(kind, Scene { reach: to.reach, ..from }, to)
}

fn movement(kind: Kind, from: Scene, to: Scene) -> Move {
    Move { kind, from, to, duration: spec(kind).map_or(0.0, |s| s.duration) }
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// Что на поле через ms миллисекунд после начала движения.
pub fn at(motion: &Move, ms: f64) -> Scene {
    let Some(s) = spec(motion.kind).filter(|_| ms < motion.duration) else { return motion.to };
    let part = |from: f64, to: f64, (delay, len, ease): (f64, f64, Ease)| from + (to - from) * ease(clamp01((ms - delay) / len));
    Scene {
        flood: part(motion.from.flood, motion.to.flood, s.flood),
        reach: part(motion.from.reach, motion.to.reach, s.reach),
    }
}

/// Моменты, по которым строятся кадры для WAAPI: примерно 30 в секунду, между ними ровный ход.
pub fn samples(motion: &Move) -> Vec<f64> {
    let n = (motion.duration / 32.0).ceil().max(2.0);
    (0..=n as u32).map(|i| (motion.duration * f64::from(i)) / n).collect()
}

/// «Посадка» станции: от 0 до 1, пока чернила проходят последние пиксели перед ней.
pub fn arrived(reach: f64, distance: f64) -> f64 {
    clamp01((reach - (distance - 36.0)) / 36.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFF: Scene = Scene { flood: 0.0, reach: 0.0 };
    const ON: Scene = Scene { flood: 1.0, reach: 900.0 };

    #[test]
    fn turning_on_floods_from_the_switch_with_the_line_following() {
        let up = plan(OFF, ON);
        assert_eq!(up.kind, Kind::Flood);
        assert!(up.duration < 900.0);
        assert_eq!(at(&up, 0.0), OFF);
        assert_eq!(at(&up, up.duration), ON);
        let early = at(&up, 80.0);
        assert!(early.flood > 0.0 && early.reach == 0.0, "сначала цвет, потом линия");
        let times = samples(&up);
        assert_eq!(times[0], 0.0);
        assert_eq!(times.last(), Some(&up.duration));
        assert!(times.windows(2).all(|t| at(&up, t[1]).reach >= at(&up, t[0]).reach));
    }

    #[test]
    fn a_reversal_starts_exactly_from_what_is_on_screen() {
        let caught = at(&plan(OFF, ON), 300.0);
        let back = plan(caught, OFF);
        assert_eq!(back.kind, Kind::Drain);
        assert_eq!(at(&back, 0.0), caught);
        assert_eq!(at(&back, back.duration), OFF);
        let again = plan(at(&back, 100.0), ON);
        assert_eq!(at(&again, 0.0), at(&back, 100.0));
    }

    #[test]
    fn without_animations_a_reversal_also_starts_from_what_is_on_screen() {
        for (from, to) in [(OFF, ON), (ON, OFF)] {
            let caught = at(&plan_fade(from, to), 120.0);
            assert!((caught.flood - from.flood).abs() > 0.5 && caught.flood != to.flood);
            assert_eq!(caught.reach, to.reach, "линия не едет, а сразу на месте");
            let back = plan_fade(caught, from);
            assert_eq!(at(&back, 0.0).flood, caught.flood);
            assert_eq!(at(&back, back.duration), from);
        }
        assert_eq!(plan_fade(ON, Scene { reach: 400.0, ..ON }).kind, Kind::Rest);
    }

    #[test]
    fn danger_is_fast_recovery_is_softer_and_rest_does_not_move() {
        let cut = Scene { flood: 1.0, reach: 400.0 };
        assert_eq!(plan(ON, cut).kind, Kind::Snap);
        assert_eq!(plan(ON, cut).duration, 200.0);
        assert_eq!(plan(cut, ON).kind, Kind::Recover);
        assert!(plan(cut, ON).duration > 200.0);
        assert_eq!(plan(ON, ON).duration, 0.0);
        assert_eq!(arrived(1000.0, 500.0), 1.0);
        assert_eq!(arrived(464.0, 500.0), 0.0);
    }
}
