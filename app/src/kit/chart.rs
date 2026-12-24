//! Где на графике задержки лежат линия, промежутки без связи и подписи шкалы. Место точки — её время.

use airoute_contract::LatencyPoint;

/// На графике 10 минут.
const SPAN: i64 = 600_000;
/// Прокси спрашивают раз в 3–30 секунд. Перерыв длиннее — замеров не было, линия через него не идёт.
const BREAK: i64 = 75_000;
/// Поля графика, px: слева подписи шкалы, снизу подписи времени.
pub const PAD_LEFT: f64 = 32.0;
pub const PAD_BOTTOM: f64 = 20.0;
pub const PAD_TOP: f64 = 6.0;
/// Ближе друг к другу подписи шкалы не читаются, px.
const TICK_GAP: f64 = 13.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    pub x: f64,
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    /// Задержки видимых замеров, мс.
    pub values: Vec<u64>,
    /// Ширина и высота поля с линией.
    pub cw: f64,
    pub ch: f64,
    /// Верх шкалы, мс.
    max: u64,
    pub lines: Vec<Vec<(f64, f64)>>,
    pub gaps: Vec<Gap>,
    /// Живой конец линии.
    pub head: Option<(f64, f64)>,
    /// Отметки шкалы, мс.
    pub ticks: Vec<u64>,
}

impl Chart {
    /// Высота, на которой лежит задержка `ms`.
    pub fn y(&self, ms: u64) -> f64 {
        height_of(ms, self.max, self.ch)
    }
}

fn height_of(ms: u64, max: u64, ch: f64) -> f64 {
    PAD_TOP + ch - (ms as f64 / max as f64) * ch
}

pub fn chart_geometry(points: &[LatencyPoint], width: f64, height: f64, now: i64) -> Chart {
    let data: Vec<LatencyPoint> = points.iter().filter(|(ts, _)| *ts > now - SPAN).copied().collect();
    let values: Vec<u64> = data.iter().filter_map(|p| p.1).collect();
    let top = values.iter().copied().max().unwrap_or(0) as f64;
    let max = (((top * 1.15) / 100.0).ceil() as u64 * 100).max(300);
    let cw = (width - PAD_LEFT - 4.0).max(1.0);
    let ch = (height - PAD_BOTTOM - PAD_TOP).max(1.0);
    let x = |ts: i64| PAD_LEFT + cw * (1.0 - (now - ts).max(0) as f64 / SPAN as f64);
    let gap = |from: i64, to: i64| Gap { x: x(from), width: (x(to) - x(from)).max(2.0) };

    let mut lines: Vec<Vec<(f64, f64)>> = vec![];
    let mut gaps = vec![];
    let mut line = vec![];
    // последний ответ и начало промежутка без связи
    let mut answered: Option<i64> = None;
    let mut lost: Option<i64> = None;
    let mut before: Option<i64> = None;
    for &(ts, ms) in &data {
        let before = before.replace(ts).unwrap_or(ts);
        if ts - before > BREAK {
            end_line(&mut lines, &mut line);
            gaps.extend(lost.take().map(|from| gap(from, before)));
            answered = None;
        }
        let Some(ms) = ms else {
            end_line(&mut lines, &mut line);
            lost.get_or_insert(answered.unwrap_or(ts));
            continue;
        };
        gaps.extend(lost.take().map(|from| gap(from, ts)));
        line.push((x(ts), height_of(ms, max, ch)));
        answered = Some(ts);
    }
    end_line(&mut lines, &mut line);
    let last = data.last().copied();
    if let Some((ts, _)) = last {
        gaps.extend(lost.take().map(|from| gap(from, if now - ts > BREAK { ts } else { now })));
    }

    let alive = last.is_some_and(|(ts, ms)| ms.is_some() && now - ts <= BREAK);
    let head = lines.last().and_then(|line| line.last()).copied().filter(|_| alive);
    let top = (max as f64 / 200.0).round() as u64 * 100;
    // график сжался: верхняя подпись легла бы на нижнюю
    let apart = height_of(0, max, ch) - height_of(top, max, ch) >= TICK_GAP;
    let ticks = if apart { vec![0, top] } else { vec![0] };
    Chart { values, cw, ch, max, lines, gaps, head, ticks }
}

fn end_line(lines: &mut Vec<Vec<(f64, f64)>>, line: &mut Vec<(f64, f64)>) {
    if !line.is_empty() {
        lines.push(std::mem::take(line));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chart_ends_where_the_samples_ended() {
        let points = [(0, Some(80)), (5000, Some(90)), (10000, Some(85))];
        let live = chart_geometry(&points, 400.0, 100.0, 12000);
        let ended = chart_geometry(&points, 400.0, 100.0, 212_000);
        assert!(live.head.is_some() && ended.head.is_none());
        let end = |chart: &Chart| chart.lines[0].last().map(|p| p.0).unwrap_or_default();
        assert!(end(&ended) < end(&live) - 100.0);
    }

    #[test]
    fn scale_labels_never_lie_on_each_other() {
        let ticks = |height| chart_geometry(&[(0, Some(80))], 400.0, height, 1000).ticks;
        assert_eq!(ticks(100.0), [0, 200]);
        assert_eq!(ticks(32.0), [0], "на низком графике остаётся одна подпись");
    }

    #[test]
    fn a_point_sits_at_its_time_not_at_its_number() {
        // середина графика — пять минут назад, сколько бы замеров ни было после
        let points = [(300_000, Some(80)), (330_000, Some(90)), (345_000, None), (360_000, Some(85)), (500_000, Some(70)), (600_000, None)];
        let chart = chart_geometry(&points, 436.0, 100.0, 600_000);
        assert_eq!(chart.lines[0][0].0, 32.0 + 400.0 / 2.0);
        let lengths: Vec<_> = chart.lines.iter().map(Vec::len).collect();
        assert_eq!(lengths, [2, 1, 1], "линия рвётся на обрыве и там, где замеров не было");
        let gaps: Vec<_> = chart.gaps.iter().map(|g| (g.x.round(), g.width.round())).collect();
        assert_eq!(gaps, [(252.0, 20.0), (432.0, 2.0)], "обрыв — от последнего ответа до следующего");
        assert!(chart_geometry(&[], 436.0, 100.0, 600_000).lines.is_empty());
    }
}
