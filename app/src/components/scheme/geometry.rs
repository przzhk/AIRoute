//! Где на поле стоят компьютер, выключатель, прокси и станции. Считается от размеров поля и числа станций:
//! картинка не масштабируется, толщина линии и кнопки одни и те же в любом окне. Без DOM.

pub type Pt = (f64, f64);

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    /// Середина станции по высоте.
    pub y: f64,
    /// Ломаная от развилки до станции: по ней же ездят капсулы трафика.
    pub points: Vec<Pt>,
    /// Та же линия со скруглёнными поворотами.
    pub d: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub w: f64,
    pub h: f64,
    /// Высота главной линии.
    pub base: f64,
    pub pad: f64,
    /// Кегль слова состояния и наибольшая ширина текста под ним.
    pub word: f64,
    pub word_top: f64,
    pub text_max: f64,
    pub pc_x: f64,
    pub pc_size: f64,
    pub sw_x: f64,
    pub proxy_x: f64,
    pub proxy_r: f64,
    pub bar_x: f64,
    /// Где обрывается линия, когда прокси не отвечает.
    pub stop_x: f64,
    pub fork_x: f64,
    pub trunk_x: f64,
    pub tile_x: f64,
    pub tile: f64,
    pub ring: f64,
    pub label_w: f64,
    /// Обрыв главной линии вокруг выключенного выключателя.
    pub gap: (f64, f64),
    pub branches: Vec<Branch>,
}

const CORNER: f64 = 11.0;

/// Не f64::clamp: на узком поле нижняя граница бывает выше верхней, и тогда побеждает нижняя.
fn clamp(min: f64, value: f64, max: f64) -> f64 {
    value.min(max).max(min)
}

/// Округление половин вверх: от него зависят координаты с точностью до пикселя.
pub fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Округление до десятой доли.
pub fn tenth(v: f64) -> f64 {
    round(v * 10.0) / 10.0
}

fn distance((x, y): Pt, (tx, ty): Pt) -> f64 {
    (tx - x).hypot(ty - y)
}

/// Точка в d пикселях от from в сторону to.
fn along(from: Pt, to: Pt, d: f64) -> Pt {
    let l = distance(from, to);
    let l = if l == 0.0 { 1.0 } else { l };
    (from.0 + ((to.0 - from.0) / l) * d, from.1 + ((to.1 - from.1) / l) * d)
}

/// Ломаная со скруглёнными поворотами.
pub fn rounded(points: &[Pt]) -> String {
    let n = |p: Pt| format!("{} {}", tenth(p.0), tenth(p.1));
    let mut d = format!("M{}", n(points[0]));
    for turn in points.windows(3) {
        let (a, p, b) = (turn[0], turn[1], turn[2]);
        let cut = CORNER.min(distance(a, p) / 2.0).min(distance(p, b) / 2.0);
        d += &format!("L{}Q{} {}", n(along(p, a, cut)), n(p), n(along(p, b, cut)));
    }
    d + &format!("L{}", n(points[points.len() - 1]))
}

pub fn length(points: &[Pt]) -> f64 {
    points.windows(2).map(|step| distance(step[0], step[1])).sum()
}

/// Ломаная без первых cut пикселей: так отсоединённая станция висит, не доставая до развилки.
pub fn trim(points: &[Pt], cut: f64) -> Vec<Pt> {
    let mut rest = cut;
    for (i, step) in points.windows(2).enumerate() {
        let size = distance(step[0], step[1]);
        if size > rest {
            let mut left = vec![along(step[0], step[1], rest)];
            left.extend_from_slice(&points[i + 1..]);
            return left;
        }
        rest -= size;
    }
    points.last().copied().into_iter().collect()
}

/// Ветка от развилки к станции: под 45° прямо, а к дальним по высоте через общий ствол.
fn branch(fork_x: f64, trunk_x: f64, end_x: f64, base: f64, y: f64) -> Vec<Pt> {
    let dy = y - base;
    let rise = dy.abs();
    if rise < 1.0 {
        return vec![(fork_x, base), (end_x, base)];
    }
    let run = trunk_x - fork_x;
    if rise <= run.max((end_x - fork_x) * 0.6) {
        return vec![(fork_x, base), (fork_x + rise, y), (end_x, y)];
    }
    vec![(fork_x, base), (trunk_x, base + dy.signum() * run), (trunk_x, y), (end_x, y)]
}

pub fn layout(w: f64, h: f64, stations: usize) -> Layout {
    let pad = if w < 660.0 { 20.0 } else { 28.0 };
    let top = if h < 340.0 { 40.0 } else { 54.0 };
    let n = stations.max(1) as f64;
    let spacing = if n > 1.0 { 96.0_f64.min((h - 2.0 * top) / (n - 1.0)) } else { 0.0 };
    // белый обод плитки тоньше, когда станциям тесно
    let ring = if n > 1.0 && spacing < 64.0 { 3.0 } else { 5.0 };
    let tile = round(if n > 1.0 { clamp(30.0, spacing - 2.0 * ring - 4.0, 52.0) } else { 52.0 });
    let base = round(h - clamp(84.0, h * 0.296, 112.0));
    let label_w = round(clamp(112.0, w * 0.2, 196.0));
    let tile_x = w - pad - label_w - 14.0 - tile;
    let fork_x = round(tile_x - clamp(64.0, w * 0.13, 124.0));
    let pc_size = if w < 660.0 { 44.0 } else { 52.0 };
    let pc_x = pad + 26.0;
    // не ближе ста пикселей к компьютеру: иначе подписи под ними слипаются
    let sw_x = round(pc_x + 100.0_f64.max((fork_x - pc_x) * 0.36));
    let proxy_r = if w < 660.0 { 32.0 } else { 38.0 };
    let proxy_x = round((pc_x + (fork_x - pc_x) * 0.785).max(sw_x + 102.0));
    let trunk_x = round(fork_x + 46.0_f64.min((tile_x - fork_x) * 0.4));
    let gap = clamp(8.0, (sw_x - 46.0 - pc_x - pc_size / 2.0) * 0.4, 22.0);
    let word = round(clamp(28.0, w * 0.047, 42.0));
    let branches = (0..stations)
        .map(|i| {
            let y = if n > 1.0 { round(h / 2.0 + (i as f64 - (n - 1.0) / 2.0) * spacing) } else { base };
            let points = branch(fork_x, trunk_x, tile_x - 2.0, base, y);
            let d = rounded(&points);
            Branch { y, points, d }
        })
        .collect();
    Layout {
        w,
        h,
        base,
        pad,
        word,
        word_top: if h < 340.0 { 18.0 } else { 24.0 },
        text_max: 400.0_f64.min(trunk_x - pad - 24.0),
        pc_x,
        pc_size,
        sw_x,
        proxy_x,
        proxy_r,
        bar_x: proxy_x - proxy_r - 20.0,
        stop_x: proxy_x - proxy_r - 14.0,
        fork_x,
        trunk_x,
        tile_x,
        tile,
        ring,
        label_w,
        gap: (round(sw_x - 46.0 - gap), round(sw_x + 46.0 + gap)),
        branches,
    }
}

/// Мини-окно: одна линия без станций — компьютер, выключатель, прокси.
pub fn mini_layout(w: f64, h: f64) -> Layout {
    let (pad, pc_size, proxy_r) = (14.0, 38.0, 24.0);
    let base = round(h - proxy_r - 14.0);
    let pc_x = pad + pc_size / 2.0;
    let proxy_x = w - pad - proxy_r - 6.0;
    let sw_x = round(pc_x + (proxy_x - pc_x) * 0.4);
    Layout {
        w,
        h,
        base,
        pad,
        word: 24.0,
        word_top: 12.0,
        text_max: w - 2.0 * pad,
        pc_x,
        pc_size,
        sw_x,
        proxy_x,
        proxy_r,
        bar_x: proxy_x - proxy_r - 20.0,
        stop_x: proxy_x - proxy_r - 14.0,
        fork_x: proxy_x,
        trunk_x: proxy_x,
        tile_x: proxy_x,
        tile: 0.0,
        ring: 0.0,
        label_w: 0.0,
        gap: (sw_x - 46.0 - 14.0, sw_x + 46.0 + 14.0),
        branches: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_never_overlap_each_other_or_the_edges() {
        for w in [570.0, 580.0, 700.0, 760.0, 884.0] {
            for h in [272.0, 320.0, 372.0] {
                for n in 1..=6 {
                    let l = layout(w, h, n);
                    assert_eq!(l.branches.len(), n);
                    assert!(l.tile_x + l.tile + 14.0 + l.label_w <= w, "подпись помещается по ширине");
                    for (i, b) in l.branches.iter().enumerate() {
                        assert!(b.y - l.tile / 2.0 >= 12.0 && b.y + l.tile / 2.0 <= h - 12.0, "станция {i} из {n} внутри поля {w}x{h}");
                        if i > 0 {
                            assert!(b.y - l.branches[i - 1].y >= l.tile + 2.0 * l.ring + 2.0, "между станциями есть зазор {w}x{h} n={n}");
                        }
                        assert_eq!(b.points[0], (l.fork_x, l.base));
                        assert_eq!(b.points.last(), Some(&(l.tile_x - 2.0, b.y)));
                    }
                    // по порядку слева направо: компьютер, выключатель, преграда, прокси, развилка, станции
                    assert!(l.pc_x + l.pc_size / 2.0 < l.sw_x - 46.0);
                    assert!(l.sw_x - l.pc_x >= 100.0 && l.proxy_x - l.sw_x >= 90.0, "подписи под узлами не слипаются {w}");
                    assert!(l.sw_x + 46.0 < l.bar_x, "выключатель не под преградой {w}");
                    assert!(l.proxy_x + l.proxy_r < l.fork_x);
                    assert!(l.fork_x < l.trunk_x && l.trunk_x < l.tile_x);
                }
            }
        }
    }

    #[test]
    fn turns_are_rounded_and_the_ends_stay() {
        assert_eq!(rounded(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)]), "M0 0L89 0Q100 0 100 11L100 100");
        assert_eq!(rounded(&[(0.0, 0.0), (50.0, 0.0)]), "M0 0L50 0");
    }
}
