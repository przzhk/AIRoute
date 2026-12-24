//! Какие замеры задержки показывать. Без работающей связи нет ни свежего числа, ни живого конца графика.

use airoute_contract::{LatencyPoint, LinkPhase};

/// Замеры, которым можно верить сейчас. Пока связь не работает, успешные замеры после начала этой фазы не показываются:
/// пользоваться прокси нельзя. Неудачные остаются промежутком «без связи», но не в выключенном состоянии.
pub fn visible_latency(points: &[LatencyPoint], phase: LinkPhase, since: i64) -> Vec<LatencyPoint> {
    points
        .iter()
        .filter(|(ts, ms)| phase == LinkPhase::Online || *ts < since || (ms.is_none() && phase != LinkPhase::Off))
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_link_there_are_no_fresh_samples() {
        let points = [(0, Some(80)), (5000, Some(90)), (10000, Some(85)), (15000, None), (20000, Some(70))];
        assert_eq!(visible_latency(&points, LinkPhase::Online, 0), points);
        assert_eq!(visible_latency(&points, LinkPhase::Off, 10000), points[..2]);
        let waiting: Vec<_> = visible_latency(&points, LinkPhase::Reconnecting, 10000).iter().map(|p| p.1).collect();
        assert_eq!(waiting, [Some(80), Some(90), None]);
    }
}
