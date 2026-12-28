// Жидкость бара: край бара стекает плашкой, от неё отрываются капли. Форма — поле расстояний на сетке в 4 px
// (край, плашка и капли слиты гладким минимумом: отсюда склоны и шейки), движение — пружины с мелким
// постоянным шагом. Пиксельный стиль рисует клетки поля, гладкий — ту же форму со сглаженным краем.
// Что налито и что написано на каплях, решает shelf.rs. Улёгшаяся жидкость не просит ни одного кадра.

use crate::gfx::{BAYER, R};
use yami_px::Dist;
use crate::ui::{Act, Ui};
use std::cell::RefCell;
use std::time::Instant;

pub const CELL: i32 = 4;
/// высота капли, щели между каплями и плашкой
pub const BEAD: i32 = 28;
const GAP: f32 = 10.0;
/// отступ плашки, которой не к чему прилипнуть
const OFF: f32 = 6.0;
/// длина склона от бара к плашке; шейка капли
const SLOPE: f32 = 56.0;
const NECK: f32 = 22.0;
const STEP: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    pub fn vert(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    v: f32,
    pub to: f32,
    /// жёсткость и трение
    k: f32,
    c: f32,
}

impl Spring {
    /// hz — сколько раз в секунду качалась бы без трения, damp — доля трения, при которой уже не качается
    fn new(x: f32, hz: f32, damp: f32) -> Spring {
        let w = std::f32::consts::TAU * hz;
        Spring { x, v: 0.0, to: x, k: w * w, c: 2.0 * damp * w }
    }

    fn step(&mut self, dt: f32) {
        self.v += (self.k * (self.to - self.x) - self.c * self.v) * dt;
        self.x += self.v * dt;
    }

    /// true — ещё движется; почти пришедшая встаёт на место
    fn settle(&mut self) -> bool {
        if (self.to - self.x).abs() > 0.4 || self.v.abs() > 6.0 {
            return true;
        }
        self.snap();
        false
    }

    fn snap(&mut self) {
        (self.x, self.v) = (self.to, 0.0);
    }
}

/// капля с надписью: лежит в плашке, пока не позвали, и возвращается в неё
pub struct Bead {
    pub act: Act,
    pub text: String,
    pub icon: &'static str,
    /// выбранная: ей отвечает Enter
    pub hot: bool,
    /// середина и половина ширины, в координатах поверхности
    pub x: Spring,
    pub y: Spring,
    pub w: Spring,
    gone: bool,
    /// позже соседей на столько секунд
    wait: f32,
}

impl Bead {
    pub fn rect(&self) -> R {
        let w = (self.w.x * 2.0).round() as i32;
        R::new((self.x.x - self.w.x).round() as i32, self.y.x.round() as i32 - BEAD / 2, w, BEAD)
    }

    /// надпись видна, когда капля отошла от плашки
    pub fn ripe(&self) -> bool {
        !self.gone && self.wait <= 0.0 && (self.y.to - self.y.x).abs() < BEAD as f32 * 0.6
    }
}

/// какой должна быть капля: что делает, надпись, значок, выбрана ли, ширина
pub struct Want {
    pub act: Act,
    pub text: String,
    pub icon: &'static str,
    pub hot: bool,
    pub w: i32,
    /// набухла под курсором: на раскладку по рядам не влияет
    pub fat: i32,
}

pub struct Liquid {
    pub out: String,
    pub edge: Edge,
    /// стекает с бара; иначе своя плашка рядом (островки, короткий бар)
    pub joined: bool,
    /// размер поверхности и её угол на мониторе
    pub size: (i32, i32),
    pub at: (i32, i32),
    /// бар вдоль края: откуда и докуда жидкости можно, в координатах монитора
    range: (f32, f32),
    /// плашка: середина вдоль края (на мониторе), половина длины, глубина
    c: Spring,
    a: Spring,
    d: Spring,
    pub beads: Vec<Bead>,
    /// груз сейчас над баром или жидкостью
    pub over: bool,
    pub closing: bool,
    /// позвали без файлов: ждёт их сама, а не под грузом
    pub empty: bool,
    /// втянется вместе с файлами
    pub wipe: bool,
    /// ещё ни разу не текла
    pub fresh: bool,
    pub id: u64,
    /// сколько секунд рядом нет мыши
    pub quiet: u32,
    /// размер плашки по содержимому
    pub now: (i32, i32),
    /// точка вдоль края, к которой просили течь
    pub want: f32,
    /// начало бара вдоль края
    pub bar: i32,
    /// разрыв в кайме бара: откуда и докуда, на мониторе
    pub gap: (i32, i32),
    last: Instant,
    pub moving: bool,
    grid: RefCell<Vec<f32>>,
}

/// гладкий минимум: ближе k две фигуры начинают сливаться
fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

/// расстояние до прямоугольника с половинами (w, h) и углами r вокруг нуля
fn boxed(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (qx, qy) = (x.abs() - w + r, y.abs() - h + r);
    qx.max(qy).min(0.0) + qx.max(0.0).dist(qy.max(0.0)) - r
}

impl Liquid {
    /// len — откуда и докуда бар идёт вдоль края, aim — точка, к которой течь
    pub fn new(out: &str, edge: Edge, joined: bool, size: (i32, i32), at: (i32, i32), len: (i32, i32), aim: i32) -> Liquid {
        let aim = aim as f32;
        Liquid {
            out: out.into(),
            edge,
            joined,
            size,
            at,
            range: (len.0 as f32, len.1 as f32),
            c: Spring::new(aim, 3.2, 0.8),
            a: Spring::new(30.0, 3.0, 0.72),
            d: Spring::new(0.0, 2.8, 0.62),
            beads: vec![],
            over: false,
            closing: false,
            empty: false,
            wipe: false,
            fresh: true,
            id: 0,
            quiet: 0,
            now: (0, 0),
            want: aim,
            bar: 0,
            gap: (0, 0),
            last: Instant::now(),
            moving: true,
            grid: RefCell::default(),
        }
    }

    fn along(&self) -> i32 {
        if self.edge.vert() { self.size.1 } else { self.size.0 }
    }

    fn origin(&self) -> i32 {
        if self.edge.vert() { self.at.1 } else { self.at.0 }
    }

    /// цель: плашка w×h у точки want; below — сколько места оставить каплям сбоку
    pub fn aim(&mut self, w: i32, h: i32, below: i32) {
        let (a, d) = if self.edge.vert() { (h as f32 / 2.0, w as f32) } else { (w as f32 / 2.0, h as f32) };
        self.a.to = a;
        self.d.to = if self.closing { 0.0 } else { d + if self.joined { 0.0 } else { OFF } };
        let side = a + if self.joined { SLOPE.min(d) } else { 8.0 };
        let (lo, hi) = (self.range.0 + side, self.range.1 - side - below as f32);
        self.c.to = if lo < hi { self.want.clamp(lo, hi) } else { (self.range.0 + self.range.1 - below as f32) / 2.0 };
    }

    /// первый кадр течёт уже оттуда, где груз, а не едет вбок
    pub fn start_here(&mut self) {
        self.c.snap();
        self.a.x = (self.a.to * 0.55).max(24.0);
        self.last = Instant::now();
    }

    /// сразу на место: снимки и выключенные анимации
    pub fn rest(&mut self) {
        [&mut self.c, &mut self.a, &mut self.d].into_iter().for_each(Spring::snap);
        self.beads.retain(|b| !b.gone);
        for b in &mut self.beads {
            b.wait = 0.0;
            [&mut b.x, &mut b.y, &mut b.w].into_iter().for_each(Spring::snap);
        }
        self.follow();
    }

    /// поверхность идёт за плашкой вдоль края; шаг кратен клетке, иначе сетка дрожала бы
    fn follow(&mut self) {
        let (len, o) = (self.along(), self.origin());
        let side = self.a.x.max(self.a.to) + SLOPE;
        let (lo, hi) = (self.c.x.min(self.c.to) - side, self.c.x.max(self.c.to) + side);
        if lo >= o as f32 && hi <= (o + len) as f32 {
            return;
        }
        let span = (self.range.1.max(self.range.0 + len as f32)) as i32 - len;
        let want = (self.c.to as i32 - len / 2).clamp(self.range.0 as i32, span.max(self.range.0 as i32));
        let want = o + (want - o).div_euclid(CELL) * CELL;
        let by = (want - o) as f32;
        if self.edge.vert() {
            self.at.1 = want;
            self.beads.iter_mut().for_each(|b| (b.y.x, b.y.to) = (b.y.x - by, b.y.to - by));
        } else {
            self.at.0 = want;
            self.beads.iter_mut().for_each(|b| (b.x.x, b.x.to) = (b.x.x - by, b.x.to - by));
        }
    }

    /// шаг движения; true — нужен ещё кадр
    pub fn step(&mut self, anim: bool) -> bool {
        // долгая остановка (шелл занят, крышка закрыта) не разгоняет пружины
        let dt = self.last.elapsed().as_secs_f32().min(if self.moving { 0.1 } else { 1.0 / 60.0 });
        self.last = Instant::now();
        let was = self.gap;
        if anim {
            self.advance(dt);
            let mut m = [&mut self.c, &mut self.a, &mut self.d].into_iter().fold(false, |m, s| s.settle() | m);
            for b in &mut self.beads {
                let far = [&mut b.x, &mut b.y, &mut b.w].into_iter().fold(false, |m, s| s.settle() | m);
                m |= far || b.wait > 0.0;
            }
            self.beads.retain(|b| !b.gone || (b.y.x - b.y.to).abs() > 6.0);
            self.moving = m;
            self.follow();
        } else {
            self.rest();
            self.moving = false;
        }
        self.gap = self.cut();
        self.moving |= was != self.gap;
        self.moving
    }

    fn advance(&mut self, dt: f32) {
        let n = (dt / STEP).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as i32 {
            [&mut self.c, &mut self.a, &mut self.d].into_iter().for_each(|s| s.step(h));
            for b in &mut self.beads {
                if b.wait > 0.0 {
                    b.wait -= h;
                } else {
                    [&mut b.x, &mut b.y, &mut b.w].into_iter().for_each(|s| s.step(h));
                }
            }
        }
        // отскок не уводит плашку за край
        self.d.x = self.d.x.max(0.0);
        self.a.x = self.a.x.max(8.0);
    }

    /// всё втянулось, поверхность больше не нужна
    pub fn dry(&self) -> bool {
        self.closing && self.d.x < 3.0
    }

    /// плашка на поверхности: w×h по середине нынешней длины, прижата к нижнему (дальнему) краю
    pub fn body(&self, w: i32, h: i32) -> R {
        let (c, d) = ((self.c.x - self.origin() as f32).round() as i32, self.d.x.round() as i32);
        match self.edge {
            Edge::Top => R::new(c - w / 2, d - h, w, h),
            Edge::Bottom => R::new(c - w / 2, self.size.1 - d, w, h),
            Edge::Left => R::new(d - w, c - h / 2, w, h),
            Edge::Right => R::new(self.size.0 - d, c - h / 2, w, h),
        }
    }

    /// что от плашки уже видно
    pub fn shown(&self) -> R {
        let (c, a, d) = (self.c.x - self.origin() as f32, self.a.x, self.d.x);
        let off = if self.joined { 0.0 } else { OFF };
        let (u, l) = ((c - a).round() as i32, (a * 2.0).round() as i32);
        let (v, t) = (off as i32, (d - off).max(0.0).round() as i32);
        match self.edge {
            Edge::Top => R::new(u, v, l, t),
            Edge::Bottom => R::new(u, self.size.1 - v - t, l, t),
            Edge::Left => R::new(v, u, t, l),
            Edge::Right => R::new(self.size.0 - v - t, u, t, l),
        }
    }

    /// ряды капель: длина и сколько в ряду. Рядов — сколько надо, а длиной они почти равны
    fn lay(&self, list: &[Want]) -> Vec<(f32, usize)> {
        let fill = |room: f32| {
            let mut rows: Vec<(f32, usize)> = vec![];
            for q in list {
                match rows.last_mut() {
                    Some((l, n)) if *l + GAP + q.w as f32 <= room => (*l, *n) = (*l + GAP + q.w as f32, *n + 1),
                    _ => rows.push((q.w as f32, 1)),
                }
            }
            rows
        };
        let mut room = (self.size.0 - 16 - list.iter().map(|q| q.fat).max().unwrap_or(0).max(6)) as f32;
        let mut rows = fill(room);
        while rows.len() > 1 {
            room -= 6.0;
            let tight = fill(room);
            if tight.len() > rows.len() || tight.iter().any(|r| r.0 > room) {
                break;
            }
            rows = tight;
        }
        let mut it = list.iter();
        for (l, n) in &mut rows {
            *l += it.by_ref().take(*n).map(|q| q.fat).sum::<i32>() as f32;
        }
        rows
    }

    pub fn rows(&self, list: &[Want]) -> i32 {
        self.lay(list).len() as i32
    }

    /// расставить капли рядами под плашкой w×h (над ней — у нижнего бара); лишние втягиваются
    pub fn set_beads(&mut self, list: Vec<Want>, w: i32, h: i32) {
        let up = self.edge == Edge::Bottom;
        // где плашка встанет, а не где она сейчас: капли падают сразу к своим местам
        let (cx, foot) = {
            let c = self.c.to - self.origin() as f32;
            let off = if self.joined { 0.0 } else { OFF };
            match self.edge {
                Edge::Top => (c, h as f32 + off),
                Edge::Bottom => (c, self.size.1 as f32 - h as f32 - off),
                Edge::Left => (w as f32 / 2.0 + off, c + h as f32 / 2.0),
                Edge::Right => (self.size.0 as f32 - w as f32 / 2.0 - off, c + h as f32 / 2.0),
            }
        };
        let room = (self.size.0 - 16) as f32;
        let rows = self.lay(&list);
        let (bx, by) = (cx, if up { foot + 16.0 } else { foot - 16.0 });
        let mut list = list.into_iter();
        let mut kept: Vec<Bead> = vec![];
        for (j, (l, n)) in rows.into_iter().enumerate() {
            let y = GAP + 4.0 + BEAD as f32 / 2.0 + j as f32 * (BEAD as f32 + GAP - 2.0);
            let y = if up { foot - y } else { foot + y };
            let mut x = (cx - l / 2.0).clamp(8.0, (room + 8.0 - l).max(8.0));
            for (i, q) in list.by_ref().take(n).enumerate() {
                let w = (q.w + q.fat) as f32;
                let half = w / 2.0;
                let b = match self.beads.iter().position(|b| b.act == q.act && !b.gone) {
                    Some(k) => self.beads.swap_remove(k),
                    None => {
                        // от середины к краям
                        let late = (i as f32 - (n as f32 - 1.0) / 2.0).abs() * 0.035 + j as f32 * 0.06 + 0.12;
                        let from = bx + (x + half - bx) * 0.7;
                        Bead { act: q.act.clone(), text: String::new(), icon: "", hot: false, x: Spring::new(from, 2.6, 0.7), y: Spring::new(by, 2.6, 0.55), w: Spring::new(half * 0.7, 3.0, 0.7), gone: false, wait: late }
                    }
                };
                kept.push(Bead { text: q.text, icon: q.icon, hot: q.hot, x: Spring { to: x + half, ..b.x }, y: Spring { to: y, ..b.y }, w: Spring { to: half, ..b.w }, ..b });
                x += w + GAP;
            }
        }
        // выбранная летит в самую середину плашки, остальные — в ближний край
        for mut b in self.beads.drain(..) {
            b.gone = true;
            b.wait = 0.0;
            (b.x.to, b.y.to) = if b.hot { (cx, if up { foot + h as f32 / 2.0 } else { foot - h as f32 / 2.0 }) } else { (b.x.x, by) };
            b.w.to = 10.0;
            kept.push(b);
        }
        self.beads = kept;
    }

    /// поле в точке поверхности: меньше нуля — жидкость
    fn at_point(&self, x: f32, y: f32) -> f32 {
        let (u, v) = match self.edge {
            Edge::Top => (x, y),
            Edge::Bottom => (x, self.size.1 as f32 - y),
            Edge::Left => (y, x),
            Edge::Right => (y, self.size.0 as f32 - x),
        };
        let mut f = f32::MAX;
        let (c, a, d) = (self.c.x - self.origin() as f32, self.a.x, self.d.x);
        if d > 1.0 {
            // край прогибается вслед за движением и тут же выпрямляется
            let q = ((u - c) / a).clamp(-1.0, 1.0);
            let v = v - (self.d.v * 0.022).clamp(-7.0, 12.0) * (1.0 - q * q);
            let top = if self.joined { -40.0 } else { OFF };
            let (half, mid) = ((d - top) / 2.0, (d + top) / 2.0);
            let r = 18.0f32.min((d * 0.5).max(1.0)).min(a);
            f = boxed(u - c, v - mid, a, half.max(1.0), r);
        }
        if self.joined {
            f = smin(v + 0.01, f, SLOPE.min(d * 1.1));
        }
        let b = self.beads.iter().map(|b| boxed(x - b.x.x, y - b.y.x, b.w.x, BEAD as f32 / 2.0, if self.edge.vert() { 13.0 } else { 14.0 })).fold(f32::MAX, f32::min);
        if b < NECK { smin(f, b, NECK) } else { f.min(b) }
    }

    /// где поле вообще может быть жидкостью: остальное не считается
    fn bounds(&self) -> R {
        let s = self.shown();
        let g = SLOPE as i32 + 2 * CELL;
        let (mut x0, mut y0, mut x1, mut y1) = (s.x, s.y, s.right(), s.bottom());
        if self.edge.vert() { (y0, y1) = (y0 - g, y1 + g) } else { (x0, x1) = (x0 - g, x1 + g) }
        (x0, y0, x1, y1) = (x0 - 16, y0 - 16, x1 + 16, y1 + 16);
        for b in &self.beads {
            let r = b.rect().inset(-8);
            (x0, y0, x1, y1) = (x0.min(r.x), y0.min(r.y), x1.max(r.right()), y1.max(r.bottom()));
        }
        R::new(x0, y0, x1 - x0, y1 - y0).inter(&R::new(0, 0, self.size.0, self.size.1))
    }

    /// докуда жидкость тянется по самому бару, целыми клетками
    fn cut(&self) -> (i32, i32) {
        if !self.joined || self.d.x <= 1.0 {
            return (0, 0);
        }
        let (n, o, h) = (self.along() / CELL, self.origin(), CELL as f32 / 2.0);
        let wet = |i: &i32| {
            let u = *i as f32 * CELL as f32 + h;
            let (x, y) = match self.edge {
                Edge::Top => (u, h),
                Edge::Bottom => (u, self.size.1 as f32 - h),
                Edge::Left => (h, u),
                Edge::Right => (self.size.0 as f32 - h, u),
            };
            self.at_point(x, y) < 0.0
        };
        match ((0..n).find(wet), (0..n).rev().find(wet)) {
            (Some(a), Some(b)) => (o + a * CELL, o + (b + 1) * CELL),
            _ => (0, 0),
        }
    }

    /// куда попадает мышь: плашка (под грузом — с запасом) и капли
    pub fn hits(&self) -> Vec<R> {
        if self.closing {
            return vec![];
        }
        let s = self.shown();
        let mut l = vec![if self.over { s.inset(-24) } else { s }];
        l.extend(self.beads.iter().filter(|b| !b.gone).map(Bead::rect));
        l
    }

    pub fn draw(&self, ui: &mut Ui) {
        let b = self.bounds();
        if b.empty() {
            return;
        }
        let (fill, line) = (ui.t.glass_panel(), ui.t.border);
        let smooth = ui.cv.style.smooth;
        // сетка всегда от угла поверхности, чтобы клетки не ползли вместе с плашкой
        let (i0, j0) = (b.x / CELL, b.y / CELL);
        let (nx, ny) = ((b.right() + CELL - 1) / CELL - i0, (b.bottom() + CELL - 1) / CELL - j0);
        let (nx, ny) = if smooth { (nx + 1, ny + 1) } else { (nx, ny) };
        let half = if smooth { 0.0 } else { CELL as f32 / 2.0 };
        let mut g = self.grid.borrow_mut();
        g.clear();
        for j in 0..ny {
            for i in 0..nx {
                g.push(self.at_point(((i0 + i) * CELL) as f32 + half, ((j0 + j) * CELL) as f32 + half));
            }
        }
        // пиксельный край в движении рыхлый
        let loose = if smooth || !self.moving { 0.0 } else { (self.d.v.abs().max(self.a.v.abs()) * 0.02).min(7.0) };
        let wet = |i: i32, j: i32| {
            if i < 0 || j < 0 || i >= nx || j >= ny {
                // за краем поверхности — бар, жидкость с ним одно целое
                return self.joined && match self.edge {
                    Edge::Top => j0 + j < 0,
                    Edge::Bottom => (j0 + j) * CELL >= self.size.1,
                    Edge::Left => i0 + i < 0,
                    Edge::Right => (i0 + i) * CELL >= self.size.0,
                };
            }
            let mut f = g[(j * nx + i) as usize];
            if loose > 0.0 {
                f += (BAYER[((j0 + j) & 3) as usize][((i0 + i) & 3) as usize] as f32 / 15.0 - 0.5) * loose;
            }
            f < 0.0
        };
        let mut open: Vec<R> = vec![];
        let glass = fill.a() < 255;
        for j in 0..ny {
            let y = (j0 + j) * CELL;
            let mut now: Vec<R> = vec![];
            let mut i = 0;
            while i < nx {
                if !wet(i, j) {
                    i += 1;
                    continue;
                }
                let from = i;
                while i < nx && wet(i, j) {
                    i += 1;
                }
                let r = R::new((i0 + from) * CELL, y, (i - from) * CELL, CELL);
                if !smooth {
                    ui.cv.fill(r, fill);
                }
                now.push(r);
            }
            if glass {
                // одинаковые строки — одним куском: композитору нужен короткий список
                for r in now {
                    match open.iter_mut().rev().take(12).find(|o| o.x == r.x && o.w == r.w && o.bottom() == r.y) {
                        Some(o) => o.h += CELL,
                        None => open.push(r),
                    }
                }
            }
        }
        ui.cv.blur.extend(open);
        if smooth {
            ui.cv.field((i0 * CELL, j0 * CELL), (CELL, nx as usize), &g, fill, line, 1.0);
            return;
        }
        for j in 0..ny {
            for i in 0..nx {
                if !wet(i, j) {
                    continue;
                }
                let (x, y) = ((i0 + i) * CELL, (j0 + j) * CELL);
                let (l, r, u, d) = (wet(i - 1, j), wet(i + 1, j), wet(i, j - 1), wet(i, j + 1));
                let e = CELL - 1;
                for (dry, q) in [(!l, R::new(x, y, 1, CELL)), (!r, R::new(x + e, y, 1, CELL)), (!u, R::new(x, y, CELL, 1)), (!d, R::new(x, y + e, CELL, 1))] {
                    if dry {
                        ui.cv.fill(q, line);
                    }
                }
                // внутренний угол ступеньки
                for (dry, qx, qy) in [(l && u && !wet(i - 1, j - 1), x, y), (r && u && !wet(i + 1, j - 1), x + e, y), (l && d && !wet(i - 1, j + 1), x, y + e), (r && d && !wet(i + 1, j + 1), x + e, y + e)] {
                    if dry {
                        ui.cv.fill(R::new(qx, qy, 1, 1), line);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pour(edge: Edge, joined: bool) -> Liquid {
        let mut l = Liquid::new("x", edge, joined, (620, 460), (400, 32), (0, 1920), 700);
        l.want = 700.0;
        l.aim(300, 120, 0);
        l.start_here();
        l
    }

    fn beads() -> Vec<Want> {
        ["a", "b", "c"].iter().map(|t| Want { act: Act::Shelf(t), text: t.to_string(), icon: "", hot: *t == "b", w: 60, fat: 0 }).collect()
    }

    /// без часов: шаги подаются руками
    fn run(l: &mut Liquid, dt: f32, n: usize) {
        for _ in 0..n {
            l.advance(dt);
            assert!(l.d.x.is_finite() && l.d.x < 400.0 && l.a.x < 600.0);
        }
    }

    #[test]
    fn flows_to_its_place_at_any_frame_rate() {
        for (dt, n) in [(1.0 / 240.0, 960), (1.0 / 60.0, 240), (0.1, 40)] {
            let mut l = pour(Edge::Top, true);
            l.set_beads(beads(), 300, 120);
            run(&mut l, dt, n);
            assert!((l.d.x - 120.0).abs() < 1.0 && (l.a.x - 150.0).abs() < 1.0, "{dt}: {} {}", l.d.x, l.a.x);
            assert!(l.beads.iter().all(|b| b.ripe()));
        }
    }

    #[test]
    fn settled_liquid_asks_for_nothing() {
        let mut l = pour(Edge::Top, true);
        l.rest();
        l.gap = l.cut();
        assert!(!l.step(true) && !l.moving);
        assert!(l.gap.0 < 550 && l.gap.1 > 850, "{:?}", l.gap);
    }

    #[test]
    fn shape_is_whole_and_beads_come_off() {
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let mut l = pour(edge, true);
            l.set_beads(beads(), 300, 120);
            l.rest();
            let b = l.body(300, 120);
            assert!(l.at_point((b.x + b.w / 2) as f32, b.cy() as f32) < 0.0, "{edge:?}");
            for d in &l.beads {
                let r = d.rect();
                assert!(l.at_point(d.x.x, d.y.x) < 0.0);
                // между каплей и плашкой сухо
                let y = if edge == Edge::Bottom { (r.bottom() + b.y) / 2 } else { (r.y + b.bottom()) / 2 };
                assert!(l.at_point(d.x.x, y as f32) > 0.0, "{edge:?}");
                assert!(r.x >= 0 && r.right() <= 620 && r.y >= 0 && r.bottom() <= 460, "{edge:?} {r:?}");
            }
        }
    }

    #[test]
    fn rows_are_even_and_calm() {
        let l = Liquid::new("x", Edge::Top, true, (300, 460), (400, 32), (0, 1920), 700);
        let list = |fat: usize| (0..7).map(|i| Want { act: Act::Shelf("a"), text: String::new(), icon: "", hot: false, w: 60, fat: if i == fat { 6 } else { 0 } }).collect::<Vec<_>>();
        let n = |fat| l.lay(&list(fat)).iter().map(|r| r.1).collect::<Vec<_>>();
        assert_eq!(n(9), [4, 3]);
        assert!((0..7).all(|i| n(i) == [4, 3]), "под курсором ряды те же"); // i18n-ok
    }

    #[test]
    fn stays_inside_a_short_or_narrow_place() {
        let mut l = Liquid::new("x", Edge::Top, true, (620, 400), (0, 32), (0, 700), 5);
        l.want = 5.0;
        l.aim(300, 120, 0);
        l.rest();
        assert!(l.shown().x >= 0 && l.gap.0 >= 0);
        // места меньше самой плашки — посередине, без паники
        let mut l = Liquid::new("x", Edge::Left, false, (400, 300), (32, 0), (0, 300), 5);
        l.want = 5.0;
        l.aim(420, 400, 80);
        l.rest();
        assert!(l.c.x > 0.0);
    }

    #[test]
    fn dries_out_when_closed() {
        let mut l = pour(Edge::Bottom, true);
        l.rest();
        assert!(!l.dry());
        l.closing = true;
        l.aim(300, 120, 0);
        l.set_beads(vec![], 300, 120);
        for _ in 0..120 {
            l.advance(1.0 / 60.0);
        }
        assert!(l.dry() && l.hits().is_empty());
    }
}
