// Где на поле стоят компьютер, выключатель, прокси и станции. Считается от размеров поля и числа станций:
// картинка не масштабируется, толщина линии и кнопки одни и те же в любом окне. Без DOM.

export type Pt = [number, number];

export type Branch = {
    /** Середина станции по высоте. */
    y: number;
    /** Ломаная от развилки до станции: по ней же ездят капсулы трафика. */
    points: Pt[];
    /** Та же линия со скруглёнными поворотами. */
    d: string;
    len: number;
};

export type Layout = {
    w: number; h: number;
    /** Высота главной линии. */
    base: number;
    pad: number;
    /** Кегль слова состояния и наибольшая ширина текста под ним. */
    word: number; wordTop: number; textMax: number;
    pcX: number; pcSize: number; swX: number; proxyX: number; proxyR: number; barX: number;
    /** Где обрывается линия, когда прокси не отвечает. */
    stopX: number;
    forkX: number; trunkX: number;
    tileX: number; tile: number; ring: number; labelW: number;
    /** Обрыв главной линии вокруг выключенного выключателя. */
    gap: [number, number];
    branches: Branch[];
};

const clamp = (min: number, v: number, max: number) => Math.max(min, Math.min(max, v));
const R = Math.round;
const CORNER = 11;

/** Ломаная со скруглёнными поворотами. */
export function rounded(points: Pt[], r = CORNER) {
    const along = ([x, y]: Pt, [tx, ty]: Pt, d: number): Pt => {
        const l = Math.hypot(tx - x, ty - y) || 1;
        return [x + ((tx - x) / l) * d, y + ((ty - y) / l) * d];
    };
    const n = (p: Pt) => `${Math.round(p[0] * 10) / 10} ${Math.round(p[1] * 10) / 10}`;
    let d = `M${n(points[0])}`;
    for (let i = 1; i < points.length - 1; i++) {
        const [a, p, b] = [points[i - 1], points[i], points[i + 1]];
        const cut = Math.min(r, Math.hypot(p[0] - a[0], p[1] - a[1]) / 2, Math.hypot(b[0] - p[0], b[1] - p[1]) / 2);
        d += `L${n(along(p, a, cut))}Q${n(p)} ${n(along(p, b, cut))}`;
    }
    return d + `L${n(points[points.length - 1])}`;
}

export const length = (points: Pt[]) => points.slice(1).reduce((s, p, i) => s + Math.hypot(p[0] - points[i][0], p[1] - points[i][1]), 0);

/** Ломаная без первых cut пикселей: так отсоединённая станция висит, не доставая до развилки. */
export function trim(points: Pt[], cut: number): Pt[] {
    let rest = cut;
    for (let i = 1; i < points.length; i++) {
        const [ax, ay] = points[i - 1], [bx, by] = points[i];
        const step = Math.hypot(bx - ax, by - ay);
        if (step > rest) return [[ax + ((bx - ax) * rest) / step, ay + ((by - ay) * rest) / step], ...points.slice(i)];
        rest -= step;
    }
    return points.slice(-1);
}

/** Ветка от развилки к станции: под 45° прямо, а к дальним по высоте через общий ствол. */
function branch(forkX: number, trunkX: number, endX: number, base: number, y: number): Pt[] {
    const dy = y - base;
    const rise = Math.abs(dy);
    if (rise < 1) return [[forkX, base], [endX, base]];
    const run = trunkX - forkX;
    if (rise <= Math.max(run, (endX - forkX) * 0.6)) return [[forkX, base], [forkX + rise, y], [endX, y]];
    return [[forkX, base], [trunkX, base + Math.sign(dy) * run], [trunkX, y], [endX, y]];
}

export function layout(w: number, h: number, stations: number): Layout {
    const pad = w < 660 ? 20 : 28;
    const top = h < 340 ? 40 : 54;
    const n = Math.max(1, stations);
    const spacing = n > 1 ? Math.min(96, (h - 2 * top) / (n - 1)) : 0;
    // белый обод плитки тоньше, когда станциям тесно
    const ring = n > 1 && spacing < 64 ? 3 : 5;
    const tile = R(n > 1 ? clamp(30, spacing - 2 * ring - 4, 52) : 52);
    const base = R(h - clamp(84, h * 0.296, 112));
    // в узком месте (шаг настройки) подписей у станций нет: остаются одни значки
    const labelW = w < 560 ? 0 : R(clamp(112, w * 0.2, 196));
    const tileX = w - pad - (labelW ? labelW + 14 : 0) - tile;
    const forkX = R(tileX - clamp(64, w * 0.13, 124));
    const pcSize = w < 660 ? 44 : 52;
    const pcX = pad + 26;
    // не ближе ста пикселей к компьютеру: иначе подписи под ними слипаются
    const swX = R(pcX + Math.max(100, (forkX - pcX) * 0.36));
    const proxyR = w < 660 ? 32 : 38;
    const proxyX = R(Math.max(pcX + (forkX - pcX) * 0.785, swX + 102));
    const trunkX = R(forkX + Math.min(46, (tileX - forkX) * 0.4));
    const gap = clamp(8, (swX - 46 - pcX - pcSize / 2) * 0.4, 22);
    const word = R(clamp(28, w * 0.047, 42));
    const branches = Array.from({ length: stations }, (_, i): Branch => {
        const y = n > 1 ? R(h / 2 + (i - (n - 1) / 2) * spacing) : base;
        const points = branch(forkX, trunkX, tileX - 2, base, y);
        return { y, points, d: rounded(points), len: length(points) };
    });
    return {
        w, h, base, pad, word, wordTop: h < 340 ? 18 : 24, textMax: Math.min(400, trunkX - pad - 24),
        pcX, pcSize, swX, proxyX, proxyR, barX: proxyX - proxyR - 20, stopX: proxyX - proxyR - 14,
        forkX, trunkX, tileX, tile, ring, labelW, gap: [R(swX - 46 - gap), R(swX + 46 + gap)], branches,
    };
}

/** Мини-окно: одна линия без станций — компьютер, выключатель, прокси. */
export function miniLayout(w: number, h: number): Layout {
    const pad = 14, pcSize = 38, proxyR = 24;
    const base = R(h - proxyR - 14);
    const pcX = pad + pcSize / 2;
    const proxyX = w - pad - proxyR - 6;
    const swX = R(pcX + (proxyX - pcX) * 0.4);
    return {
        w, h, base, pad, word: 24, wordTop: 12, textMax: w - 2 * pad,
        pcX, pcSize, swX, proxyX, proxyR, barX: proxyX - proxyR - 20, stopX: proxyX - proxyR - 14,
        forkX: proxyX, trunkX: proxyX, tileX: proxyX, tile: 0, ring: 0, labelW: 0,
        gap: [swX - 46 - 14, swX + 46 + 14], branches: [],
    };
}
