// Пиксельные значки программ: из любого значка темы (SVG, PNG) — рисунок клетками, как если бы его
// нарисовали по сетке руками. Простое уменьшение даёт кашу: полоски толщиной в полклетки сереют,
// градиент распадается на случайные оттенки, край рвётся. Поэтому по шагам:
//   1. значок, уже нарисованный по сетке (Pixora, Pixelitos), узнаётся и остаётся своим: клетка в клетку;
//   2. у остальных отрезаются прозрачные поля — рисунок занимает всю сетку, кроме места под обводку;
//   3. палитра — k-средних в OKLab по крупной картинке: близкие тона градиента сходятся в 2–3 полосы;
//   4. цвет клетки — не среднее, а голосование: чистый цвет палитры; тонкая контрастная деталь
//      (штрих буквы, глаз) выигрывает и с меньшинством, иначе она пропала бы;
//   5. одиночные клетки-сор уходят к соседям, край — без рваных выступов;
//   6. свет сверху, тень снизу, тени чуть холоднее, блики теплее;
//   7. окраска: свои цвета, тона палитры или любого цвета, с силой от 0 до 1;
//   8. обводка — тёмный тон соседней клетки, а не чёрная линия вокруг всего.

use crate::gfx::{Img, C};
use crate::theme::Theme;
use std::collections::HashMap;

/// обводка значка
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Edge {
    /// тёмный тон своего же цвета
    #[default]
    Soft,
    /// сплошная тёмная, как раньше
    Dark,
    Off,
}

impl Edge {
    pub fn from_id(s: &str) -> Edge {
        match s {
            "dark" => Edge::Dark,
            "none" => Edge::Off,
            _ => Edge::Soft,
        }
    }
}

/// как рисовать пиксельные значки
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PixStyle {
    /// тона окраски: обводка и четыре от тёмного к светлому
    pub ramp: [u32; 5],
    /// красить в тона (иначе свои цвета значка)
    pub tint: bool,
    /// сила окраски 0..1: на 0.5 значки ещё различимы по цвету, но уже одной гаммы
    pub mix: f32,
    pub edge: Edge,
    /// клетка в пикселях: 0 — по размеру значка
    pub cell: i32,
    /// сочность своих цветов: 1 — как в значке
    pub vivid: f32,
    /// свет сверху и тень снизу
    pub shade: bool,
}

impl PixStyle {
    pub const fn new(ramp: [u32; 5]) -> PixStyle {
        PixStyle { ramp, tint: false, mix: 1.0, edge: Edge::Soft, cell: 0, vivid: 1.1, shade: true }
    }

    /// из style.json или настроек шелла: ключи icon*
    pub fn from_json(v: &serde_json::Value, theme: &Theme) -> PixStyle {
        let f = |k: &str, d: f32| v.get(k).and_then(|x| x.as_f64()).map_or(d, |x| x as f32);
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("");
        let b = |k: &str, d: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
        PixStyle {
            ramp: ramp(theme, s("iconTone")),
            tint: b("iconTint", false),
            mix: f("iconMix", 1.0).clamp(0.0, 1.0),
            edge: Edge::from_id(s("iconEdge")),
            cell: v.get("iconCell").and_then(|x| x.as_i64()).unwrap_or(0).clamp(0, 6) as i32,
            vivid: f("iconVivid", 1.1).clamp(0.0, 2.0),
            shade: b("iconShade", true),
        }
    }
}

/// тона окраски по её имени: "" — акцент палитры, "duo" — тень другого тона, "mono" — без цвета,
/// "#rrggbb" — свой цвет
pub fn ramp(t: &Theme, tone: &str) -> [u32; 5] {
    if tone == "mono" {
        // серые с лёгким оттенком текста темы
        let [_, a, b] = lab(t.text.0);
        return [0.12, 0.32, 0.54, 0.76, 0.95].map(|l| lab_hex([l, a * 0.5, b * 0.5]));
    }
    let base = match (tone, crate::theme::parse_hex(tone)) {
        ("duo", _) => t.red,
        (_, Some(c)) => C(c),
        _ => return t.icon_ramp(),
    };
    let [l, a, b] = lab(base.0);
    // серому цвету оттенок взять неоткуда — и не надо
    let (chroma, hue) = ((a * a + b * b).sqrt(), b.atan2(a));
    let turn = if tone == "duo" { [-1.9, -1.5, -0.7, 0.0, 0.5] } else { [-0.25, -0.18, 0.0, 0.08, 0.15] };
    let mid = l.clamp(0.5, 0.72);
    let ls = [0.14, mid * 0.58, mid * 0.84, mid * 1.12, 0.93];
    let ks = [0.35, 0.8, 1.0, 0.85, 0.28];
    let mut out = [0u32; 5];
    for i in 0..5 {
        let (h, c) = (hue + turn[i], chroma * ks[i]);
        out[i] = lab_hex([ls[i].min(0.97), c * h.cos(), c * h.sin()]);
    }
    out
}

type Lab = [f32; 3];

fn to_lin(v: u8) -> f32 {
    static T: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        std::array::from_fn(|i| {
            let x = i as f32 / 255.0;
            if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        })
    })[v as usize]
}

/// цвет → OKLab: расстояния в нём близки к тому, что видит глаз
fn lab(c: u32) -> Lab {
    let (r, g, b) = (to_lin((c >> 16) as u8), to_lin((c >> 8) as u8), to_lin(c as u8));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

fn lab_hex([l, a, b]: Lab) -> u32 {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let f = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0 + 0.5) as u32
    };
    0xff00_0000 | f(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_) << 16 | f(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_) << 8 | f(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_)
}

fn d2(a: &Lab, b: &Lab) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// сетка пиксельного значка размера size: (клеток по стороне, px в клетке). Клетка растёт
/// ступенями, чтобы значок в любом месте читался как рисунок 16–30 клеток, а не как мыло
pub fn grid(size: i32) -> (i32, i32) {
    grid_of(size, 0)
}

fn grid_of(size: i32, cell: i32) -> (i32, i32) {
    let auto = match size {
        ..=29 => 1,
        30..=59 => 2,
        60..=89 => 3,
        _ => 4,
    };
    // крупнее, чем 8 клеток на значок, — уже не рисунок
    let cell = if cell > 0 { cell.min((size / 8).max(1)) } else { auto };
    ((size / cell).max(1), cell)
}

/// в каком размере брать исходник для значка size: в клетке должно быть из чего голосовать, и
/// сторона кратна 16, 24, 32 и 48 — тогда нарисованное по этим сеткам ложится ровно
pub fn source_size(size: i32, st: &PixStyle) -> i32 {
    let (g, _) = grid_of(size, st.cell);
    if g * 4 <= 96 { 96 } else { 192 }
}

/// цвет пикселя без предумножения; прозрачный — None
fn solid(p: u32, min: u32) -> Option<u32> {
    let a = p >> 24;
    if a < min {
        return None;
    }
    let un = |v: u32| ((v * 255 + a / 2) / a).min(255);
    Some(0xff00_0000 | un((p >> 16) & 255) << 16 | un((p >> 8) & 255) << 8 | un(p & 255))
}

/// значок уже нарисован по сетке n×n (n от 12 до 48): все квадраты side/n одного цвета. Возвращает клетки
fn native(src: &Img) -> Option<(i32, Vec<Option<u32>>)> {
    if src.w != src.h || src.w < 12 {
        return None;
    }
    let s = src.w;
    'size: for n in [16, 12, 18, 20, 22, 24, 32, 48] {
        if s % n != 0 || s / n < 2 {
            continue;
        }
        let k = s / n;
        let mut cells = Vec::with_capacity((n * n) as usize);
        for cy in 0..n {
            for cx in 0..n {
                let at = |x: i32, y: i32| src.px[((cy * k + y) * s + cx * k + x) as usize];
                let first = at(k / 2, k / 2);
                for y in 0..k {
                    for x in 0..k {
                        let p = at(x, y);
                        // сглаживание SVG оставляет единицы разницы
                        let near = (0..4).all(|i| ((p >> (i * 8)) & 255).abs_diff((first >> (i * 8)) & 255) <= 6);
                        if !near {
                            continue 'size;
                        }
                    }
                }
                cells.push(solid(first, 96));
            }
        }
        return Some((n, cells));
    }
    None
}

/// палитра картинки: до k цветов OKLab и номер цвета для каждого ведра оттенков (5 бит на канал)
fn palette(px: &[Option<u32>], k: usize) -> (Vec<Lab>, HashMap<u16, u8>) {
    let bucket = |c: u32| ((c >> 19 & 31) << 10 | (c >> 11 & 31) << 5 | (c >> 3 & 31)) as u16;
    let mut hist: HashMap<u16, ([u32; 3], u32)> = HashMap::new();
    for c in px.iter().flatten() {
        let e = hist.entry(bucket(*c)).or_default();
        e.0[0] += c >> 16 & 255;
        e.0[1] += c >> 8 & 255;
        e.0[2] += c & 255;
        e.1 += 1;
    }
    let mut pts: Vec<(u16, Lab, f32)> = hist
        .into_iter()
        .map(|(b, (s, n))| (b, lab((s[0] / n) << 16 | (s[1] / n) << 8 | (s[2] / n)), n as f32))
        .collect();
    // порядок HashMap случаен, а значок должен выходить одинаковым каждый раз
    pts.sort_unstable_by_key(|p| p.0);
    let total: f32 = pts.iter().map(|p| p.2).sum();
    if pts.is_empty() {
        return (vec![], HashMap::new());
    }
    // первые центры: самый частый цвет, дальше — самый далёкий от выбранных с поправкой на долю
    // (без неё центр доставался бы полупиксельным переходам на краях)
    let mut cen: Vec<Lab> = vec![pts.iter().max_by(|a, b| a.2.total_cmp(&b.2)).map(|p| p.1).unwrap_or_default()];
    while cen.len() < k {
        let far = pts.iter().map(|p| (p.1, cen.iter().map(|c| d2(c, &p.1)).fold(f32::MAX, f32::min) * (p.2 / total).powf(0.6))).max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((c, d)) if d > 0.000_04 => cen.push(c),
            _ => break,
        }
    }
    let near = |cen: &[Lab], p: &Lab| (0..cen.len()).min_by(|&a, &b| d2(&cen[a], p).total_cmp(&d2(&cen[b], p))).unwrap_or(0);
    for _ in 0..6 {
        let mut sum = vec![[0f32; 4]; cen.len()];
        for (_, c, n) in &pts {
            let s = &mut sum[near(&cen, c)];
            for i in 0..3 {
                s[i] += c[i] * n;
            }
            s[3] += n;
        }
        for (c, s) in cen.iter_mut().zip(&sum) {
            if s[3] > 0.0 {
                *c = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
            }
        }
    }
    // почти одинаковые тона — один
    let mut i = 0;
    while i < cen.len() {
        if (0..i).any(|j| d2(&cen[i], &cen[j]) < 0.0012) {
            cen.remove(i);
        } else {
            i += 1;
        }
    }
    let map = pts.iter().map(|(b, c, _)| (*b, near(&cen, c) as u8)).collect();
    (cen, map)
}

/// рамка непрозрачного: (x0, y0, x1, y1), правый и нижний край не входят
fn bounds(src: &Img) -> Option<(i32, i32, i32, i32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (src.w, src.h, 0, 0);
    for y in 0..src.h {
        for x in 0..src.w {
            if src.px[(y * src.w + x) as usize] >> 24 >= 110 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// клетки сетки g×g из гладкого значка; край сетки шириной в rim оставлен под обводку
fn redraw(src: &Img, g: i32, rim: i32) -> Vec<Option<Lab>> {
    let mut out = vec![None; (g * g) as usize];
    let Some((x0, y0, x1, y1)) = bounds(src) else { return out };
    let room = (g - 2 * rim).max(1);
    let full = src.w.max(src.h) as f32;
    // рисунок растёт до полей, но не больше чем на пятую часть: маленький значок задуман маленьким
    let side = ((x1 - x0).max(y1 - y0) as f32).max(full / 1.2);
    let step = side / room as f32;
    let (cx, cy) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
    // нечётная ширина рисунка в клетках — центр на середине клетки: симметричное остаётся симметричным
    let snap = |lo: i32, hi: i32| {
        let n = ((hi - lo) as f32 / step).round() as i32;
        if (n + g) % 2 != 0 { 0.5 } else { 0.0 }
    };
    let (ox, oy) = (cx - (g as f32 / 2.0 + snap(x0, x1)) * step, cy - (g as f32 / 2.0 + snap(y0, y1)) * step);

    let flat: Vec<Option<u32>> = src.px.iter().map(|p| solid(*p, 128)).collect();
    let k = (g / 3).clamp(5, 9) as usize;
    let (pal, which) = palette(&flat, k);
    if pal.is_empty() {
        return out;
    }
    let bucket = |c: u32| ((c >> 19 & 31) << 10 | (c >> 11 & 31) << 5 | (c >> 3 & 31)) as u16;
    let idx: Vec<u8> = flat.iter().map(|c| c.and_then(|c| which.get(&bucket(c)).copied()).unwrap_or(255)).collect();
    let mut share = vec![0u32; pal.len()];
    for i in idx.iter().filter(|i| **i != 255) {
        share[*i as usize] += 1;
    }

    let mut cell: Vec<Option<u8>> = vec![None; (g * g) as usize];
    let mut cover = vec![0f32; (g * g) as usize];
    let mut votes = vec![0f32; pal.len()];
    for gy in 0..g {
        for gx in 0..g {
            let (sx0, sy0) = (ox + gx as f32 * step, oy + gy as f32 * step);
            let (sx1, sy1) = (sx0 + step, sy0 + step);
            votes.iter_mut().for_each(|v| *v = 0.0);
            let mut alpha = 0f32;
            // пиксель на границе клеток делится между ними по площади: иначе симметричное кривится
            for y in (sy0.floor() as i32).max(0)..(sy1.ceil() as i32).min(src.h) {
                let wy = sy1.min(y as f32 + 1.0) - sy0.max(y as f32);
                for x in (sx0.floor() as i32).max(0)..(sx1.ceil() as i32).min(src.w) {
                    let w = wy * (sx1.min(x as f32 + 1.0) - sx0.max(x as f32));
                    let i = (y * src.w + x) as usize;
                    alpha += w * (src.px[i] >> 24) as f32;
                    if idx[i] != 255 {
                        votes[idx[i] as usize] += w;
                    }
                }
            }
            let i = (gy * g + gx) as usize;
            cover[i] = alpha / (step * step * 255.0);
            let n: f32 = votes.iter().sum();
            let Some(top) = (0..pal.len()).max_by(|&a, &b| votes[a].total_cmp(&votes[b])).filter(|_| n > 0.0) else { continue };
            // тонкий контрастный штрих: редкий на значке цвет берёт клетку и с третью голосов
            let thin = (0..pal.len())
                .filter(|&j| j != top && votes[j] >= n * 0.36 && share[j] * 2 < share[top] && d2(&pal[j], &pal[top]) > 0.045)
                .max_by(|&a, &b| votes[a].total_cmp(&votes[b]));
            cell[i] = Some(thin.unwrap_or(top) as u8);
        }
    }

    // силуэт: половина клетки; одиночные выступы срезать, одиночные дырки залить
    let raw: Vec<bool> = cover.iter().map(|c| *c >= 0.48).collect();
    let at = |m: &[bool], x: i32, y: i32| x >= 0 && y >= 0 && x < g && y < g && m[(y * g + x) as usize];
    let n4 = |m: &[bool], x: i32, y: i32| [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().filter(|(a, b)| at(m, x + a, y + b)).count();
    let mut on = raw.clone();
    for y in 0..g {
        for x in 0..g {
            let i = (y * g + x) as usize;
            let k = n4(&raw, x, y);
            if raw[i] && k == 0 || raw[i] && k == 1 && cover[i] < 0.7 {
                on[i] = false;
            } else if !raw[i] && (k == 4 || k == 3 && cover[i] > 0.25) {
                on[i] = true;
            }
        }
    }
    // сор: клетка, у которой нет ни одного соседа своего цвета, а на соседей она похожа
    let mut votes = vec![0u32; pal.len()];
    let near8 = |x: i32, y: i32| (-1..=1).flat_map(move |b| (-1..=1).map(move |a| (x + a, y + b))).filter(move |p| *p != (x, y));
    for _ in 0..2 {
        let old = cell.clone();
        for y in 0..g {
            for x in 0..g {
                let i = (y * g + x) as usize;
                let Some(me) = old[i].filter(|_| on[i]) else { continue };
                votes.iter_mut().for_each(|v| *v = 0);
                for (a, b) in near8(x, y).filter(|(a, b)| at(&on, *a, *b)) {
                    if let Some(c) = old[(b * g + a) as usize] {
                        votes[c as usize] += if a == x || b == y { 2 } else { 1 };
                    }
                }
                let Some(top) = (0..pal.len()).max_by_key(|&j| votes[j]) else { continue };
                if votes[me as usize] == 0 && votes[top] >= 5 && d2(&pal[me as usize], &pal[top]) < 0.03 {
                    cell[i] = Some(top as u8);
                }
            }
        }
    }
    for (i, o) in out.iter_mut().enumerate() {
        if on[i] {
            // залитая дырка без своих голосов берёт цвет соседа
            let c = cell[i].or_else(|| near8(i as i32 % g, i as i32 / g).filter(|(a, b)| at(&on, *a, *b)).find_map(|(a, b)| cell[(b * g + a) as usize]));
            *o = c.map(|c| pal[c as usize]);
        }
    }
    out
}

/// цвет по тонам окраски: v 0..1 от тёмного к светлому, между тонами — смесь
fn tone(ramp: &[Lab; 4], v: f32) -> Lab {
    let x = v.clamp(0.0, 1.0) * 3.0;
    let i = (x as usize).min(2);
    let k = x - i as f32;
    std::array::from_fn(|c| ramp[i][c] + (ramp[i + 1][c] - ramp[i][c]) * k)
}

/// картинка → пиксельный значок size×size (по шагам — в начале файла)
pub fn pixelate(src: &Img, size: i32, st: &PixStyle) -> Img {
    if size <= 0 || size > 4096 || src.w <= 0 || src.h <= 0 || src.px.len() < (src.w * src.h) as usize {
        return Img { w: 0, h: 0, px: vec![] };
    }
    let (mut g, mut cell) = grid_of(size, st.cell);
    let rim = i32::from(st.edge != Edge::Off);
    let mut own = false;
    let mut cells: Vec<Option<Lab>> = match native(src).filter(|(n, _)| *n <= size) {
        // свой рисунок: самая крупная целая клетка, что влезает
        Some((n, c)) => {
            own = true;
            (g, cell) = (n, (size / n).max(1));
            c.into_iter().map(|c| c.map(lab)).collect()
        }
        None => redraw(src, g, rim),
    };
    let ink = |cells: &[Option<Lab>], x: i32, y: i32| if x >= 0 && y >= 0 && x < g && y < g { cells[(y * g + x) as usize] } else { None };

    // свои цвета: сочнее, тени холоднее, блики теплее. Чужой рисунок по сетке не правим
    if !own {
        for c in cells.iter_mut().flatten() {
            let v = c[0] - 0.55;
            c[1] = c[1] * st.vivid + v * 0.012;
            c[2] = c[2] * st.vivid + v * 0.022;
            c[0] = (0.55 + v * 1.07).clamp(0.06, 0.985);
        }
    }
    if st.tint && st.mix > 0.0 {
        let r: [Lab; 4] = std::array::from_fn(|i| lab(st.ramp[i + 1]));
        let mut ls: Vec<f32> = cells.iter().flatten().map(|c| c[0]).collect();
        ls.sort_unstable_by(f32::total_cmp);
        let q = |k: f32| ls.get((ls.len().saturating_sub(1) as f32 * k) as usize).copied().unwrap_or(0.5);
        let (lo, hi) = (q(0.02), q(0.98));
        for c in cells.iter_mut().flatten() {
            // значок одного тона — средний тон окраски, а не самый тёмный
            let v = if hi - lo < 0.08 { 0.55 } else { (c[0] - lo) / (hi - lo) };
            let want = tone(&r, v);
            for i in 0..3 {
                c[i] += (want[i] - c[i]) * st.mix.min(1.0);
            }
        }
    }
    if st.shade && !own {
        let flat = cells.clone();
        for y in 0..g {
            for x in 0..g {
                let (up, down) = (ink(&flat, x, y - 1).is_none(), ink(&flat, x, y + 1).is_none());
                if let Some(c) = cells[(y * g + x) as usize].as_mut() {
                    // клетка между двумя краями — тонкая линия: её не трогаем
                    if up != down {
                        c[0] = (c[0] + if up { 0.055 } else { -0.075 }).clamp(0.05, 0.99);
                    }
                }
            }
        }
    }

    let off = (size - g * cell) / 2;
    let mut px = vec![0u32; size as usize * size as usize];
    let mut put = |x: i32, y: i32, c: u32| {
        for dy in 0..cell {
            for dx in 0..cell {
                let (a, b) = (off + x * cell + dx, off + y * cell + dy);
                if a >= 0 && b >= 0 && a < size && b < size {
                    px[(b * size + a) as usize] = c;
                }
            }
        }
    };
    for y in 0..g {
        for x in 0..g {
            if let Some(c) = ink(&cells, x, y) {
                put(x, y, lab_hex(c));
            }
        }
    }
    // у рисунка по сетке обводка своя (или её нет нарочно); сплошную тёмную просят прямо
    if st.edge == Edge::Dark || st.edge == Edge::Soft && !own {
        let out = off / cell.max(1);
        for y in -out..g + out {
            for x in -out..g + out {
                if ink(&cells, x, y).is_some() {
                    continue;
                }
                let sides = [(0, 1), (0, -1), (1, 0), (-1, 0)].map(|(a, b)| ink(&cells, x + a, y + b));
                let n = sides.iter().flatten().count();
                if n == 0 {
                    continue;
                }
                if st.edge == Edge::Dark {
                    put(x, y, st.ramp[0] | 0xff00_0000);
                    continue;
                }
                let mut c = [0f32; 3];
                for s in sides.iter().flatten() {
                    for i in 0..3 {
                        c[i] += s[i] / n as f32;
                    }
                }
                // сверху обводка светлее (клетка под ней — верхний край рисунка), снизу темнее. Тёмному
                // значку тёмная обводка не видна на тёмной панели — ему чуть светлее себя
                let k = if sides[0].is_some() { 0.60 } else { 0.42 };
                let l = if c[0] < 0.30 { c[0] + 0.17 } else { c[0] * k };
                put(x, y, lab_hex([l, c[1] * 0.75, c[2] * 0.75]));
            }
        }
    }
    Img { w: size, h: size, px }
}

/// отпечаток вида для кеша
pub fn stamp(st: &PixStyle) -> u64 {
    let mut h = crate::FNV0;
    for v in st.ramp.into_iter().chain([st.tint as u32, st.mix.to_bits(), st.edge as u32, st.cell as u32, st.vivid.to_bits(), st.shade as u32]) {
        h = crate::fnv(h, &v.to_le_bytes());
    }
    h
}

/// цвета-образцы для настроек: из чего значок будет окрашен
pub fn swatch(r: &[u32; 5]) -> [C; 4] {
    std::array::from_fn(|i| C(r[i + 1] | 0xff00_0000))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAMP: [u32; 5] = [0xff10_1010, 0xff40_2020, 0xff80_4040, 0xffc0_6060, 0xfff0_e0e0];

    fn disc(n: i32, c: u32) -> Img {
        let r = n as f32 / 2.0 - 2.0;
        let px = (0..n * n).map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5 - n as f32 / 2.0, (i / n) as f32 + 0.5 - n as f32 / 2.0);
            if x * x + y * y <= r * r { c } else { 0 }
        });
        Img { w: n, h: n, px: px.collect() }
    }

    #[test]
    fn oklab_goes_there_and_back() {
        for c in [0xff00_0000u32, 0xffff_ffff, 0xffc4_161c, 0xff12_3456, 0xff69_7fa8] {
            let b = lab_hex(lab(c));
            for s in [0, 8, 16] {
                assert!((c >> s & 255).abs_diff(b >> s & 255) <= 1, "{c:x} -> {b:x}");
            }
        }
    }

    /// рисунок по сетке 16×16 остаётся клетка в клетку
    #[test]
    fn pixel_art_is_kept() {
        let art = |x: i32, y: i32| match (x + y * 3) % 5 {
            0 => 0u32,
            1 => 0xffc4_161c,
            2 => 0xff30_a0e0,
            _ => 0xfff0_f0f0,
        };
        let src = Img { w: 96, h: 96, px: (0..96 * 96).map(|i| art(i % 96 / 6, i / 96 / 6)).collect() };
        let mut st = PixStyle::new(RAMP);
        st.edge = Edge::Soft;
        let out = pixelate(&src, 48, &st);
        for y in 0..48 {
            for x in 0..48 {
                let (got, want) = (out.px[(y * 48 + x) as usize], art(x / 3, y / 3));
                assert!((0..4).all(|i| (got >> (i * 8) & 255).abs_diff(want >> (i * 8) & 255) <= 1), "{x},{y}: {got:x} != {want:x}");
            }
        }
    }

    #[test]
    fn a_disc_stays_symmetric_whole_and_the_same_every_time() {
        let src = disc(96, 0xff30_60c0);
        let st = PixStyle::new(RAMP);
        for size in [24, 32, 40, 48, 63] {
            let a = pixelate(&src, size, &st);
            assert_eq!(a.px, pixelate(&src, size, &st).px);
            for y in 0..size {
                for x in 0..size / 2 {
                    let (l, r) = (a.px[(y * size + x) as usize], a.px[(y * size + size - 1 - x) as usize]);
                    assert_eq!(l >> 24, r >> 24, "{size}: {x},{y}");
                }
            }
            assert!(a.px[(size / 2 * size + size / 2) as usize] >> 24 == 255);
        }
    }

    #[test]
    fn tint_moves_every_colour_onto_the_ramp_and_mix_goes_half_way() {
        let src = disc(96, 0xff20_c040);
        let mut st = PixStyle { tint: true, edge: Edge::Off, shade: false, ..PixStyle::new(RAMP) };
        let mid = |i: &Img| i.px[(i.w * i.h / 2 + i.w / 2) as usize];
        let full = mid(&pixelate(&src, 40, &st));
        assert!(full >> 16 & 255 > full >> 8 & 255, "красные тона, а вышло {full:x}");
        st.mix = 0.0;
        let own = mid(&pixelate(&src, 40, &st));
        assert!(own >> 8 & 255 > own >> 16 & 255, "свой зелёный, а вышло {own:x}");
        st.mix = 0.5;
        let half = mid(&pixelate(&src, 40, &st));
        assert!(half != own && half != full);
    }

    #[test]
    fn odd_sources_do_not_panic() {
        let st = PixStyle::new(RAMP);
        assert_eq!(pixelate(&Img { w: 0, h: 0, px: vec![] }, 40, &st).w, 0);
        assert!(pixelate(&Img { w: 5, h: 90, px: vec![0xffff_ffff; 450] }, 40, &st).px.iter().any(|p| *p != 0));
        assert!(pixelate(&Img { w: 64, h: 64, px: vec![0; 4096] }, 40, &st).px.iter().all(|p| *p == 0));
        for size in [1, 2, 3, 7, 200] {
            assert_eq!(pixelate(&disc(64, 0xff80_8080), size, &st).w, size);
        }
    }

    #[test]
    fn ramps_go_from_dark_to_light() {
        let t = Theme::new(0x69_7fa8, 1.0, 0.8, 0.0, 1.0, false);
        for tone in ["duo", "mono", "#c4161c", "#808080"] {
            let r = ramp(&t, tone);
            assert!(r.windows(2).all(|w| lab(w[0])[0] < lab(w[1])[0]), "{tone}: {r:x?}");
        }
        assert_eq!(ramp(&t, ""), t.icon_ramp());
    }
}
