// Музыкальная сцена (виджет стола `scene`): обложка собирается из кубиков, цвета виджета перетекают
// в её тон, звучащая строка песни загорается слева направо в такт, под ней — эквалайзер. Звук, текст
// и обложка — те же, что у всплывашки музыки (audio.rs, lyrics.rs, media.rs): второго захвата и
// второго поиска нет. Сцены на столе нет — здесь не считается и не хранится ничего.

use crate::app::{App, SKind, State};
use crate::config::Widget;
use crate::font::{self, Face, PX};
use crate::gfx::{Canvas, Img, C, R};
use crate::ui::{Act, Cur, Tone, Ui};
use std::rc::Rc;
use std::time::Instant;

/// сборка обложки и перетекание цветов, мс (на скорость анимаций)
const BUILD: f32 = 1100.0;

#[derive(Default)]
pub struct Scene {
    /// обложка, что собрана или собирается, и прежняя под ней
    img: Option<Rc<Img>>,
    old: Option<Rc<Img>>,
    from: Option<C>,
    to: Option<C>,
    at: Option<Instant>,
}

impl Scene {
    /// ход сборки 0..1
    fn k(&self, st: &State) -> f32 {
        match self.at {
            Some(t) if st.set.anim() && !st.still => (t.elapsed().as_secs_f32() * 1000.0 / (BUILD * st.set.anim_speed.max(0.1))).min(1.0),
            _ => 1.0,
        }
    }

    /// акцент сцены сейчас: между прошлой обложкой и новой; нет обложки — акцент темы
    pub fn accent(&self, st: &State) -> C {
        let base = C::hex(st.set.accent_rgb());
        let k = self.k(st);
        self.from.unwrap_or(base).lerp_rgb(self.to.unwrap_or(base), k * k * (3.0 - 2.0 * k))
    }

    pub fn mock(img: Img) -> Scene {
        let to = tone(&img);
        Scene { img: Some(Rc::new(img)), to, ..Default::default() }
    }
}

/// тон обложки: самый сочный, а у серой — её средний; слишком тёмный поднят, чтобы читался
fn tone(img: &Img) -> Option<C> {
    let c = crate::widgets::wall_dominant(img).map(C::hex).or_else(|| {
        let n = img.px.len() as u64;
        let sum = |s: u32| img.px.iter().map(|p| (p >> s & 255) as u64).sum::<u64>();
        (n > 0).then(|| C::hex(((sum(16) / n) as u32) << 16 | ((sum(8) / n) as u32) << 8 | (sum(0) / n) as u32))
    })?;
    let (r, g, b) = c.rgbf();
    let v = r.max(g).max(b);
    Some(if v < 0.05 { C::hex(0x808080) } else if v < 0.62 { crate::theme::scale_v(c, 0.62 / v) } else { c })
}

pub fn placed(st: &State) -> bool {
    st.set.widgets.iter().any(|w| w.on && w.kind == "scene")
}

fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    ((h ^ h >> 12) & 255) as f32 / 255.0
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
fn cover(ui: &mut Ui, st: &State, (x, y): (i32, i32), n: i32, cell: i32) {
    let (sc, t, k) = (&st.scene, ui.t, st.scene.k(st));
    let side = n * cell;
    if sc.img.is_none() && (sc.old.is_none() || k >= 1.0) {
        ui.cv.pxbox(R::new(x, y, side, side), &crate::gfx::BoxStyle::new(t.surface, t.border));
        ui.cv.icon_in("music", R::new(x, y, side, side), (side / 24).max(2), t.red);
        return;
    }
    ui.anim |= k < 1.0;
    let loud = st.media.playing() && !st.viz.is_empty();
    for cy in 0..n {
        for cx in 0..n {
            let up = n - 1 - cy;
            // своя очередь: снизу вверх, внутри ряда — вразнобой
            let wait = up as f32 / n as f32 * 0.5 + hash(cx, cy) * 0.28;
            let p = if k >= 1.0 { 1.0 } else { ((k - wait) / 0.22).clamp(0.0, 1.0) };
            let to = (x + cx * cell, y + cy * cell);
            if p < 0.5 {
                if let Some(c) = sc.old.as_ref().and_then(|i| at(i, cx, cy, n)) {
                    cube(&mut ui.cv, to, cell, c, 1.0 - p * 2.0);
                }
            }
            let Some(c) = sc.img.as_ref().and_then(|i| at(i, cx, cy, n)).filter(|_| p > 0.0) else { continue };
            let lit = loud && (up as f32) < st.viz[cx as usize * st.viz.len() / n as usize] * n as f32 * 0.5;
            let c = if lit { c.lerp_rgb(C(0xffff_ffff), 0.24) } else { c };
            cube(&mut ui.cv, (to.0, to.1 - ((1.0 - p) * (1.0 - p) * cell as f32 * 5.0) as i32), cell, c, 0.4 + 0.6 * p);
        }
    }
}

/// строка песни и доля, которую уже спели: к концу строки — чуть раньше следующей, но не дольше
/// семи секунд (за ней бывает проигрыш)
fn sung(ly: &crate::lyrics::Lyrics, i: usize, pos: f64) -> f32 {
    let from = ly.lines[i].at;
    let to = ly.lines.get(i + 1).map_or(from + 4.0, |l| l.at);
    ((pos + 0.15 - from) / ((to - from) * 0.88).clamp(0.4, 7.0)).clamp(0.0, 1.0) as f32
}

/// строка в несколько рядов: загорелась по букве на долю k
fn sweep(ui: &mut Ui, face: Face, rows: &[String], r: R, lh: i32, k: f32, (dim, lit): (C, C)) {
    let mut left = (rows.iter().map(|s| ui.f.width(face, s)).sum::<i32>() as f32 * k) as i32;
    for (j, s) in rows.iter().enumerate() {
        let (mut w, mut cut) = (0, 0);
        for (i, c) in s.char_indices() {
            let to = i + c.len_utf8();
            let cw = ui.f.width(face, &s[i..to]);
            if w + cw / 2 >= left {
                break;
            }
            (w, cut) = (w + cw, to);
        }
        let y = r.y + j as i32 * lh;
        ui.cv.text_in(ui.f, face, R::new(r.x, y, r.w, lh), &s[..cut], lit);
        ui.cv.text_in(ui.f, face, R::new(r.x + w, y, r.w - w, lh), &s[cut..], dim);
        left -= ui.f.width(face, s);
    }
}

/// самый крупный шрифт, которым строка встаёт в место целиком; и самым мелким не встала — сколько влезет
fn fit(ui: &mut Ui, s: &str, w: i32, h: i32) -> (Face, Vec<String>) {
    let mut out = (PX, vec![]);
    for px in [32, 24, 16] {
        let face = font::px(px);
        let n = (h / (ui.f.line(face) + 2)).max(1) as usize;
        out = (face, ui.f.wrap(face, s, w, n + 1));
        if out.1.len() <= n && out.1.iter().all(|l| ui.f.width(face, l) <= w) {
            return out;
        }
        out.1.truncate(n);
    }
    out
}

pub fn draw(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let t = ui.t;
    let m = &st.media;
    if m.title.is_empty() {
        // без музыки — большая нота по центру, чтобы подпись правки её не закрывала
        let q = ((r.h - 60) / 14).clamp(2, 6);
        let y = r.y + (r.h - q * 7 - 26) / 2;
        ui.cv.icon("music", r.x + (r.w - q * 7) / 2, y, q, t.border.lerp(c, 0.55));
        ui.text_center(PX, R::new(r.x + 8, y + q * 7 + 8, r.w - 16, 18), "тишина — ничего не играет", t.text_dim);
        return;
    }
    let pad = if w.frame { 14 } else { 4 };
    let b = r.inset(pad);
    let n = if b.h >= 128 { 32 } else { 16 };
    let cell = (b.h / n).max(2);
    let side = n * cell;
    let a = (b.x, b.y + (b.h - side) / 2);
    cover(ui, st, a, n, cell);
    ui.zone(R::new(a.0, a.1, side, side), Act::MediaPlay, Cur::Pointer);

    let x = b.x + side + 18;
    let tw = b.right() - x;
    if tw < 60 {
        return;
    }
    let pos = m.now_pos();
    // кнопки — только под мышью: в покое сцена чистая
    let ctl = ui.hover(r) && tw > 200 && !st.editing;
    if ctl {
        let bx = b.right() - 86;
        ui.button(R::new(bx, b.y - 2, 26, 22), "", "prev", Tone::Ghost, false, true, Act::MediaPrev);
        ui.button(R::new(bx + 30, b.y - 2, 26, 22), "", if m.playing() { "pause" } else { "play" }, Tone::Ghost, false, true, Act::MediaPlay);
        ui.button(R::new(bx + 60, b.y - 2, 26, 22), "", "next", Tone::Ghost, false, true, Act::MediaNext);
    }
    // снизу: эквалайзер и нить позиции (щёлкнуть или потянуть — перемотка)
    let eh = (b.h / 5).clamp(14, 56);
    let py = b.bottom() - 2;
    crate::widgets::viz(ui, R::new(x, py - 6 - eh, tw, eh), &st.viz, &w.style, c, st.viz.is_empty() || !m.playing());
    if m.length > 0.0 {
        let k = st.seek.unwrap_or((pos / m.length) as f32).clamp(0.0, 1.0);
        let to = (tw as f32 * k) as i32;
        ui.cv.fill(R::new(x, py, tw, 2), t.border);
        ui.cv.fill(R::new(x, py, to, 2), c);
        ui.cv.fill(R::new(x + to - 2, py - 2, 4, 6), t.ember);
        ui.zone(R::new(x, py - 6, tw, 12), Act::MediaSeek, Cur::Pointer);
    }
    let ly = &st.lyrics;
    let synced = ly.done && ly.synced && !ly.lines.is_empty() && ly.key == crate::lyrics::key(m);
    let area = R::new(x, b.y + 24, tw, py - 12 - eh - b.y - 24);
    let sh = ui.f.line(PX) + 4;
    let head = R::new(x, b.y, if ctl { tw - 94 } else { tw }, 18);
    if !synced {
        // текста с метками нет: сцену держит название
        ui.cv.text_in(ui.f, PX, head, if m.artist.is_empty() { &m.player } else { &m.artist }, t.text_dim);
        let (big, rows) = fit(ui, &m.title, tw, area.h);
        let lh = ui.f.line(big) + 2;
        let y = area.y + (area.h - rows.len() as i32 * lh).max(0) / 2;
        for (j, s) in rows.iter().enumerate() {
            ui.cv.text_in(ui.f, big, R::new(x, y + j as i32 * lh, tw, lh), s, t.text);
        }
        return;
    }
    let name = if m.artist.is_empty() { m.title.clone() } else { format!("{} — {}", m.artist, m.title) };
    ui.cv.text_in(ui.f, PX, head, &name, t.text_dim);
    let cur = ly.now(pos);
    let text = |i: usize| ly.lines.get(i).map(|l| l.text.as_str()).unwrap_or("");
    // соседние строки — если есть место; звучащая — по середине
    let around = area.h >= 3 * sh;
    let now = cur.map_or("", text);
    let (big, rows) = if now.is_empty() { (font::px(24), vec![]) } else { fit(ui, now, tw, area.h - if around { 2 * sh } else { 0 }) };
    let lh = ui.f.line(big) + 2;
    let ch = rows.len().max(1) as i32 * lh;
    // новая строка поднимается на место за пятую долю секунды
    let rise = match cur {
        Some(i) if st.set.anim() && !st.still => ((1.0 - (pos + 0.15 - ly.lines[i].at) / 0.2).clamp(0.0, 1.0) * sh as f64 / 2.0) as i32 / 2 * 2,
        _ => 0,
    };
    let y = area.y + (area.h - ch) / 2 + rise;
    ui.cv.push_clip(area);
    if let (true, Some(i)) = (around, cur.and_then(|i| i.checked_sub(1))) {
        ui.cv.text_in(ui.f, PX, R::new(x, y - sh, tw, sh), text(i), t.text_faint);
    }
    if around {
        ui.cv.text_in(ui.f, PX, R::new(x, y + ch, tw, sh), text(cur.map_or(0, |i| i + 1)), t.text_dim);
    }
    if let (false, Some(i)) = (rows.is_empty(), cur) {
        sweep(ui, big, &rows, R::new(x, y, tw, ch), lh, sung(ly, i, pos), (t.text_dim, t.ember));
    } else {
        // вступление или проигрыш
        ui.cv.icon("music", x, y + (lh - 14) / 2, 2, c);
    }
    ui.cv.pop_clip();
}

impl App {
    /// обложка сменилась (или не нашлась: `failed`), сцену поставили или убрали
    pub fn scene_sync(&mut self, failed: bool) {
        if !placed(&self.st) {
            self.st.scene = Scene::default();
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
        let from = Some(self.st.scene.accent(&self.st));
        let to = img.as_deref().and_then(tone);
        let old = self.st.scene.img.take();
        self.st.scene = Scene { img, old, from, to, at: Some(Instant::now()) };
        self.scene_dirty();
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
    fn line_lights_up_between_its_marks() {
        let (lines, synced) = crate::lyrics::parse("[00:10.00]one\n[00:14.00]two\n[01:00.00]three");
        let ly = crate::lyrics::Lyrics { lines, synced, ..Default::default() };
        assert_eq!(sung(&ly, 0, 9.0), 0.0);
        assert!((0.3..0.7).contains(&sung(&ly, 0, 11.6)));
        assert_eq!(sung(&ly, 0, 13.9), 1.0);
        // за строкой долгий проигрыш: она допета за секунды, а не за минуту
        assert_eq!(sung(&ly, 1, 21.5), 1.0);
        assert!(sung(&ly, 2, 61.0) < 1.0 && sung(&ly, 2, 99.0) == 1.0);
    }

    #[test]
    fn cover_tone_is_readable() {
        let img = |c: u32| Img { w: 64, h: 64, px: vec![0xff00_0000 | c; 64 * 64] };
        for c in [0x000000, 0x101010, 0x200004, 0xffffff, 0x3060c0] {
            let (r, g, b) = tone(&img(c)).expect("tone").rgbf();
            assert!(r.max(g).max(b) > 0.45, "{c:06x}");
        }
        assert!(at(&img(0x123456), 31, 31, 32).is_some_and(|c| c.0 == 0xff12_3456));
    }
}
