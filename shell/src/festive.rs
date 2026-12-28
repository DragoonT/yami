// Праздник и живые обои (настройки → эффекты): гирлянда на баре, снежные шапки на доке и
// виджетах, снег, дождь, листья, сакура или светлячки поверх обоев, салют в полночь 1 января.
// Частицы рисуются прямо в буфер: стираются и отдаются композитору только их клетки, шаг — 50 мс
// и только когда композитор показал прошлый кадр (закрыто окнами — сам притормаживает).

use crate::app::{App, SKind, State};
use crate::font::{self, PX};
use crate::gfx::{Canvas, C, R};
use crate::settings::{opt_btn, title};
use crate::ui::{Act, Tone, Ui};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use std::time::Duration;
use wayland_client::protocol::wl_shm;
use yami_px::time::Tm;

const STEP: Duration = Duration::from_millis(50);
/// клетка частицы, px
const CELL: i32 = 2;
/// сугроб: ширина столбика (px) и предел высоты (клеток)
const DRIFT: i32 = 4;
const DRIFT_MAX: u8 = 9;

/// больше прямоугольников правки композитору за кадр не уходит
const DAMAGE_MAX: usize = 24;

pub const MODES: &[(&str, &str)] = &[("auto", "в праздники"), ("on", "всегда"), ("off", "нет")];
pub const FX: &[(&str, &str)] = &[("off", "нет"), ("season", "по сезону"), ("weather", "по погоде"), ("snow", "снег"), ("rain", "дождь"), ("leaves", "листья"), ("sakura", "сакура"), ("fireflies", "светлячки")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Snow,
    Rain,
    Leaves,
    Sakura,
    Fireflies,
}

/// праздничные украшения сейчас: «в праздники» — с 15 декабря по 14 января
pub fn on(st: &State) -> bool {
    match st.set.festive.as_str() {
        "on" => true,
        "off" => false,
        _ => season(&yami_px::time::local_now()),
    }
}

fn season(d: &Tm) -> bool {
    (d.mon == 12 && d.day >= 15) || (d.mon == 1 && d.day <= 14)
}

/// модуль бара «до нового года»: декабрь — сколько осталось, первая неделя января — сам год
pub fn countdown(d: &Tm) -> Option<String> {
    if d.mon == 1 && d.day <= 7 {
        return Some(format!("{}!", d.year));
    }
    if d.mon != 12 {
        return None;
    }
    let mins = (31 - d.day as i64) * 1440 + 1440 - d.hour as i64 * 60 - d.min as i64;
    let (days, h, m) = (mins / 1440, mins / 60 % 24, mins % 60);
    Some(if days > 0 { crate::tf!("{} д {} ч", "{}d {}h", "{}d {}h", days, h) } else { format!("{h}:{m:02}") })
}

/// что сыплется поверх обоев; None — ничего
pub fn kind(st: &State) -> Option<Kind> {
    Some(match st.set.wall_fx.as_str() {
        "snow" => Kind::Snow,
        "rain" => Kind::Rain,
        "leaves" => Kind::Leaves,
        "sakura" => Kind::Sakura,
        "fireflies" => Kind::Fireflies,
        "season" => match yami_px::time::local_now().mon {
            12 | 1 | 2 => Kind::Snow,
            3..=5 => Kind::Sakura,
            6..=8 => Kind::Fireflies,
            _ => Kind::Leaves,
        },
        "weather" => match crate::weather::ready(st)?.code {
            71..=77 | 85 | 86 => Kind::Snow,
            51..=67 | 80..=82 | 95..=99 => Kind::Rain,
            _ => return None,
        },
        _ => return None,
    })
}

/// снег светлый в любой теме
fn white(t: &crate::theme::Theme) -> C {
    if t.light { t.bg } else { t.text_hi }
}

fn hash(x: i32) -> u32 {
    let h = (x as u32).wrapping_mul(0x9e37_79b1);
    (h ^ (h >> 15)).wrapping_mul(0x85eb_ca77) >> 13
}

/// снежная шапка на верхнем крае плашки r: ровные бугры, местами свисает на клетку ниже.
/// `rad` — скругление плашки: снег лежит по нему, а не торчит из угла в воздух
pub fn cap(ui: &mut Ui, r: R, rad: i32) {
    let c = white(&ui.t);
    // насколько край плашки ниже её верха в столбце с серединой x
    let drop = |x: f32| {
        let d = rad as f32 - x.min(r.w as f32 - x);
        if d <= 0.0 { 0.0 } else { rad as f32 - ((rad * rad) as f32 - d * d).max(0.0).sqrt() }
    };
    if ui.cv.style.smooth {
        // гладкий вид: тот же сугроб плавной линией, край сглажен
        for x in 1..r.w - 1 {
            let f = x as f32 / (6 * CELL) as f32;
            let (a, b, k) = ((hash(f as i32) % 4) as f32, (hash(f as i32 + 1) % 4) as f32, f.fract());
            // к углу сугроб сходит на нет
            let edge = (x.min(r.w - 1 - x) as f32 / rad.max(4) as f32).min(1.0);
            let low = drop(x as f32 + 0.5);
            let h = low + (a + (b - a) * k * k * (3.0 - 2.0 * k)) * CELL as f32 * edge;
            let mut col = |y: i32, n: i32, c: C| {
                if low > 0.0 {
                    // в углу верх столбца — по самой дуге, со сглаживанием
                    ui.cv.push_clip(R::new(r.x + x, r.y + y, 1, n));
                    ui.cv.rounded(r, rad, c);
                    ui.cv.pop_clip();
                } else {
                    ui.cv.fill(R::new(r.x + x, r.y + y, 1, n), c);
                }
            };
            col(0, h as i32, c);
            col(h as i32, 1, c.fade(h.fract()));
        }
        return;
    }
    let n = r.w / CELL;
    for i in 1..n - 1 {
        // бугор — между соседними опорными точками через 6 клеток
        let (a, b, k) = ((hash(i / 6) % 4) as i32, (hash(i / 6 + 1) % 4) as i32, i % 6);
        let h = (a * (6 - k) + b * k) / 6;
        if h > 0 {
            let y = r.y + (drop((i * CELL + CELL / 2) as f32) / CELL as f32).round() as i32 * CELL;
            ui.cv.fill(R::new(r.x + i * CELL, y, CELL, h * CELL), if hash(i) % 5 == 0 { c.lerp(ui.t.border, 0.25) } else { c });
        }
    }
}

/// гирлянда вдоль линии бара: провод провисает между лампочками, лампочки мигают через одну
pub fn garland(ui: &mut Ui, r: R, vertical: bool, inward: i32, phase: usize) {
    let t = ui.t;
    let cols = [t.red, t.warn, t.ok, t.ember];
    let len = if vertical { r.h } else { r.w };
    let mut put = |along: i32, off: i32, s: i32, c: C| {
        // off — от линии внутрь бара
        let q = if inward > 0 { off } else { -off - s };
        ui.cv.dot_mark(if vertical { R::new(r.x + q, r.y + along, s, s) } else { R::new(r.x + along, r.y + q, s, s) }, c);
    };
    const GAP: i32 = 24;
    for i in 0..(len - 8) / GAP + 1 {
        let x = 4 + i * GAP;
        for k in 0..GAP / 2 {
            let d = (k - GAP / 4).abs();
            if x + k * 2 < len - 4 {
                put(x + k * 2, if d > 5 { 0 } else if d > 2 { 1 } else { 2 }, 1, t.border);
            }
        }
        let c = cols[i as usize % cols.len()];
        let lit = (i as usize + phase).is_multiple_of(2);
        put(x - 2, 1, 4, if lit { c } else { c.lerp(t.bg, 0.55) });
        if lit {
            put(x - 1, 3, 1, white(&t));
        }
    }
}

#[derive(Clone, Copy)]
struct P {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    ph: f32,
    size: u8,
}

/// рисунки 5×5 клеток, строки сверху вниз
const FLAKES: [[u8; 5]; 3] = [[0, 0, 0b00100, 0, 0], [0, 0b00100, 0b01110, 0b00100, 0], [0b10101, 0b01110, 0b11011, 0b01110, 0b10101]];
const LEAF: [[u8; 5]; 4] = [[0b00010, 0b01110, 0b11110, 0b01100, 0b10000], [0, 0b01110, 0b11111, 0b01110, 0], [0b01000, 0b01110, 0b01111, 0b00110, 0b00001], [0b00100, 0b01100, 0b01110, 0b00110, 0b00100]];
const PETAL: [[u8; 5]; 2] = [[0, 0b01010, 0b01110, 0b00100, 0], [0, 0b00100, 0b01110, 0b01100, 0]];

/// поле частиц одного монитора
pub struct Field {
    kind: Kind,
    w: i32,
    h: i32,
    ps: Vec<P>,
    rng: u32,
    drift: Vec<u8>,
}

impl Field {
    pub fn new(kind: Kind, w: i32, h: i32, density: i32) -> Field {
        let base = match kind {
            Kind::Snow => 170,
            Kind::Rain => 130,
            Kind::Leaves | Kind::Sakura => 50,
            Kind::Fireflies => 64,
        };
        // на 4K частиц больше, но не вчетверо: у прямоугольников есть цена
        let area = ((w as f32 * h as f32) / (1920.0 * 1080.0)).clamp(0.2, 2.0);
        let n = (base as f32 * area * density.clamp(1, 3) as f32 / 2.0).ceil() as usize;
        let mut f = Field { kind, w, h, ps: vec![], rng: 0x5eed_0001 ^ (w as u32) << 8 ^ h as u32, drift: vec![0; (w / DRIFT + 1) as usize] };
        for _ in 0..n {
            let mut p = f.spawn();
            p.y = f.rnd() * h as f32;
            f.ps.push(p);
        }
        f
    }

    fn rnd(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    fn spawn(&mut self) -> P {
        let (x, a, b, c) = (self.rnd() * self.w as f32, self.rnd(), self.rnd(), self.rnd());
        let size = if a < 0.45 { 0 } else if a < 0.88 { 1 } else { 2 };
        let ph = b * std::f32::consts::TAU;
        match self.kind {
            // крупные ближе: падают быстрее
            Kind::Snow => P { x, y: -10.0, vx: 0.2 + c * 0.3, vy: 1.0 + size as f32 * 0.7 + c * 0.5, ph, size },
            Kind::Rain => P { x, y: -16.0, vx: -1.0, vy: 17.0 + c * 8.0, ph, size },
            Kind::Leaves => P { x, y: -10.0, vx: 0.6 + c, vy: 1.4 + c * 0.9, ph, size },
            Kind::Sakura => P { x, y: -10.0, vx: 0.5 + c * 0.8, vy: 0.9 + c * 0.7, ph, size },
            Kind::Fireflies => P { x, y: self.h as f32 * (0.35 + 0.6 * a), vx: c - 0.5, vy: b - 0.5, ph, size },
        }
    }

    pub fn step(&mut self) {
        for i in 0..self.ps.len() {
            let mut p = self.ps[i];
            p.ph += if self.kind == Kind::Fireflies { 0.07 } else { 0.05 };
            let sway = match self.kind {
                Kind::Snow => 0.5,
                Kind::Leaves => 1.8,
                Kind::Sakura => 1.3,
                _ => 0.0,
            };
            p.x += p.vx + p.ph.sin() * sway;
            p.y += p.vy + if sway > 1.0 { p.ph.cos() * 0.5 } else { 0.0 };
            if self.kind == Kind::Fireflies {
                p.vx = (p.vx + (self.rnd() - 0.5) * 0.2).clamp(-0.9, 0.9);
                p.vy = (p.vy + (self.rnd() - 0.5) * 0.2).clamp(-0.6, 0.6);
                p.y = p.y.min(self.h as f32 - 12.0).max(self.h as f32 * 0.2);
            }
            if p.x < -12.0 {
                p.x = self.w as f32 + 8.0;
            } else if p.x > self.w as f32 + 12.0 {
                p.x = -8.0;
            }
            let col = (p.x.max(0.0) as i32 / DRIFT).clamp(0, self.drift.len() as i32 - 1) as usize;
            if self.kind == Kind::Snow && p.y as i32 >= self.h - self.drift[col] as i32 * CELL - 4 {
                self.settle(col);
                p = self.spawn();
            } else if p.y > self.h as f32 + 4.0 {
                p = self.spawn();
            }
            self.ps[i] = p;
        }
        // сугроб подтаивает тем быстрее, чем он выше: иначе за час лёг бы ровной полосой
        let c = (self.rnd() * self.drift.len() as f32) as usize;
        let melt = self.rnd() * DRIFT_MAX as f32 * 3.0;
        if let Some(d) = self.drift.get_mut(c).filter(|d| **d > 2 && **d as f32 > melt) {
            *d -= 1;
        }
    }

    /// снежинка легла: скатывается к соседу пониже, склоны выходят пологими
    fn settle(&mut self, mut c: usize) {
        for _ in 0..12 {
            let h = self.drift[c];
            let l = c.checked_sub(1).map(|i| self.drift[i]);
            let r = self.drift.get(c + 1).copied();
            c = match (l, r) {
                (Some(l), _) if l < h => c - 1,
                (_, Some(r)) if r < h => c + 1,
                _ => break,
            };
        }
        self.drift[c] = (self.drift[c] + 1).min(DRIFT_MAX);
    }

    /// клетка частицы: листья, лепестки и ближние снежинки крупнее
    fn cell(&self, p: &P) -> i32 {
        match self.kind {
            Kind::Snow if p.size < 2 => CELL,
            Kind::Rain => CELL,
            _ => CELL + 1,
        }
    }

    /// угол частицы и её клетка; в гладком виде частица не прыгает по клеткам
    fn at(&self, p: &P) -> (i32, i32, i32) {
        let k = self.cell(p);
        let q = if yami_px::style::current().smooth { 1 } else { k };
        (p.x as i32 / q * q, p.y as i32 / q * q, k)
    }

    /// прямоугольник частицы на экране
    fn rect(&self, p: &P) -> R {
        let (x, y, k) = self.at(p);
        match self.kind {
            Kind::Rain => R::new(x, y, CELL, 12 + p.size as i32 * 6),
            _ => R::new(x, y, 5 * k, 5 * k),
        }
        .inter(&R::new(0, 0, self.w, self.h))
    }

    fn draw(&self, cv: &mut Canvas, t: &crate::theme::Theme) -> Vec<R> {
        let mut out = Vec::with_capacity(self.ps.len());
        for p in &self.ps {
            let r = self.rect(p);
            if r.w <= 0 || r.h <= 0 {
                continue;
            }
            let (x, y, k) = self.at(p);
            let smooth = yami_px::style::current().smooth;
            let turn = (p.ph * 0.8) as usize;
            let (pat, col) = match self.kind {
                Kind::Rain => {
                    cv.fill(if smooth { R::new(r.x, r.y, 1, r.h) } else { r }, t.text.fade(0.4 + p.size as f32 * 0.15));
                    out.push(r);
                    continue;
                }
                Kind::Snow => (FLAKES[p.size as usize], white(t).fade(0.55 + p.size as f32 * 0.2)),
                Kind::Leaves => (LEAF[turn % 4], [t.red, t.warn, t.ember][p.size as usize].fade(0.9)),
                Kind::Sakura => (PETAL[turn % 2], t.red.lerp(white(t), 0.35 + p.size as f32 * 0.15).fade(0.9)),
                Kind::Fireflies => {
                    // разгорается и гаснет; ярче — с ореолом
                    let glow = p.ph.sin();
                    if glow <= 0.0 {
                        continue;
                    }
                    if glow > 0.5 {
                        cv.dot_mark(r, t.warn.fade(glow * 0.12));
                    }
                    (FLAKES[(glow > 0.5) as usize], t.warn.fade(0.3 + glow * 0.7))
                }
            };
            if smooth {
                cv.push_clip(R::new(0, 0, self.w, self.h));
                match self.kind {
                    Kind::Leaves => cv.icon("leaf", x + 1, y + 1, k - 1, col),
                    // лепесток поворачивается: лежит, стоит
                    Kind::Sakura if turn % 2 == 0 => cv.rounded(R::new(x + 1, y + k, 4 * k, 2 * k), k, col),
                    Kind::Sakura => cv.rounded(R::new(x + k, y + 1, 2 * k, 4 * k), k, col),
                    _ => {
                        let d = 3 + p.size as i32 * 2;
                        cv.rounded(R::new(x + (5 * k - d) / 2, y + (5 * k - d) / 2, d, d), d / 2, col);
                    }
                }
                cv.pop_clip();
                out.push(r);
                continue;
            }
            for (j, row) in pat.iter().enumerate() {
                for i in 0..5 {
                    if row >> (4 - i) & 1 == 1 {
                        cv.fill(R::new(x + i * k, y + j as i32 * k, k, k), col);
                    }
                }
            }
            out.push(r);
        }
        out
    }

    fn drift_col(&self, cv: &mut Canvas, t: &crate::theme::Theme, i: usize) -> R {
        let h = self.drift[i] as i32 * CELL;
        let r = R::new(i as i32 * DRIFT, self.h - h, DRIFT, h);
        cv.fill(r, white(t).fade(0.85));
        r
    }

    /// кадр целиком (картинка `shot`)
    pub fn paint(&self, cv: &mut Canvas, t: &crate::theme::Theme) {
        for i in 0..self.drift.len() {
            self.drift_col(cv, t, i);
        }
        self.draw(cv, t);
    }
}

/// салют: ракеты, искры и поздравление посреди экрана
pub struct Show {
    w: i32,
    h: i32,
    frame: i32,
    rockets: Vec<(P, f32)>,
    sparks: Vec<(P, i32)>,
    rng: u32,
}

impl Show {
    const LAUNCH: i32 = 190;
    const END: i32 = 250;

    pub fn new(w: i32, h: i32) -> Show {
        Show { w, h, frame: 0, rockets: vec![], sparks: vec![], rng: 0x2027_0101 }
    }

    fn rnd(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn step(&mut self) {
        self.frame += 1;
        if self.frame < Self::LAUNCH && self.frame % 7 == 1 {
            let (x, top, c) = (self.rnd(), self.rnd(), self.rnd());
            let p = P { x: self.w as f32 * (0.1 + 0.8 * x), y: self.h as f32, vx: (c - 0.5) * 3.0, vy: -(self.h as f32) / 26.0, ph: 0.0, size: (c * 4.99) as u8 };
            self.rockets.push((p, self.h as f32 * (0.12 + 0.4 * top)));
        }
        let mut boom = vec![];
        self.rockets.retain_mut(|(p, top)| {
            p.x += p.vx;
            p.y += p.vy;
            let up = p.y > *top;
            if !up {
                boom.push(*p);
            }
            up
        });
        for b in boom {
            let n = 40;
            for i in 0..n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                let v = 3.0 + self.rnd() * 7.0;
                let life = 18 + (self.rnd() * 16.0) as i32;
                self.sparks.push((P { x: b.x, y: b.y, vx: a.cos() * v, vy: a.sin() * v, ph: 0.0, size: b.size }, life));
            }
        }
        self.sparks.retain_mut(|(p, life)| {
            p.x += p.vx;
            p.y += p.vy;
            p.vx *= 0.93;
            p.vy = p.vy * 0.93 + 0.22;
            *life -= 1;
            *life > 0
        });
    }

    pub fn done(&self) -> bool {
        self.frame >= Self::END
    }

    pub fn paint(&self, ui: &mut Ui) {
        let t = ui.t;
        let cols = [t.red, t.ember, t.warn, t.ok, white(&t)];
        for (p, _) in &self.rockets {
            ui.cv.fill(R::new(p.x as i32, p.y as i32, 3, 10), white(&t).fade(0.9));
        }
        for (p, life) in &self.sparks {
            let s = if *life > 12 { 5 } else { 3 };
            ui.cv.dot_mark(R::new(p.x as i32 / 3 * 3, p.y as i32 / 3 * 3, s, s), cols[p.size as usize % cols.len()].fade((*life as f32 / 14.0).min(1.0)));
        }
        let Some((big, small)) = greeting(&yami_px::time::local_now()) else { return };
        let k = (self.frame.min(Self::END - self.frame) as f32 / 14.0).clamp(0.0, 1.0);
        let (f1, f2) = (font::px(96), font::px(32));
        let y = self.h / 2 - 90;
        for (d, c) in [(4, t.shade), (0, white(&t))] {
            ui.text_center(f1, R::new(d, y + d, self.w, 110), &big, c.fade(k));
            ui.text_center(f2, R::new(d, y + 116 + d, self.w, 40), small, c.fade(k));
        }
    }
}

/// вне праздников салют без слов
fn greeting(d: &Tm) -> Option<(String, &'static str)> {
    if !season(d) {
        return None;
    }
    Some(if d.mon == 12 { ((d.year + 1).to_string(), "с наступающим!") } else { (d.year.to_string(), "с новым годом!") })
}

/// живая поверхность: буферы, у каждого — что на нём нарисовано. Одного хватает, если композитор
/// возвращает буфер сразу, как забрал кадр в текстуру (App::fx_gives); niri держит его до следующего
/// кадра — там заводится второй
pub struct Live {
    field: Option<Field>,
    show: Option<Show>,
    bufs: Vec<Frame>,
    /// частицы на экране сейчас: их место композитор пересоберёт
    last: Vec<R>,
    /// буфер, отданный последним, и сколько раз подряд свободного не нашлось
    sent: usize,
    busy: u8,
    /// размер буфера в физических пикселях
    phys: (i32, i32),
    /// шагов накопилось с прошлого кадра
    tick: u8,
}

struct Frame {
    buf: Buffer,
    rects: Vec<R>,
    drift: Vec<u8>,
}

/// Правки кадра крупными кусками. Каждый прямоугольник композитор отдельно заливает в текстуру и отдельно
/// вычитает из перекрытого, и три сотни крошечных на кадр — это половина ядра на слабых драйверах (#90).
/// Экран делится на клетки, клетка отдаёт охват всего, что в ней сменилось; не влезли в `max` — клетка крупнее.
fn coalesce(rects: &[R], w: i32, h: i32, max: usize) -> Vec<R> {
    let mut cell = 64;
    loop {
        let (cols, rows) = (w / cell + 1, h / cell + 1);
        let mut grid: Vec<Option<R>> = vec![None; (cols * rows) as usize];
        for r in rects {
            let (x0, y0, x1, y1) = (r.x.max(0), r.y.max(0), (r.x + r.w).min(w), (r.y + r.h).min(h));
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let i = ((y0 + y1) / 2 / cell * cols + (x0 + x1) / 2 / cell) as usize;
            grid[i] = Some(match grid[i] {
                Some(o) => {
                    let (x0, y0) = (x0.min(o.x), y0.min(o.y));
                    R::new(x0, y0, x1.max(o.x + o.w) - x0, y1.max(o.y + o.h) - y0)
                }
                None => R::new(x0, y0, x1 - x0, y1 - y0),
            });
        }
        let out: Vec<R> = grid.into_iter().flatten().collect();
        if out.len() <= max || cell > w.max(h) {
            return out;
        }
        cell *= 2;
    }
}

impl State {
    /// какие лампочки горят: через одну, местами раз в две секунды; без анимаций — не мигают
    pub fn garland(&self) -> usize {
        if self.set.anim() { yami_px::time::local_now().sec as usize / 2 % 2 } else { 0 }
    }
}

impl App {
    /// можно ли сейчас тратить кадры: не под игрой и замком, не в лёгком режиме, не на севшей батарее
    fn fx_ok(&self) -> bool {
        let low = self.st.sys.bat.is_some_and(|b| !b.charging && !b.plugged && b.pct < 30);
        self.st.set.anim() && !self.st.locked && !self.st.game.fullscreen && !self.st.game.game && !low
    }

    /// поверхности эффектов — по настройкам и обстоятельствам; раз в секунду и после настроек
    pub fn fx_sync(&mut self) {
        let d = yami_px::time::local_now();
        // полночь 1 января: салют один раз, и только если шелл её застал
        if (d.mon, d.day, d.hour, d.min) == (1, 1, 0, 0) && self.fx_year != d.year {
            self.fx_year = d.year;
            if self.st.set.festive != "off" && !self.quiet() {
                self.fireworks();
            }
        }
        self.fx.retain(|id, _| self.surfs.contains_key(id));
        let want = kind(&self.st).filter(|_| self.fx_ok());
        let key = (want, self.st.set.wall_fx_density);
        let outs = if want.is_some() { self.output_names() } else { vec![] };
        for id in self.find(&SKind::WallFx) {
            let keep = key == self.fx_key && self.surfs.get(&id).is_some_and(|s| outs.contains(&s.output));
            if !keep {
                self.fx.remove(&id);
                self.destroy(id);
                yami_px::trim_heap();
            }
        }
        self.fx_key = key;
        for o in outs {
            if self.find_on(&SKind::WallFx, &o).is_none() {
                self.fx_mount(SKind::WallFx, &o, Layer::Background, "yami-wall-fx");
            }
        }
    }

    fn fx_mount(&mut self, kind: SKind, out: &str, layer: Layer, ns: &str) {
        let id = self.mk(kind, out, layer, ns, Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
        if let Some(s) = self.surfs.get_mut(&id) {
            s.input = Some(vec![]);
        }
        self.fx.insert(id, Live { field: None, show: None, bufs: vec![], last: vec![], sent: 0, busy: 0, phys: (0, 0), tick: 0 });
        if self.fx_timer {
            return;
        }
        use calloop::timer::{TimeoutAction, Timer};
        self.fx_timer = self
            .handle
            .insert_source(Timer::from_duration(STEP), |_, _, app: &mut App| {
                let ids: Vec<u32> = app.fx.keys().copied().collect();
                for id in ids {
                    app.fx_draw(id);
                }
                app.fx_timer = !app.fx.is_empty();
                if app.fx_timer { TimeoutAction::ToDuration(STEP) } else { TimeoutAction::Drop }
            })
            .is_ok();
    }

    /// салют на мониторе с фокусом: полночь, `yami msg fireworks`, щелчок по модулю «до нового года»
    pub fn fireworks(&mut self) {
        if !self.fx_ok() || !self.find(&SKind::Fireworks).is_empty() {
            return;
        }
        let out = self.focus_out();
        self.fx_mount(SKind::Fireworks, &out, Layer::Overlay, "yami-fireworks");
    }

    fn fx_draw(&mut self, id: u32) {
        let Some(mut live) = self.fx.remove(&id) else { return };
        if self.surfs.get(&id).is_none_or(|s| s.closing) {
            return;
        }
        if live.show.as_ref().is_some_and(Show::done) || (live.show.is_some() && !self.fx_ok()) {
            self.destroy(id);
            yami_px::trim_heap();
            return;
        }
        // реже кадры — меньше работы композитору, а падает всё с той же скоростью; на батарее не чаще 10
        let bat = self.st.sys.bat.is_some_and(|b| !b.charging && !b.plugged);
        let fps = if live.show.is_some() { 20 } else { self.st.set.wall_fx_fps.clamp(5, if bat { 10 } else { 20 }) };
        live.tick = live.tick.saturating_add(1);
        if live.tick as i32 * fps >= 20 {
            self.fx_frame(id, &mut live);
        }
        self.fx.insert(id, live);
    }

    fn fx_frame(&mut self, id: u32, live: &mut Live) {
        let Some(s) = self.surfs.get_mut(&id) else { return };
        let (w, h) = (s.w, s.h);
        if !s.configured || s.frame_pending || w < 64 || h < 64 {
            return;
        }
        // буфер — в физических пикселях: растянутые композитором хлопья выходили мыльными
        let (pw, ph) = if s.viewport.is_none() || s.scale == 1.0 { (w, h) } else { crate::gfx::phys(w, h, s.scale) };
        let Some(need) = (pw as usize).checked_mul(ph as usize).and_then(|n| n.checked_mul(4)).map(|n| n.next_multiple_of(64)) else { return };
        let same = live.phys == (pw, ph) && match (&live.field, &live.show) {
            (Some(f), _) => (f.w, f.h) == (w, h),
            (_, Some(f)) => (f.w, f.h) == (w, h),
            _ => false,
        };
        if let Some(pool) = s.pool.as_mut().filter(|_| same) {
            // отданный буфер вернулся раньше следующего кадра — второй лишний, его память обратно
            self.fx_gives |= live.bufs.get(live.sent).is_some_and(|b| pool.canvas(&b.buf).is_some());
            if self.fx_gives && live.bufs.len() > 1 && live.bufs.iter().all(|b| pool.canvas(&b.buf).is_some()) {
                live.bufs.clear();
                s.pool = None;
            }
        }
        if !same {
            live.phys = (pw, ph);
            live.bufs.clear();
            live.last.clear();
            s.pool = None;
            if s.kind == SKind::Fireworks {
                live.show = Some(Show::new(w, h));
            } else if let Some(k) = self.fx_key.0 {
                live.field = Some(Field::new(k, w, h, self.st.set.wall_fx_density));
            }
        }
        if s.pool.is_none() {
            let Ok(pool) = SlotPool::new(need, &self.shm) else { return };
            live.bufs.clear();
            s.pool = Some(pool);
        }
        let Some(pool) = s.pool.as_mut() else { return };
        let i = match live.bufs.iter().position(|b| pool.canvas(&b.buf).is_some()) {
            Some(i) => i,
            // не вернул — обычно снег закрыт окнами: кадр никто не забирал, и рисовать следующий незачем.
            // Второй буфер — когда не отдают полсекунды и ещё ни разу не отдавали сами
            None if !live.bufs.is_empty() && (self.fx_gives || live.busy < 10) => {
                live.busy = live.busy.saturating_add(1);
                return;
            }
            None if live.bufs.len() < 2 => {
                let Ok((buf, px)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
                px.fill(0);
                live.bufs.push(Frame { buf, rects: vec![], drift: vec![0; (w / DRIFT + 1) as usize] });
                live.bufs.len() - 1
            }
            None => return,
        };
        live.busy = 0;
        live.sent = i;
        let fr = &mut live.bufs[i];
        let Some(bytes) = pool.canvas(&fr.buf) else { return };
        // SAFETY: слот выровнен SlotPool до 64 байт; align_to сам отдаёт только выровненную середину
        let (pre, px, _) = unsafe { bytes.align_to_mut::<u32>() };
        if !pre.is_empty() || px.len() < (pw as usize) * (ph as usize) {
            return;
        }
        let mut damage = vec![];
        if let Some(show) = &mut live.show {
            show.step();
            live.tick = 0;
            px.fill(0);
            let mut ui = Ui { cv: Canvas::scaled(px, (w, h), (pw, ph)), f: &mut self.res.fonts, ic: &mut self.res.icons, t: self.st.t, zones: vec![], ptr: None, down: false, anim: false, blink: false, tr: crate::i18n::tr };
            show.paint(&mut ui);
            damage.push(R::new(0, 0, pw, ph));
        } else if let Some(f) = &mut live.field {
            // пока эффект был закрыт окнами, время для него стояло: больше кадра разом не догоняем
            (0..live.tick.min(4)).for_each(|_| f.step());
            live.tick = 0;
            let mut cv = Canvas::scaled(px, (w, h), (pw, ph));
            // стереть прошлое этого буфера; задетые столбики сугроба нарисуются заново
            let band = R::new(0, h - DRIFT_MAX as i32 * CELL, w, DRIFT_MAX as i32 * CELL);
            for r in fr.rects.drain(..) {
                cv.erase(r);
                if r.y + r.h > band.y {
                    for c in r.x / DRIFT..=(r.x + r.w - 1) / DRIFT {
                        if let Some(v) = fr.drift.get_mut(c as usize) {
                            *v = u8::MAX;
                        }
                    }
                }
            }
            for c in 0..f.drift.len() {
                if fr.drift[c] != f.drift[c] {
                    // старое под полупрозрачным новым стереть
                    let col = R::new(c as i32 * DRIFT, band.y, DRIFT, band.h);
                    cv.erase(col);
                    f.drift_col(&mut cv, &self.st.t, c);
                    fr.drift[c] = f.drift[c];
                    damage.push(col);
                }
            }
            let now = f.draw(&mut cv, &self.st.t);
            damage.extend(live.last.iter().chain(&now).copied());
            damage = coalesce(&damage, w, h, DAMAGE_MAX).into_iter().map(|r| cv.mr(r)).collect();
            live.last.clone_from(&now);
            fr.rects = now;
        } else {
            return;
        }
        let surf = s.layer.wl_surface().clone();
        if let Some(vp) = &s.viewport {
            vp.set_destination(w, h);
        }
        if s.input_set.is_none() {
            if let Ok(r) = smithay_client_toolkit::compositor::Region::new(&self.compositor) {
                surf.set_input_region(Some(r.wl_region()));
                s.input_set = Some(vec![]);
            }
        }
        for r in &damage {
            surf.damage_buffer(r.x, r.y, r.w, r.h);
        }
        surf.frame(&self.qh, surf.clone());
        s.frame_pending = true;
        let _ = fr.buf.attach_to(&surf);
        s.layer.commit();
    }
}

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let (s, t) = (&st.set, ui.t);
    let half = (b.w - 20) / 2;
    let x2 = b.x + half + 20;
    let name = |l: &[(&str, &'static str)], id: &str| l.iter().find(|x| x.0 == id).map_or(l[0].1, |x| x.1);
    let mut y = title(ui, b.x, b.y, b.w, "праздник");
    opt_btn(ui, R::new(b.x, y, half, 26), "украшения", name(MODES, &s.festive), Act::SCycle("festive"));
    ui.button(R::new(x2, y, half, 26), "салют", "spark", Tone::Plain, false, s.anim() && !st.locked, Act::Fireworks);
    y += 34;
    ui.text_in(PX, R::new(b.x, y, b.w, 20), "гирлянда на баре, снег на доке и виджетах, салют в полночь", t.text_faint);
    y += 20;
    ui.text_in(PX, R::new(b.x, y, b.w, 20), "«в праздники» — с 15 декабря по 14 января", t.text_faint);
    y += 34;
    y = title(ui, b.x, y, b.w, "поверх обоев");
    if !s.anim() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "нужны анимации: сейчас они выключены или включён лёгкий режим", t.warn);
        return;
    }
    let cw = (b.w - 3 * 8) / 4;
    for (i, (id, n)) in FX.iter().enumerate() {
        let (cx, cy) = (b.x + (i as i32 % 4) * (cw + 8), y + (i as i32 / 4) * 32);
        ui.button(R::new(cx, cy, cw, 26), n, "", Tone::Plain, s.wall_fx == *id, true, Act::WallFx(i));
    }
    y += FX.len().div_ceil(4) as i32 * 32 + 8;
    if s.wall_fx != "off" {
        crate::settings::num_btn(ui, R::new(b.x, y, half, 26), "густота", s.num("wall_fx_density"), "wall_fx_density");
        crate::settings::num_btn(ui, R::new(x2, y, half, 26), "кадров в секунду", s.num("wall_fx_fps"), "wall_fx_fps");
        y += 34;
        if s.wall_fx == "weather" && crate::weather::ready(st).is_none() {
            ui.text_in(PX, R::new(b.x, y, b.w, 20), "погоды ещё нет: включи её модулем бара или виджетом", t.warn);
            y += 20;
        }
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "само останавливается в игре, под замком и на батарее ниже 30%", t.text_faint);
        y += 20;
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "меньше кадров — меньше нагрузка; без розетки не больше 10", t.text_faint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(mon: i32, day: i32, hour: i32, min: i32) -> Tm {
        let mut d = yami_px::time::local_tm(0);
        d.year = 2026;
        (d.mon, d.day, d.hour, d.min) = (mon as _, day as _, hour as _, min as _);
        d
    }

    #[test]
    fn holidays_and_countdown() {
        assert!(season(&at(12, 15, 0, 0)) && season(&at(1, 14, 23, 59)));
        assert!(!season(&at(12, 14, 23, 59)) && !season(&at(1, 15, 0, 0)));
        assert_eq!(countdown(&at(12, 31, 23, 59)).as_deref(), Some("0:01"));
        assert_eq!(countdown(&at(1, 1, 0, 0)).as_deref(), Some("2026!"));
        assert!(countdown(&at(12, 1, 0, 0)).is_some_and(|s| s.starts_with("31")));
        assert!(countdown(&at(11, 30, 0, 0)).is_none());
        assert_eq!(greeting(&at(12, 31, 0, 0)).unwrap().0, "2027");
    }

    #[test]
    fn particles_stay_in_bounds_and_snow_piles_up() {
        for k in [Kind::Snow, Kind::Rain, Kind::Leaves, Kind::Sakura, Kind::Fireflies] {
            for (w, h) in [(640, 360), (1, 1), (3, 700)] {
                let mut f = Field::new(k, w, h, 3);
                for _ in 0..400 {
                    f.step();
                }
                for p in &f.ps {
                    let r = f.rect(p);
                    assert!(r.w <= 0 || r.h <= 0 || (r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h), "{k:?} {r:?}");
                }
                assert!(f.drift.iter().all(|d| *d <= DRIFT_MAX));
                assert_eq!(k == Kind::Snow, f.drift.iter().any(|d| *d > 0), "{k:?} {w}x{h}");
            }
        }
    }

    #[test]
    fn damage_is_merged_but_never_lost() {
        let (w, h) = (1920, 1080);
        let mut f = Field::new(Kind::Snow, w, h, 3);
        for _ in 0..50 {
            f.step();
            let all: Vec<R> = f.ps.iter().map(|p| f.rect(p)).filter(|r| r.w > 0 && r.h > 0).collect();
            let few = coalesce(&all, w, h, DAMAGE_MAX);
            assert!(few.len() <= DAMAGE_MAX && few.iter().all(|r| r.x >= 0 && r.y >= 0 && r.right() <= w && r.bottom() <= h));
            assert!(all.iter().all(|r| few.iter().any(|q| r.inter(q) == *r)));
        }
        assert!(coalesce(&[], w, h, DAMAGE_MAX).is_empty());
    }

    #[test]
    fn show_ends() {
        let mut s = Show::new(1280, 720);
        let mut n = 0;
        while !s.done() {
            s.step();
            n += 1;
        }
        assert!(n < 400 && s.rockets.is_empty() && s.sparks.is_empty());
    }
}
