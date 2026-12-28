// Музыкальная сцена. `Scene` — то, что общее у всей музыки на экране: обложка (новая проступает поверх
// прежней), её тона, перетекающие друг в друга, и пластинка, что выезжает, когда заиграло. Виджет
// стола `scene` — четыре постановки: сцена (обложка, строка песни, визуализатор), вертушка с
// тонармом, караоке и ночной город с обложкой вместо луны.

use crate::app::{App, SKind, State};
use crate::config::Widget;
use crate::cover::{self, Cover};
use crate::font::PX;
use crate::gfx::{Canvas, Img, C, R};
use crate::songtext;
use crate::ui::{Act, Cur, Ui};
use std::rc::Rc;
use std::time::Instant;

pub const LAYOUTS: &[(&str, &str)] = &[("stage", "сцена"), ("vinyl", "вертушка"), ("lyrics", "караоке"), ("city", "ночной город")];

/// смена обложки и перетекание цветов, мс (на скорость анимаций)
const BUILD: f32 = 900.0;
/// пластинка выезжает и прячется, мс
const SLIDE: f32 = 420.0;

#[derive(Default)]
pub struct Scene {
    pub img: Option<Rc<Cover>>,
    pub old: Option<Rc<Cover>>,
    from: Option<[C; 3]>,
    to: Option<[C; 3]>,
    at: Option<Instant>,
    /// играет ли и с какого мига
    play: (bool, Option<Instant>),
}

impl Scene {
    fn part(st: &State, at: Option<Instant>, ms: f32) -> f32 {
        match at {
            Some(t) if st.set.anim() && !st.still => (t.elapsed().as_secs_f32() * 1000.0 / (ms * st.set.anim_speed.max(0.1))).min(1.0),
            _ => 1.0,
        }
    }

    /// ход смены обложки 0..1
    pub fn k(&self, st: &State) -> f32 {
        Self::part(st, self.at, BUILD)
    }

    /// пластинка снаружи: 0 — в конверте, 1 — выехала
    pub fn out(&self, st: &State, anim: &mut bool) -> f32 {
        let k = Self::part(st, self.play.1, SLIDE);
        *anim |= k < 1.0;
        let k = 1.0 - (1.0 - k).powi(3);
        if self.play.0 { k } else { 1.0 - k }
    }

    /// тона обложки сейчас: между прошлой и новой; нет обложки — от акцента темы
    pub fn tones(&self, st: &State) -> [C; 3] {
        let a = C::hex(st.set.accent_rgb());
        let base = [a, crate::theme::scale_v(a, 0.75), crate::theme::scale_v(a, 1.3)];
        let k = self.k(st);
        let k = k * k * (3.0 - 2.0 * k);
        let (from, to) = (self.from.unwrap_or(base), self.to.unwrap_or(base));
        std::array::from_fn(|i| from[i].lerp_rgb(to[i], k))
    }

    pub fn accent(&self, st: &State) -> C {
        self.tones(st)[0]
    }

    pub fn mock(c: Rc<Cover>) -> Scene {
        Scene { to: Some(c.tones), img: Some(c), play: (true, None), ..Default::default() }
    }

    /// прежняя обложка дорисована: отпустить
    pub fn rest(&mut self) {
        if self.old.is_some() && self.at.is_none_or(|t| t.elapsed().as_millis() > 5000) {
            self.old = None;
        }
    }
}

pub fn placed(st: &State) -> bool {
    st.set.widgets.iter().any(|w| w.on && w.kind == "scene")
}

/// цвет клетки (cx, cy) из n×n
fn at(img: &Img, cx: i32, cy: i32, n: i32) -> Option<C> {
    let (x, y) = ((cx * 2 + 1) * img.w / (2 * n), (cy * 2 + 1) * img.h / (2 * n));
    img.px.get((y * img.w + x) as usize).map(|p| C(p | 0xff00_0000))
}

/// кубик: грань, свет сверху и слева, тень снизу и справа; `k` — вырос на столько
fn cube(cv: &mut Canvas, (x, y): (i32, i32), cell: i32, c: C, k: f32) {
    let s = ((cell as f32 * k).round() as i32).min(cell);
    if s <= 0 {
        return;
    }
    let (x, y) = (x + (cell - s) / 2, y + (cell - s) / 2);
    cv.fill(R::new(x, y, s, s), c);
    if s >= 4 {
        let (hi, lo) = (c.lerp_rgb(C(0xffff_ffff), 0.22), c.lerp_rgb(C(0xff00_0000), 0.34));
        cv.fill(R::new(x, y, s - 1, 1), hi);
        cv.fill(R::new(x, y + 1, 1, s - 2), hi);
        cv.fill(R::new(x, y + s - 1, s, 1), lo);
        cv.fill(R::new(x + s - 1, y, 1, s - 1), lo);
    }
}

/// обложка из n×n кубиков: новые падают на место снизу вверх, прежние под ними сжимаются; нижние
/// подсвечивает звук
pub fn cubes(ui: &mut Ui, st: &State, (x, y): (i32, i32), n: i32, cell: i32) {
    let (sc, t, k) = (&st.scene, ui.t, st.scene.k(st));
    let side = n * cell;
    if sc.img.is_none() && (sc.old.is_none() || k >= 1.0) {
        ui.cv.pxbox(R::new(x, y, side, side), &crate::gfx::BoxStyle::new(t.surface, t.border));
        ui.cv.icon_in("music", R::new(x, y, side, side), (side / 24).max(2), t.red);
        return;
    }
    ui.anim |= k < 1.0;
    for cy in 0..n {
        for cx in 0..n {
            let up = n - 1 - cy;
            // своя очередь: снизу вверх, внутри ряда — вразнобой
            let wait = up as f32 / n as f32 * 0.5 + cover::hash(cx, cy) * 0.28;
            let p = if k >= 1.0 { 1.0 } else { ((k - wait) / 0.22).clamp(0.0, 1.0) };
            let to = (x + cx * cell, y + cy * cell);
            if p < 0.5 {
                if let Some(c) = sc.old.as_ref().and_then(|i| at(&i.small, cx, cy, n)) {
                    cube(&mut ui.cv, to, cell, c, 1.0 - p * 2.0);
                }
            }
            let Some(c) = sc.img.as_ref().and_then(|i| at(&i.small, cx, cy, n)).filter(|_| p > 0.0) else { continue };
            let lit = st.viz.on && (up as f32) < st.viz.col(cx, n) * n as f32 * 0.5;
            let c = if lit { c.lerp_rgb(C(0xffff_ffff), 0.24) } else { c };
            cube(&mut ui.cv, (to.0, to.1 - ((1.0 - p) * (1.0 - p) * cell as f32 * 5.0) as i32), cell, c, 0.4 + 0.6 * p);
        }
    }
}

/// обложка у этого виджета: своя или как в настройках музыки
pub fn cover_of<'a>(st: &'a State, w: &'a Widget) -> &'a str {
    if w.cover.is_empty() { &st.set.music.cover } else { &w.cover }
}

pub fn draw(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let t = ui.t;
    if st.media.title.is_empty() {
        // без музыки — большая нота по центру, чтобы подпись правки её не закрывала
        let q = ((r.h - 60) / 14).clamp(2, 6);
        let y = r.y + (r.h - q * 7 - 26) / 2;
        ui.cv.icon("music", r.x + (r.w - q * 7) / 2, y, q, t.border.lerp(c, 0.55));
        ui.text_center(PX, R::new(r.x + 8, y + q * 7 + 8, r.w - 16, 18), "тишина — ничего не играет", t.text_dim);
        return;
    }
    let b = r.inset(if w.frame { 14 } else { 4 });
    if w.frame && w.plate_tone != "clear" && w.layout != "city" {
        crate::player::light(ui, st, R::new(r.x + 2, r.y + 2, r.w - 4, r.h - 4), 0.8);
    }
    match w.layout.as_str() {
        "vinyl" => turntable(ui, st, w, b, c),
        "lyrics" => karaoke(ui, st, w, r, b, c),
        "city" => night(ui, st, r, b, c),
        _ => stage(ui, st, w, b, c),
    }
}

/// строка песни в r; текста с метками нет — название крупно
fn words(ui: &mut Ui, st: &State, r: R, max: u16) {
    if songtext::synced(st).is_some() {
        songtext::stage(ui, st, r, max, true);
        return;
    }
    let (face, rows) = songtext::fit(ui.f, &st.media.title, r.w, r.h, max);
    let lh = ui.f.line(face) + 2;
    let y = r.y + (r.h - rows.len() as i32 * lh).max(0) / 2;
    let mid = st.set.music.lyr_align == "center";
    for (j, s) in rows.iter().enumerate() {
        let q = R::new(r.x, y + j as i32 * lh, r.w, lh);
        if mid {
            ui.cv.text_center(ui.f, face, q, s, ui.t.text);
        } else {
            ui.cv.text_in(ui.f, face, q, s, ui.t.text);
        }
    }
}

/// подпись сверху (и кнопки под мышью), визуализатор и нить позиции снизу; возвращает место между ними
fn dressed(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C, over: bool) -> R {
    let m = &st.media;
    let ctl = over && r.w > 200 && !st.editing;
    let head = R::new(r.x, r.y, if ctl { r.w - 94 } else { r.w }, 18);
    let name = if m.artist.is_empty() { m.player.clone() } else if songtext::synced(st).is_some() { format!("{} — {}", m.artist, m.title) } else { m.artist.clone() };
    ui.cv.text_in(ui.f, PX, head, &name, ui.t.text_dim);
    if ctl {
        crate::player::buttons(ui, st, r.right() - 86, r.y - 2);
    }
    let eh = (r.h / 4).clamp(14, 72);
    let py = r.bottom() - 4;
    crate::viz::draw(ui, st, R::new(r.x, py - 6 - eh, r.w, eh), &w.style, c);
    crate::player::track(ui, st, R::new(r.x, py - 4, r.w, 10), c);
    R::new(r.x, r.y + 24, r.w, r.h - 24 - eh - 18)
}

fn stage(ui: &mut Ui, st: &State, w: &Widget, b: R, c: C) {
    let over = ui.hover(b);
    let side = b.h;
    let style = cover_of(st, w);
    let a = R::new(b.x, b.y, side, side);
    cover::draw(ui, st, a, style);
    ui.zone(a, Act::MediaPlay, Cur::Pointer);
    let x = a.right() + cover::extra(style, side) + 18;
    let col = R::new(x, b.y, b.right() - x, b.h);
    if col.w < 60 {
        return;
    }
    let mid = dressed(ui, st, w, col, c, over);
    words(ui, st, mid, 32);
}

/// вертушка: крупный диск, тонарм едет к центру вместе с песней
fn turntable(ui: &mut Ui, st: &State, w: &Widget, b: R, c: C) {
    let t = ui.t;
    let over = ui.hover(b);
    let deck = R::new(b.x, b.y, b.h + b.h / 5, b.h);
    let d = R::new(b.x + 4, b.y + 4, b.h - 8, b.h - 8);
    ui.cv.pxbox(deck, &crate::gfx::BoxStyle::new(t.surface, t.border).bevel(true));
    cover::pulse(ui, st, d.inset(6), true);
    // наклейка у вертушки мельче, чем у «диска»: видны канавки
    cover::record(ui, st, d);
    let m = &st.media;
    let at = if m.length > 0.0 { (m.now_pos() / m.length).clamp(0.0, 1.0) as f32 } else { 0.3 };
    let down = st.scene.out(st, &mut ui.anim);
    // ось тонарма — справа сверху; на паузе он отведён с пластинки
    let (px, py) = (deck.right() - b.h / 9, b.y + b.h / 8);
    let len = b.h as f32 * 0.66;
    let a = (92.0 + down * (15.0 + at * 21.0)).to_radians();
    let tip = (px + (a.cos() * len) as i32, py + (a.sin() * len) as i32);
    let n = len as i32;
    let q = (b.h / 60).clamp(2, 4);
    for (dx, col) in [(q, C(0xff00_0000).alpha(0.35)), (0, t.text_dim)] {
        if ui.cv.style.smooth {
            let at = |p: (i32, i32)| (p.0 as f32 + dx as f32 + q as f32 / 2.0, p.1 as f32 + dx as f32 + q as f32 / 2.0);
            ui.cv.stroke(&[at((px, py)), at(tip)], q as f32, col);
            continue;
        }
        for i in 0..=n {
            let f = i as f32 / n as f32;
            ui.cv.fill(R::new(px + ((tip.0 - px) as f32 * f) as i32 + dx, py + ((tip.1 - py) as f32 * f) as i32 + dx, q, q), col);
        }
    }
    ui.cv.dot_mark(R::new(tip.0 - q, tip.1 - q, q * 3, q * 4), c);
    ui.cv.pxbox(R::new(px - q * 3, py - q * 3, q * 7, q * 7), &crate::gfx::BoxStyle::new(t.surface_hi.alpha(1.0), t.text_faint));
    ui.cv.dot_mark(R::new(px - q / 2, py - q / 2, q * 2, q * 2), t.ember);
    ui.zone(deck, Act::MediaPlay, Cur::Pointer);
    let x = deck.right() + 18;
    let col = R::new(x, b.y, b.right() - x, b.h);
    if col.w < 60 {
        return;
    }
    let mid = dressed(ui, st, w, col, c, over);
    words(ui, st, mid, 32);
}

/// караоке: строка во всю ширину, визуализатор — полом под ней
fn karaoke(ui: &mut Ui, st: &State, w: &Widget, r: R, b: R, c: C) {
    let over = ui.hover(r);
    let eh = b.h * 3 / 10;
    let was = ui.cv.opacity;
    ui.cv.opacity = was * 0.55;
    crate::viz::draw(ui, st, R::new(r.x + 2, r.bottom() - eh - 2, r.w - 4, eh), &w.style, c);
    ui.cv.opacity = was;
    let s = (b.h / 5).clamp(24, 44);
    cover::draw(ui, st, R::new(b.x, b.y, s, s), "sharp");
    let m = &st.media;
    let tw = b.w - s - 10 - if over { 94 } else { 0 };
    if songtext::synced(st).is_some() {
        ui.cv.text_in(ui.f, PX, R::new(b.x + s + 10, b.y, tw, if m.artist.is_empty() { s } else { s / 2 + 2 }), &m.title, ui.t.text);
    }
    ui.cv.text_in(ui.f, PX, R::new(b.x + s + 10, b.y + s / 2 - 1, tw, s / 2 + 2), &m.artist, ui.t.text_dim);
    if over && !st.editing {
        crate::player::buttons(ui, st, b.right() - 86, b.y);
    }
    words(ui, st, R::new(b.x, b.y + s + 4, b.w, b.h - s - eh + 6), 48);
    crate::player::track(ui, st, R::new(b.x, b.bottom() - 8, b.w, 10), c);
}

/// ночной город: дома — визуализатор, обложка — луна
fn night(ui: &mut Ui, st: &State, r: R, b: R, c: C) {
    let over = ui.hover(r);
    let moon = (b.h * 2 / 5).clamp(40, 140);
    crate::viz::draw(ui, st, R::new(r.x + 2, r.y + 2, r.w - 4, r.h - 4), "city", c);
    let m = R::new(b.right() - moon - 6, b.y + 4, moon, moon);
    cover::pulse(ui, st, m, true);
    cover::draw(ui, st, m, "disc");
    ui.zone(m, Act::MediaPlay, Cur::Pointer);
    let w = b.w - moon - 24;
    let md = &st.media;
    let name = if md.artist.is_empty() { md.title.clone() } else { format!("{} — {}", md.artist, md.title) };
    ui.cv.text_in(ui.f, PX, R::new(b.x, b.y, if over { w - 94 } else { w }, 18), &name, ui.t.text);
    if over && !st.editing {
        crate::player::buttons(ui, st, b.x + w - 86, b.y - 2);
    }
    if songtext::synced(st).is_some() {
        songtext::stage(ui, st, R::new(b.x, b.y + 24, w, (moon - 16).max(24)), 32, false);
    }
    crate::player::track(ui, st, R::new(b.x, b.bottom() - 8, b.w, 10), c);
}

impl App {
    /// обложка сменилась (или не нашлась: `failed`), заиграло или встало
    pub fn scene_sync(&mut self, failed: bool) {
        let play = self.st.media.playing();
        if play != self.st.scene.play.0 {
            self.st.scene.play = (play, Some(Instant::now()));
        }
        if self.st.media.title.is_empty() {
            // музыки нет — нет и картинок в памяти
            self.st.scene = Scene::default();
            self.st.art.clear();
            return;
        }
        let url = &self.st.media.art;
        let img = match self.st.art.get(url).filter(|_| !url.is_empty()) {
            // ещё качается: прежняя обложка стоит, пока новая не придёт
            Some(None) if !failed => return,
            Some(Some(i)) => Some(i.clone()),
            _ => None,
        };
        let same = match (&img, &self.st.scene.img) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let from = Some(self.st.scene.tones(&self.st));
        let to = img.as_ref().map(|c| c.tones);
        let old = self.st.scene.img.take();
        if let Some(o) = &old {
            o.photo.rest();
        }
        self.st.scene = Scene { img, old, from, to, at: Some(Instant::now()), play: self.st.scene.play };
        self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Popup | SKind::Widget(_)));
    }

    pub fn scene_dirty(&mut self) {
        let ids: Vec<u32> = self.st.set.widgets.iter().filter(|w| w.on && w.kind == "scene").map(|w| w.id).collect();
        if !ids.is_empty() {
            self.dirty_where(|k| matches!(k, SKind::Widget(id) if ids.contains(id)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubes_read_the_middle_of_their_cell() {
        let img = Img { w: 64, h: 64, px: vec![0x0012_3456; 64 * 64] };
        assert!(at(&img, 31, 31, 32).is_some_and(|c| c.0 == 0xff12_3456));
        assert!(at(&Img { w: 9, h: 9, px: vec![] }, 3, 3, 4).is_none());
    }
}
