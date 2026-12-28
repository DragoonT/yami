// Визуализаторы музыки: двенадцать видов из одного кадра звука (spectrum.rs). Всё — целыми клетками,
// цвета — лестницей из четырёх тонов с узором Байера между ними; откуда тона, решает настройка (тема,
// обложка, радуга от акцента, один цвет). Состояния у рисования нет: пики, следы и часы хранит
// Spectrum, поэтому один звук рисуется сразу в баре, всплывашке и на столе.

use crate::app::State;
use crate::cover::hash;
use crate::gfx::{BAYER, C, R};
use crate::spectrum::{Spectrum, HIST, WAVE};
use crate::theme::{from_hsv, hsv, scale_v, Theme};
use crate::ui::Ui;
use std::f32::consts::TAU;

pub const STYLES: &[(&str, &str)] = &[
    ("bars", "столбики"),
    ("blocks", "клетки"),
    ("wave", "волна"),
    ("line", "линия"),
    ("dots", "точки"),
    ("scope", "осциллограф"),
    ("flame", "пламя"),
    ("fall", "водопад"),
    ("ring", "кольцо"),
    ("stars", "звёзды"),
    ("city", "город"),
    ("rain", "дождь"),
];
pub const COLORS: &[(&str, &str)] = &[("cover", "из обложки"), ("theme", "тема"), ("hue", "радуга"), ("mono", "один цвет")];

/// лестница цветов: низ, середина, верх, вершина
pub type Ramp = [C; 4];

/// лестница по настройке; c — цвет места (акцент или цвет виджета)
pub fn ramp(st: &State, t: &Theme, c: C) -> Ramp {
    let top = |c: C| if t.light { scale_v(c, 0.7) } else { scale_v(c, 1.3).lerp_rgb(t.text_hi, 0.45) };
    match st.set.music.color.as_str() {
        "cover" if st.scene.img.is_some() => {
            let [a, b, d] = st.scene.tones(st);
            [scale_v(b, 0.7), a, d, top(d)]
        }
        "hue" => {
            let (h, s, v) = hsv(c);
            let at = |d: f32| from_hsv((h + d).rem_euclid(1.0), s.max(0.55), v.max(0.75));
            [at(0.0), at(0.14), at(0.3), at(0.46)]
        }
        "mono" => [c, c, c, c],
        _ => [scale_v(c, 0.6), c, scale_v(c, 1.3), top(c)],
    }
}

/// клетка (x, y) на доле k лестницы: между соседними тонами — узор Байера, у гладких стилей — переход
fn tone(ramp: &Ramp, k: f32, x: i32, y: i32, smooth: bool) -> C {
    let p = k.clamp(0.0, 1.0) * 3.0;
    let i = (p as usize).min(2);
    let f = p - i as f32;
    if smooth {
        return ramp[i].lerp_rgb(ramp[i + 1], f);
    }
    let on = f > (BAYER[(y & 3) as usize][(x & 3) as usize] as f32 + 0.5) / 16.0;
    ramp[i + usize::from(on)]
}

/// клетка узора видна при доле k
fn dots(k: f32, x: i32, y: i32) -> bool {
    k > (BAYER[(y & 3) as usize][(x & 3) as usize] as f32 + 0.5) / 16.0
}

/// поле рисования
struct G<'a> {
    r: R,
    /// сторона клетки
    q: i32,
    ramp: Ramp,
    v: &'a Spectrum,
    t: Theme,
    smooth: bool,
    peaks: bool,
}

/// вид, который в мелком месте (модуль бара) читается: сложным там не развернуться
fn small(style: &str) -> &str {
    match style {
        "ring" | "stars" | "city" | "fall" | "rain" => "bars",
        s => s,
    }
}

/// визуализатор style в r; c — цвет места. Музыка стоит — ровная нить
pub fn draw(ui: &mut Ui, st: &State, r: R, style: &str, c: C) {
    draw_of(ui, st, &st.viz, r, style, c);
}

/// то же от данного звука (образцы в настройках)
pub fn draw_of(ui: &mut Ui, st: &State, v: &Spectrum, r: R, style: &str, c: C) {
    if r.w < 4 || r.h < 4 {
        return;
    }
    let m = &st.set.music;
    let tiny = r.h < 28;
    let style = if tiny { small(style) } else { style };
    let mut ramp = ramp(st, &ui.t, c);
    if m.beat && v.on && st.set.anim() {
        // удар — вся лестница на миг светлее
        for x in ramp.iter_mut() {
            *x = x.lerp_rgb(ui.t.text_hi, v.f.beat * 0.22);
        }
    }
    let q = if tiny { 1 } else { m.cell.clamp(1, 4) };
    // отражение — у видов, что стоят на полу, и только когда есть место
    let floor = matches!(style, "bars" | "blocks" | "line" | "dots") && m.reflect && r.h >= 44;
    let body = if floor { R::new(r.x, r.y, r.w, r.h * 3 / 4 / q * q) } else { r };
    let g = G { r: body, q, ramp, v, t: ui.t, smooth: ui.cv.style.smooth, peaks: m.peaks && !tiny };
    ui.cv.push_clip(r);
    if !v.on && !matches!(style, "stars" | "city" | "ring") {
        idle(ui, &g, style);
        ui.cv.pop_clip();
        return;
    }
    match style {
        "blocks" => blocks(ui, &g),
        "wave" => wave(ui, &g),
        "line" => line(ui, &g),
        "dots" => dotted(ui, &g),
        "scope" => scope(ui, &g),
        "flame" => flame(ui, &g),
        "fall" => fall(ui, &g),
        "ring" => ring(ui, st, &g),
        "stars" => stars(ui, &g),
        "city" => city(ui, &g),
        "rain" => rain(ui, &g),
        _ => bars(ui, &g),
    }
    if floor {
        reflect(ui, R::new(r.x, body.bottom(), r.w, r.bottom() - body.bottom()), body, q);
    }
    if m.sparks && !tiny && !matches!(style, "stars" | "city" | "ring" | "fall") {
        for s in &v.sparks {
            let k = s.life.clamp(0.0, 1.0);
            let (x, y) = (body.x + (s.x * body.w as f32) as i32 / q * q, body.y + (s.y * body.h as f32) as i32 / q * q);
            let d = if k > 0.5 { q + 1 } else { q };
            ui.cv.dot_mark(R::new(x, y, d, d), g.ramp[3].fade(k.min(0.95)));
        }
    }
    ui.cv.pop_clip();
}

/// тишина: редкие клетки на полу (у волны и осциллографа — посередине)
fn idle(ui: &mut Ui, g: &G, style: &str) {
    let r = g.r;
    let y = if matches!(style, "wave" | "scope") { r.y + r.h / 2 - g.q / 2 } else { r.bottom() - g.q.max(2) };
    let step = if r.h < 28 { 3 } else { 6 };
    for x in (0..r.w).step_by(step) {
        ui.cv.dot_mark(R::new(r.x + x, y, step as i32 / 2 + 1, g.q.max(2)), g.ramp[1].fade(0.45));
    }
}

/// столбики на всю ширину: сколько их, ширина одного и промежуток; остаток — поровну по краям
fn columns(r: R, want: i32, gap: i32) -> (i32, i32, i32) {
    let n = ((r.w + gap) / (want + gap)).max(1);
    let w = ((r.w + gap) / n - gap).max(1);
    (n, w, r.x + (r.w - n * (w + gap) + gap) / 2)
}

/// отражение: нижняя часть поля зеркалом, чем дальше от пола, тем реже клетки (в гладком виде — прозрачнее)
fn reflect(ui: &mut Ui, to: R, from: R, q: i32) {
    let (ox, oy) = (ui.cv.ox, ui.cv.oy);
    let clip = ui.cv.clip_rect();
    let smooth = ui.cv.style.smooth;
    for j in 0..to.h - 1 {
        let (dy, sy) = (to.y + 1 + j + oy, from.bottom() - 1 - j * 2 + oy);
        if dy < clip.y || dy >= clip.bottom() || sy < clip.y {
            continue;
        }
        let k = (1.0 - j as f32 / to.h as f32) * 0.62;
        for x in (to.x + ox).max(clip.x)..(to.right() + ox).min(clip.right()) {
            if !smooth && !dots(k, (x - to.x - ox) / q, j / q) {
                continue;
            }
            // пустой фон не копируем: зеркалится только то, что ярче пола
            ui.cv.mirror(x, dy, sy, if smooth { k * 0.55 } else { 0.5 });
        }
    }
}

/// гладкий столбик: верх скруглён, цвет плавно меняется по высоте поля
fn pill(ui: &mut Ui, g: &G, b: R) {
    let rad = b.w / 2;
    for y in b.y..b.bottom() {
        let c = tone(&g.ramp, (g.r.bottom() - 1 - y) as f32 / g.r.h as f32 * 1.1, 0, 0, true);
        let row = R::new(b.x, y, b.w, 1);
        if y < b.y + rad {
            ui.cv.push_clip(row);
            ui.cv.rounded(R::new(b.x, b.y, b.w, b.h + rad), rad, c);
            ui.cv.pop_clip();
        } else {
            ui.cv.fill(row, c);
        }
    }
}

/// точки гладкой кривой поля: y_at(0..1) — высота от верха, шаг — 2 px
fn curve(r: R, y_at: impl Fn(f32) -> f32) -> Vec<(f32, f32)> {
    let n = (r.w / 2).max(1);
    (0..=n).map(|i| (r.x as f32 + r.w as f32 * i as f32 / n as f32, r.y as f32 + y_at(i as f32 / n as f32))).collect()
}

fn bars(ui: &mut Ui, g: &G) {
    let r = g.r;
    let (want, gap) = if r.h < 28 { (2, 1) } else { ((r.w / 64).clamp(2, 6).max(g.q * 2), g.q.max(1)) };
    let (n, w, x0) = columns(r, want, gap);
    for i in 0..n {
        let x = x0 + i * (w + gap);
        let v = g.v.col(i, n);
        if g.smooth {
            let h = ((v * r.h as f32) as i32).max(w.min(3));
            pill(ui, g, R::new(x, r.bottom() - h, w, h));
            if g.peaks {
                let p = (g.v.peak((i as f32 + 0.5) / n as f32).max(v) * r.h as f32) as i32;
                ui.cv.dot_mark(R::new(x, (r.bottom() - p - 4).max(r.y), w, 2), g.ramp[3]);
            }
            continue;
        }
        let h = ((v * r.h as f32) as i32 / g.q * g.q).max(g.q);
        for j in 0..h / g.q {
            let y = r.bottom() - (j + 1) * g.q;
            // цвет — по высоте на поле, поэтому верхушки громких столбиков горят
            let k = j as f32 * g.q as f32 / r.h as f32 * 1.1;
            if w <= g.q {
                ui.cv.fill(R::new(x, y, w, g.q), tone(&g.ramp, k, i, j, false));
                continue;
            }
            for (c, dx) in (0..w).step_by(g.q as usize).enumerate() {
                ui.cv.fill(R::new(x + dx, y, g.q.min(w - dx), g.q), tone(&g.ramp, k, c as i32 + i, j, false));
            }
        }
        // светлая грань слева, тёмная справа: столбик объёмный
        if w >= 4 {
            ui.cv.fill(R::new(x, r.bottom() - h, 1, h), g.t.text_hi.alpha(0.22));
            ui.cv.fill(R::new(x + w - 1, r.bottom() - h, 1, h), C(0xff00_0000).alpha(0.26));
        }
        if g.peaks {
            let p = (g.v.peak((i as f32 + 0.5) / n as f32).max(v) * r.h as f32) as i32 / g.q * g.q;
            let y = (r.bottom() - p - g.q * 2).max(r.y);
            ui.cv.fill(R::new(x, y, w, g.q.max(2)), g.ramp[3]);
        }
    }
}

fn blocks(ui: &mut Ui, g: &G) {
    let r = g.r;
    let tiny = r.h < 28;
    let (cw, ch) = if tiny { (4, 3) } else { ((r.w / 52).clamp(5, 10), 4 + g.q.min(2)) };
    let (n, w, x0) = columns(r, cw - 1, 1);
    let rows = (r.h / ch).max(1);
    for i in 0..n {
        let v = g.v.col(i, n);
        let lit = (v * rows as f32).round() as i32;
        let peak = if g.peaks { (g.v.peak((i as f32 + 0.5) / n as f32) * rows as f32).round() as i32 } else { -1 };
        for j in 0..rows {
            let c = if j < lit {
                g.ramp[((j as f32 / rows as f32 * 1.15 * 3.0) as usize).min(3)]
            } else if j == peak && peak > 0 {
                g.ramp[3]
            } else if tiny {
                continue;
            } else {
                // погасшие клетки табло чуть видны
                g.t.border.fade(0.28)
            };
            let b = R::new(x0 + i * (w + 1), r.bottom() - (j + 1) * ch + 1, w, ch - 1);
            if g.smooth && !tiny { ui.cv.rounded(b, 1, c) } else { ui.cv.fill(b, c) }
        }
    }
}

/// зеркальная волна: тело по громкости, края из клеток, по телу бежит рябь
fn wave(ui: &mut Ui, g: &G) {
    let r = g.r;
    let mid = r.y + r.h / 2;
    let n = r.w / g.q;
    let half = r.h as f32 / 2.0;
    if g.smooth {
        // тело волны — столбики в 2 px со сглаженным краем, след прошлого мига позади — той же формы
        let shape = |ago: usize, k: f32| {
            curve(r, |u| {
                let s = (u * 2.0 - 1.0).abs();
                let v = if ago == 0 { g.v.at(s * 0.9) * (1.0 + 0.16 * (u * 26.0 - g.v.t * 5.0).sin()) } else { g.v.past(s * 0.9, ago) };
                half - (v * (1.0 - s.powi(4) * 0.7) * half).clamp(1.0, half) * k
            })
        };
        for (ago, c, w) in [(9, g.ramp[0].fade(0.6), 1.2), (0, g.ramp[2], 1.6)] {
            let top = shape(ago, 1.0);
            let low: Vec<(f32, f32)> = top.iter().map(|p| (p.0, 2.0 * (r.y as f32 + half) - p.1)).collect();
            if ago == 0 {
                for p in &top {
                    let h = (r.y as f32 + half - p.1).round() as i32;
                    ui.cv.fill(R::new(p.0 as i32 - 1, mid - h, 2, 2 * h), g.ramp[1].fade(0.55));
                }
            }
            ui.cv.stroke(&top, w, c);
            ui.cv.stroke(&low, w, c);
        }
        return;
    }
    for i in 0..n {
        let u = i as f32 / n as f32;
        // басы — в середине, к краям выше частоты: фигура симметрична
        let s = (u * 2.0 - 1.0).abs();
        let v = g.v.at(s * 0.9);
        let ripple = 1.0 + 0.16 * (u * 26.0 - g.v.t * 5.0).sin();
        let edge = 1.0 - s.powi(4) * 0.7;
        let h = (v * ripple * edge * half).clamp(1.0, half);
        let old = (g.v.past(s * 0.9, 9) * edge * half).clamp(1.0, half);
        let rows = (h.max(old) / g.q as f32) as i32 + 1;
        for j in 0..rows {
            let y = j as f32 * g.q as f32;
            let c = if y < h {
                // к краю тела клетки редеют
                if y > h * 0.72 && !dots(1.0 - (y - h * 0.72) / (h * 0.4).max(1.0), i, j) {
                    continue;
                }
                tone(&g.ramp, y / half * 1.2, i, j, g.smooth)
            } else if dots(0.3, i, j) {
                // след прошлого мига
                g.ramp[0].fade(0.7)
            } else {
                continue;
            };
            let x = r.x + i * g.q;
            ui.cv.fill(R::new(x, mid - y as i32 - g.q, g.q, g.q), c);
            ui.cv.fill(R::new(x, mid + y as i32, g.q, g.q), c);
        }
    }
}

/// ломаная из клеток: столбик от прошлой высоты до этой, без разрывов
fn trace(ui: &mut Ui, g: &G, thick: i32, col: impl Fn(i32, i32) -> C, y_at: impl Fn(f32) -> f32) {
    let r = g.r;
    let n = r.w / g.q;
    let mut last: Option<i32> = None;
    for i in 0..n {
        let y = (y_at(i as f32 / (n - 1).max(1) as f32) / g.q as f32) as i32;
        let (a, b) = match last {
            Some(l) if l < y => (l + 1, y),
            Some(l) if l > y => (y, l - 1),
            _ => (y, y),
        };
        for j in a..=b {
            ui.cv.fill(R::new(r.x + i * g.q, r.y + j * g.q, g.q, g.q * thick), col(i, j));
        }
        last = Some(y);
    }
}

fn line(ui: &mut Ui, g: &G) {
    let r = g.r;
    let h = (r.h - g.q * 2) as f32;
    if g.smooth {
        if r.h >= 28 {
            for (ago, k) in [(18, 0.2), (12, 0.32), (6, 0.5)] {
                ui.cv.stroke(&curve(r, |u| 1.0 + h * (1.0 - g.v.past(u, ago))), 1.2, g.ramp[0].fade(k));
            }
        }
        let p = curve(r, |u| 1.0 + h * (1.0 - g.v.at(u)));
        ui.cv.area(&p, r.bottom() as f32, g.ramp[1].fade(0.5));
        return ui.cv.stroke(&p, if r.h < 28 { 1.4 } else { 2.0 }, g.ramp[2]);
    }
    if r.h >= 28 {
        // три следа позади — чем старше, тем тусклее
        for (ago, k) in [(18, 0.2), (12, 0.32), (6, 0.5)] {
            trace(ui, g, 1, |_, _| g.ramp[0].fade(k), |u| h * (1.0 - g.v.past(u, ago)));
        }
        // заливка под линией: к полу гуще
        for i in 0..r.w / g.q {
            let top = (h * (1.0 - g.v.at(i as f32 * g.q as f32 / r.w as f32)) / g.q as f32) as i32 + 2;
            for j in top..r.h / g.q {
                let k = (j - top) as f32 / (r.h / g.q) as f32;
                if dots(0.16 + k * 0.6, i, j) {
                    ui.cv.fill(R::new(r.x + i * g.q, r.y + j * g.q, g.q, g.q), g.ramp[0].fade(0.75));
                }
            }
        }
    }
    trace(ui, g, 2, |i, j| tone(&g.ramp, 1.05 - j as f32 * g.q as f32 / r.h as f32, i, j, g.smooth), |u| h * (1.0 - g.v.at(u)));
}

/// шарики: у каждой полосы — свой, подскакивает к пику, под ним — нить из точек
fn dotted(ui: &mut Ui, g: &G) {
    let r = g.r;
    let d = if r.h < 28 { 2 } else { (g.q * 2).max(3) };
    let (n, w, x0) = columns(r, d, d);
    for i in 0..n {
        let u = (i as f32 + 0.5) / n as f32;
        let v = g.v.col(i, n);
        let x = x0 + i * (w + d) + (w - d) / 2;
        let y = r.bottom() - d - (v * (r.h - d) as f32) as i32;
        for (k, py) in (y + d * 2..r.bottom()).step_by(d as usize * 2).enumerate() {
            ui.cv.dot_mark(R::new(x + d / 2 - d / 4, py, (d / 2).max(1), (d / 2).max(1)), g.ramp[0].fade((0.9 - k as f32 * 0.07).max(0.25)));
        }
        let c = tone(&g.ramp, v * 1.1, i, 0, true);
        ui.cv.dot_mark(R::new(x, y, d, d), c);
        if d >= 4 && !g.smooth {
            ui.cv.fill(R::new(x + 1, y - 1, d - 2, d + 2), c);
            ui.cv.fill(R::new(x - 1, y + 1, d + 2, d - 2), c);
            ui.cv.fill(R::new(x, y, d / 2, d / 2), g.ramp[3]);
        }
        if g.peaks {
            let p = r.bottom() - d - (g.v.peak(u).max(v) * (r.h - d) as f32) as i32;
            if p < y - d {
                ui.cv.dot_mark(R::new(x, p, d, g.q), g.ramp[3].fade(0.8));
            }
        }
    }
}

fn scope(ui: &mut Ui, g: &G) {
    let r = g.r;
    let mid = r.h as f32 / 2.0;
    let at = |u: f32| {
        let p = u * (WAVE - 1) as f32;
        let i = (p as usize).min(WAVE - 2);
        g.v.f.wave[i] + (g.v.f.wave[i + 1] - g.v.f.wave[i]) * (p - i as f32)
    };
    if g.smooth {
        let p = curve(r, |u| mid - at(u) * mid * 0.86);
        if r.h >= 28 {
            ui.cv.fill(R::new(r.x, r.y + r.h / 2, r.w, 1), g.t.border.fade(0.6));
            // свечение луча
            ui.cv.stroke(&p, 6.0, g.ramp[0].fade(0.35));
        }
        return ui.cv.stroke(&p, if r.h < 28 { 1.2 } else { 1.8 }, g.ramp[2]);
    }
    if r.h >= 28 {
        // сетка экрана прибора
        for x in (0..r.w).step_by(16) {
            for y in (0..r.h).step_by(4) {
                ui.cv.fill(R::new(r.x + x, r.y + y, 1, 1), g.t.border.fade(0.6));
            }
        }
        for x in (0..r.w).step_by(4) {
            ui.cv.fill(R::new(r.x + x, r.y + r.h / 2, 1, 1), g.t.border);
        }
        // свечение луча: та же линия крупнее и тусклее
        trace(ui, g, 5, |i, j| if dots(0.35, i, j) { g.ramp[0].fade(0.55) } else { C(0) }, |u| mid - at(u) * mid * 0.86 - 2.0 * g.q as f32);
    }
    trace(ui, g, if r.h < 28 { 1 } else { 2 }, |i, j| tone(&g.ramp, 0.4 + (j as f32 * g.q as f32 - mid).abs() / mid, i, j, g.smooth), |u| mid - at(u) * mid * 0.86);
}

/// гладкий шум: значения в узлах сетки, между ними — плавно
fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |dx: i32, dy: i32| hash(ix as i32 + dx, iy as i32 + dy);
    let (a, b) = (h(0, 0) + (h(1, 0) - h(0, 0)) * sx, h(0, 1) + (h(1, 1) - h(0, 1)) * sx);
    a + (b - a) * sy
}

/// пламя: языки поднимаются по громкости полос, шум ползёт вверх
fn flame(ui: &mut Ui, g: &G) {
    let r = g.r;
    let q = if r.h < 28 { 1 } else { g.q.max(2) };
    let (n, rows) = (r.w / q, r.h / q);
    let t = g.v.t * 5.0;
    let scale = if r.h < 28 { 0.4 } else { 0.17 };
    for i in 0..n {
        let u = (i as f32 + 0.5) / n as f32;
        let v = 0.12 + g.v.at(u) * 0.95;
        for j in 0..rows {
            let y = j as f32 / rows as f32;
            // выше самого громкого языка гореть нечему
            if y > v * 1.35 {
                break;
            }
            let sway = noise(i as f32 * scale, j as f32 * scale * 0.8 - t);
            let heat = (v - y) / v.max(0.05) + (sway - 0.5) * (0.5 + y * 1.4);
            if heat <= 0.0 || (!g.smooth && heat < 0.24 && !dots(heat / 0.24, i, j)) {
                continue;
            }
            // у корня светлее всего
            let c = tone(&g.ramp, heat * 1.05 - 0.12, i, j, g.smooth);
            // край языка: клетки редеют, в гладком виде — тают
            let c = if g.smooth && heat < 0.24 { c.fade(heat / 0.24) } else { c };
            ui.cv.fill(R::new(r.x + i * q, r.bottom() - (j + 1) * q, q, q), c);
        }
    }
}

/// водопад: спектр течёт сверху вниз, строка — кадр прошлого
fn fall(ui: &mut Ui, g: &G) {
    let r = g.r;
    let q = g.q.max(2);
    let (n, rows) = (r.w / q, r.h / q);
    for j in 0..rows {
        let ago = (j as usize * 2).min(HIST - 1);
        let age = 1.0 - j as f32 / rows as f32;
        for i in 0..n {
            let v = g.v.past((i as f32 + 0.5) / n as f32, ago);
            let k = v * 1.5 * (0.35 + age * 0.75);
            if v < 0.1 || (!g.smooth && !dots(k, i, j)) {
                continue;
            }
            ui.cv.fill(R::new(r.x + i * q, r.y + j * q, q, q), tone(&g.ramp, v * v * 1.15, i, j, g.smooth).fade((0.4 + age * 0.6) * if g.smooth { k.min(1.0) } else { 1.0 }));
        }
    }
}

/// кольцо: лучи вокруг обложки (или пустого круга), медленно поворачивается
fn ring(ui: &mut Ui, st: &State, g: &G) {
    let r = g.r;
    let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
    let top = r.w.min(r.h) as f32 / 2.0 - 2.0;
    let base = top * 0.52;
    let n = ((base * TAU / (g.q as f32 * 2.6)) as i32 / 2 * 2).max(16);
    for i in 0..n {
        let u = i as f32 / n as f32;
        // половины зеркальны: стыка верхов и низов частот не видно
        let v = g.v.at(1.0 - (u * 2.0 - 1.0).abs());
        let (s, c) = (u * TAU + g.v.t * 0.12 + TAU / 4.0).sin_cos();
        let len = 2.0 + v * (top - base);
        let steps = (len / g.q as f32) as i32 + 1;
        if g.smooth {
            // луч — сплошная сглаженная черта, к концу светлее
            let at = |d: f32| (cx as f32 + c * d, cy as f32 + s * d);
            let w = (g.q as f32).max(1.6);
            for (a, b, k) in [(0.0, 0.5, 0.35), (0.5, 1.0, 0.75)] {
                ui.cv.stroke(&[at(base + len * a), at(base + len * b)], w, tone(&g.ramp, len / (top - base) * k * 1.1, i, 0, true));
            }
        }
        for j in 0..if g.smooth { 0 } else { steps } {
            let d = base + j as f32 * g.q as f32;
            ui.cv.fill(R::new(cx + (c * d) as i32 - g.q / 2, cy + (s * d) as i32 - g.q / 2, g.q, g.q), tone(&g.ramp, (d - base) / (top - base) * 1.1, i, j, g.smooth));
        }
        if g.peaks {
            let d = base + g.v.peak(1.0 - (u * 2.0 - 1.0).abs()) * (top - base) + g.q as f32 * 2.0;
            ui.cv.fill(R::new(cx + (c * d) as i32 - g.q / 2, cy + (s * d) as i32 - g.q / 2, g.q, g.q), g.ramp[3].fade(0.75));
        }
    }
    let rad = (base - g.q as f32 * 2.0 + g.v.f.beat * 2.0) as i32;
    if rad >= 10 {
        crate::cover::draw(ui, st, R::new(cx - rad, cy - rad, rad * 2, rad * 2), "disc");
    }
}

/// полёт сквозь звёзды: чем громче, тем быстрее; на ударе — длинные хвосты
fn stars(ui: &mut Ui, g: &G) {
    let r = g.r;
    let (cx, cy) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
    let n = (r.w * r.h / 260).clamp(24, 260);
    let tail = 0.02 + g.v.f.level * 0.08 + g.v.f.beat * 0.12;
    for i in 0..n {
        let z = 1.0 - (hash(i, 3) + g.v.t * 0.16 * (0.6 + hash(i, 5))).fract();
        let (dx, dy) = ((hash(i, 1) - 0.5) * r.w as f32 * 0.9, (hash(i, 2) - 0.5) * r.h as f32 * 0.9);
        let v = g.v.at(hash(i, 4));
        let near = 1.0 - z;
        let steps = 1 + (near * tail * 60.0) as i32;
        for s in 0..steps {
            let z = z + s as f32 * tail / 8.0;
            let (x, y) = (cx + dx * 0.25 / z, cy + dy * 0.25 / z);
            if x < 0.0 || y < 0.0 || x >= r.w as f32 || y >= r.h as f32 {
                continue;
            }
            let d = if s == 0 && near > 0.72 { g.q + 1 } else { g.q };
            let c = tone(&g.ramp, near * 0.8 + v * 0.45, i, s, true);
            ui.cv.fill(R::new(r.x + x as i32 / g.q * g.q, r.y + y as i32 / g.q * g.q, d, d), c.fade((near + 0.2 + v * 0.3).min(1.0) / (1.0 + s as f32 * 0.6)));
        }
    }
}

/// ночной город: дома растут под музыку, окна зажигаются по полосам, дальний ряд — тёмный
fn city(ui: &mut Ui, g: &G) {
    let r = g.r;
    for i in 0..(r.w / 14).max(4) {
        let (x, y) = ((hash(i, 11) * r.w as f32) as i32, (hash(i, 12) * r.h as f32 * 0.55) as i32);
        let on = 0.35 + 0.5 * ((g.v.t * 1.4 + i as f32).sin() * 0.5 + 0.5);
        ui.cv.fill(R::new(r.x + x, r.y + y, g.q.min(2), g.q.min(2)), g.ramp[3].fade(on));
    }
    let unit = (r.h / 26).clamp(2, 5);
    for (layer, dark) in [(0, 0.8), (1, 0.62)] {
        let mut x = r.x - unit * layer;
        let mut i = 0;
        while x < r.right() {
            let w = unit * (5 + (hash(i, 20 + layer) * 5.0) as i32);
            let u = ((x - r.x) as f32 / r.w as f32).clamp(0.0, 1.0);
            let v = g.v.at(u);
            let tall = (0.2 + hash(i, 30 + layer) * 0.26 + if layer == 0 { 0.2 } else { 0.0 }) + v * (0.42 - layer as f32 * 0.06);
            let h = (tall.min(1.0) * r.h as f32) as i32 / unit * unit;
            let (top, wall) = (r.bottom() - h, g.ramp[0].lerp_rgb(g.t.bg.alpha(1.0), dark));
            ui.cv.fill(R::new(x, top, w - 1, h), wall);
            ui.cv.fill(R::new(x, top, w - 1, 1), g.ramp[1].fade(if layer == 0 { 0.4 } else { 0.9 }));
            if hash(i, 40 + layer) > 0.6 {
                // антенна с огоньком, вспыхивает на ударе
                ui.cv.fill(R::new(x + w / 2, top - unit * 2, 1, unit * 2), wall);
                ui.cv.fill(R::new(x + w / 2 - 1, top - unit * 2 - 1, 2, 2), g.ramp[2].fade(0.35 + g.v.f.beat * 0.65));
            }
            if layer == 1 {
                let floors = h / (unit * 2);
                for f in 0..floors {
                    for k in 0..(w - unit) / (unit * 2) {
                        let id = i * 64 + k;
                        // у каждого окна свой порог: громче — больше света
                        let lit = hash(id, f + 50) < 0.18 + g.v.at((u + f as f32 / floors.max(1) as f32 * 0.4).fract()) * 0.8;
                        let c = if lit { tone(&g.ramp, 0.45 + hash(id, f) * 0.55, k, f, true) } else { wall.lerp_rgb(g.ramp[1], 0.12) };
                        ui.cv.fill(R::new(x + unit + k * unit * 2, top + unit + f * unit * 2, unit, unit), c);
                    }
                }
            }
            x += w;
            i += 1;
        }
    }
}

/// дождь: в каждом столбце капля с хвостом, быстрее и ярче — где громче
fn rain(ui: &mut Ui, g: &G) {
    let r = g.r;
    let q = g.q.max(2);
    let (n, rows) = (r.w / (q * 2), r.h / q);
    for i in 0..n {
        let v = g.v.at((i as f32 + 0.5) / n as f32);
        for drop in 0..2 {
            let id = i * 2 + drop;
            let len = 5.0 + hash(id, 7) * rows as f32 * 0.45;
            let head = (hash(id, 6) + g.v.t * (0.3 + hash(id, 8) * 0.5)).fract() * (rows as f32 + len);
            for j in 0..len as i32 {
                let y = head as i32 - j;
                if y < 0 || y >= rows {
                    continue;
                }
                let k = (1.0 - j as f32 / len) * (0.3 + v * 0.9);
                if j > 0 && !g.smooth && !dots(k + 0.12, i, y) {
                    continue;
                }
                let c = if j == 0 { g.ramp[3].fade(0.45 + v * 0.55) } else { tone(&g.ramp, k, i, y, g.smooth).fade(0.35 + k * 0.65) };
                ui.cv.fill(R::new(r.x + i * q * 2, r.y + y * q, q, q), c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fill_the_width() {
        for w in [16, 100, 388, 1000] {
            for want in [2, 4, 9] {
                let (n, cw, x0) = columns(R::new(10, 0, w, 40), want, 1);
                assert!(n >= 1 && cw >= 1 && x0 >= 10 && x0 + n * (cw + 1) - 1 <= 10 + w, "{w} {want}");
            }
        }
    }

    #[test]
    fn ladder_goes_from_low_to_top() {
        let ramp = [C(0xff00_0001), C(0xff00_0002), C(0xff00_0003), C(0xff00_0004)];
        assert_eq!(tone(&ramp, -1.0, 0, 0, false), ramp[0]);
        assert_eq!(tone(&ramp, 2.0, 0, 0, false), ramp[3]);
        // между тонами в узоре есть оба
        let mid: std::collections::HashSet<u32> = (0..16).map(|i| tone(&ramp, 0.5, i % 4, i / 4, false).0).collect();
        assert_eq!(mid.len(), 2);
        assert!((0..500).all(|i| (0.0..=1.0).contains(&noise(i as f32 * 0.37 - 40.0, i as f32 * 0.21))));
    }
}
