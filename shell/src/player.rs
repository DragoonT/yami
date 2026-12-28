// Плеер: одно и то же в разных размерах — всплывашка музыки, маленькая всплывашка, что выпрыгивает из
// бара по наведению (`peek`), карточка звука, виджеты стола (карточка, постер, полоса) и модуль
// бара. Общие части: кнопки, полоса позиции, бегущая строка, тема в цветах обложки.

use crate::app::{App, SKind, State};
use crate::config::Widget;
use crate::font::{self, Face, PX};
use crate::gfx::{C, R};
use crate::theme::Theme;
use crate::ui::{Act, Cur, Tone, Ui};
use crate::{cover, songtext, viz};

pub const LAYOUTS: &[(&str, &str)] = &[("card", "карточка"), ("poster", "постер"), ("strip", "полоса")];

// ── общие части ─────────────────────────────────────────────────────────────

/// тема окна музыки: та же, но от тона обложки
pub fn theme(st: &State, t: Theme) -> Theme {
    let s = &st.set;
    if !s.music.tint || st.media.title.is_empty() || (st.scene.img.is_none() && st.scene.old.is_none()) {
        return t;
    }
    Theme::new(st.scene.accent(st).0 & 0xff_ffff, s.tint, s.glass, s.lift, s.inner, t.light)
}

/// назад · играть · дальше: 86 × 22
pub fn buttons(ui: &mut Ui, st: &State, x: i32, y: i32) {
    ui.button(R::new(x, y, 26, 22), "", "prev", Tone::Ghost, false, true, Act::MediaPrev);
    ui.button(R::new(x + 28, y, 30, 22), "", if st.media.playing() { "pause" } else { "play" }, Tone::Primary, false, true, Act::MediaPlay);
    ui.button(R::new(x + 60, y, 26, 22), "", "next", Tone::Ghost, false, true, Act::MediaNext);
}

/// то же крупно: 132 × 34
fn buttons_big(ui: &mut Ui, st: &State, x: i32, y: i32) {
    ui.button(R::new(x, y + 2, 38, 30), "", "prev", Tone::Plain, false, true, Act::MediaPrev);
    ui.button(R::new(x + 44, y, 44, 34), "", if st.media.playing() { "pause" } else { "play" }, Tone::Primary, false, true, Act::MediaPlay);
    ui.button(R::new(x + 94, y + 2, 38, 30), "", "next", Tone::Plain, false, true, Act::MediaNext);
}

/// место в треке 0..1: где играет или куда тянут
fn at(st: &State) -> f32 {
    let m = &st.media;
    st.seek.unwrap_or(if m.length > 0.0 { (m.now_pos() / m.length) as f32 } else { 0.0 }).clamp(0.0, 1.0)
}

/// полоса позиции: щёлкнуть или потянуть — перемотка. «Волна» — рисунок трека из его имени: у каждой
/// песни свой и всегда один
pub fn track(ui: &mut Ui, st: &State, r: R, c: C) {
    if st.media.length <= 0.0 || r.w < 24 {
        return;
    }
    let t = ui.t;
    let k = at(st);
    let zr = R::new(r.x, r.y - 3, r.w, r.h + 6);
    let hov = ui.hover(zr) || st.seek.is_some();
    let ramp = viz::ramp(st, &t, c);
    let x = (r.w as f32 * k) as i32;
    let rest = if hov { t.text_faint } else { t.border.lerp(t.text_faint, 0.35) };
    match st.set.music.seek.as_str() {
        "line" => {
            let y = r.cy();
            ui.cv.dot_mark(R::new(r.x, y - 1, r.w, 2), rest);
            ui.cv.dot_mark(R::new(r.x, y - 1, x, 2), ramp[1]);
        }
        "dots" => {
            for i in 0..r.w / 6 {
                let q = R::new(r.x + i * 6, r.cy() - 2, 4, 4);
                ui.cv.dot_mark(q, if i * 6 < x { ramp[(i * 6 * 3 / r.w.max(1)).clamp(0, 2) as usize] } else { rest });
            }
        }
        _ => {
            let seed = yami_px::fnv(yami_px::FNV0, st.media.title.as_bytes()) as i32;
            let h = |i: i32| cover::hash(i, seed);
            for i in 0..r.w / 3 {
                // крупная форма песни и мелкая рябь поверх
                let (a, f) = (i / 8, (i % 8) as f32 / 8.0);
                let v = (h(a) * (1.0 - f) + h(a + 1) * f) * 0.65 + h(i + 977) * 0.35;
                let hh = ((v * r.h as f32) as i32).clamp(2, r.h);
                let on = i * 3 < x;
                let col = if on { ramp[1].lerp_rgb(ramp[2], i as f32 * 3.0 / r.w as f32) } else { rest };
                ui.cv.dot_mark(R::new(r.x + i * 3, r.cy() - hh / 2, 2, hh), col);
            }
        }
    }
    // бегунок
    let kh = if hov { r.h + 4 } else { r.h };
    ui.cv.dot_mark(R::new((r.x + x - 1).clamp(r.x, r.right() - 3), r.cy() - kh / 2, 3, kh), t.text_hi);
    ui.zone(zr, Act::MediaSeek, Cur::Pointer);
}

/// где сейчас и сколько всего; w — на всю ширину
fn times(ui: &mut Ui, st: &State, r: R) {
    let m = &st.media;
    let now = st.seek.map_or(m.now_pos(), |f| f as f64 * m.length);
    let t = ui.t;
    ui.cv.text_in(ui.f, PX, r, &yami_px::clock(now), if st.seek.is_some() { t.ember } else { t.text_dim });
    ui.cv.text_right(ui.f, PX, r, &yami_px::clock(m.length), t.text_faint);
}

/// строка, которой мало места: едет, пока идёт звук (кадры и так рисуются), иначе — многоточие
pub fn run(ui: &mut Ui, st: &State, face: Face, r: R, s: &str, c: C) {
    let w = ui.f.width(face, s);
    if w <= r.w || !st.viz.on || !st.set.anim() || st.still {
        ui.cv.text_in(ui.f, face, r, s, c);
        return;
    }
    const GAP: i32 = 36;
    // стоит три секунды, потом круг
    let full = w + GAP;
    let off = ((st.media.now_pos() * 26.0) as i32 % (full + 78) - 78).max(0);
    let y = r.y + (r.h - ui.f.line(face)) / 2;
    ui.cv.push_clip(r);
    ui.cv.text(ui.f, face, r.x - off, y, s, c);
    ui.cv.text(ui.f, face, r.x - off + full, y, s, c);
    ui.cv.pop_clip();
}

fn who(st: &State) -> &str {
    if st.media.artist.is_empty() { &st.media.player } else { &st.media.artist }
}

fn silence(ui: &mut Ui, r: R) {
    let t = ui.t;
    ui.cv.icon("music", r.x + r.w / 2 - 14, r.y + 6, 4, t.border.lerp(t.red, 0.5));
    ui.text_center(PX, R::new(r.x, r.y + 42, r.w, 18), "тишина — ничего не играет", t.text_dim);
}

fn viz_on(st: &State) -> bool {
    st.set.media_viz != "off"
}

/// свет обложки от верха окна
pub fn light(ui: &mut Ui, st: &State, r: R, k: f32) {
    if st.set.music.glow && st.scene.img.is_some() {
        cover::glow(ui, st, r, k);
    }
}

// ── всплывашка музыки ───────────────────────────────────────────────────────

const W: i32 = 440;
const TOP: i32 = 32;
/// сторона обложки у видов
const ART: i32 = 136;
const ART_TEXT: i32 = 96;

/// высота строк текста песни: в виде «текст» и в виде «обложка и текст»
fn text_h(st: &State, tall: bool) -> i32 {
    // крупному кеглю — больше места
    let more = (st.set.music.lyr_size - 16) * 3;
    if tall { 264 + more } else { 190 + more }
}

pub fn size(st: &State) -> (i32, i32) {
    if st.media.title.is_empty() {
        return (W, TOP + 74 + 30);
    }
    let time = if st.media.length > 0.0 { 40 } else { 0 };
    let none = if crate::popups::lyrics_none(st) { 24 } else { 0 };
    let body = match crate::popups::media_view(st) {
        "lyrics" => 48 + 12 + text_h(st, true),
        "both" => ART_TEXT + 12 + text_h(st, false),
        "minimal" => 64 + 6 + none,
        _ => ART + 10 + if viz_on(st) { 86 } else { 0 } + none,
    };
    (W, TOP + body + time + 34)
}

/// шапка: плеер (несколько — переключатель), справа вид, другой текст и настройки
fn head(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let m = &st.media;
    ui.cv.icon("music", b.x, b.y + 3, 2, t.red);
    let mut x = b.right() - 24;
    ui.ghost(R::new(x, b.y - 2, 24, 22), "gear", Act::OpenTab("music"));
    let name = crate::widgets::name_of(crate::config::MEDIA_VIEWS, &st.set.media_view);
    let bw = ui.w(PX, name) + 20;
    x -= bw + 4;
    ui.button(R::new(x, b.y - 2, bw, 22), name, "", Tone::Ghost, false, true, Act::MediaView);
    if matches!(st.set.media_view.as_str(), "lyrics" | "both") && st.set.lyrics_net && !m.title.is_empty() {
        x -= 28;
        ui.button(R::new(x, b.y - 2, 24, 22), "", "reboot", Tone::Ghost, false, st.lyrics.done && !st.lyrics.busy, Act::LyrNext);
    }
    let nr = R::new(b.x + 22, b.y, x - b.x - 30, 20);
    let n = st.players.len();
    if n > 1 {
        // плееров несколько: имя — переключатель (ЛКМ — следующий, ПКМ — прошлый), «2/3» — который (#24)
        let k = st.players.iter().position(|p| p.inst == m.inst).map_or(1, |i| i + 1);
        let label = format!("{} {k}/{n}", m.player);
        let lw = (ui.w(PX, &label) + 16).min(nr.w);
        ui.button(R::new(nr.x - 6, b.y - 2, lw, 22), &label, "", Tone::Ghost, false, true, Act::MediaPlayer);
    } else if m.player.is_empty() {
        ui.text_in(PX, nr, "музыка", t.text);
    } else {
        ui.cv.text_in(ui.f, PX, nr, &m.player, t.text_dim);
    }
}

/// название (крупно, если влезает), исполнитель и альбом, если ему есть место
fn names(ui: &mut Ui, st: &State, r: R, big: bool) {
    let t = ui.t;
    let m = &st.media;
    let mut y = r.y;
    let large = font::px(24);
    if big && ui.f.width(large, &m.title) <= r.w {
        let lh = ui.f.line(large) + 2;
        ui.cv.text_in(ui.f, large, R::new(r.x, y, r.w, lh), &m.title, t.text_hi);
        y += lh + 2;
    } else {
        run(ui, st, PX, R::new(r.x, y, r.w, 20), &m.title, t.text_hi);
        y += 21;
    }
    run(ui, st, PX, R::new(r.x, y, r.w, 18), who(st), t.text_dim);
    y += 20;
    if big && y + 18 <= r.bottom() && !m.album.is_empty() && m.album != m.title {
        ui.cv.text_in(ui.f, PX, R::new(r.x, y, r.w, 18), &m.album, t.text_faint);
    }
}

pub fn popup(ui: &mut Ui, st: &State, fr: R, b: R) {
    let t = ui.t;
    let m = &st.media;
    if m.title.is_empty() {
        head(ui, st, b);
        silence(ui, R::new(b.x, b.y + TOP, b.w, 70));
        return;
    }
    light(ui, st, R::new(fr.x + 2, fr.y + 2, fr.w - 4, (fr.h * 3 / 5).min(230)), 1.0);
    head(ui, st, b);
    let style = st.set.music.cover.as_str();
    let mut y = b.y + TOP;
    let line = |ui: &mut Ui, y: &mut i32| {
        if m.length > 0.0 {
            track(ui, st, R::new(b.x, *y, b.w, 14), t.red);
            times(ui, st, R::new(b.x, *y + 18, b.w, 18));
            *y += 40;
        }
    };
    // обложка слева, справа имена и кнопки
    let top = |ui: &mut Ui, y: i32, side: i32| {
        let a = R::new(b.x, y, side, side);
        cover::pulse(ui, st, a, style == "disc");
        cover::draw(ui, st, a, style);
        ui.zone(a, Act::MediaPlay, Cur::Pointer);
        let x = a.right() + cover::extra(style, side) + 16;
        let big = side >= ART_TEXT;
        names(ui, st, R::new(x, y, b.right() - x, side - 40), big);
        if big {
            buttons_big(ui, st, x, a.bottom() - 34);
        } else {
            buttons(ui, st, x - 4, a.bottom() - 22);
        }
    };
    match crate::popups::media_view(st) {
        "lyrics" => {
            let a = R::new(b.x, y, 48, 48);
            cover::draw(ui, st, a, if style == "disc" || style == "vinyl" { "disc" } else { "sharp" });
            ui.zone(a, Act::MediaPlay, Cur::Pointer);
            names(ui, st, R::new(a.right() + 12, y + 4, b.w - 48 - 12 - 98, 44), false);
            buttons(ui, st, b.right() - 86, y + 13);
            y += 48 + 12;
            let h = text_h(st, true);
            if viz_on(st) {
                // под текстом — тихий визуализатор
                let was = ui.cv.opacity;
                ui.cv.opacity = was * 0.22;
                viz::draw(ui, st, R::new(fr.x + 2, y + h - 70, fr.w - 4, 66), &st.set.media_viz, t.red);
                ui.cv.opacity = was;
            }
            lyrics(ui, st, R::new(b.x, y, b.w, h - 8));
            y += h;
            line(ui, &mut y);
        }
        "both" => {
            top(ui, y, ART_TEXT);
            y += ART_TEXT + 12;
            line(ui, &mut y);
            lyrics(ui, st, R::new(b.x, y + 4, b.w, text_h(st, false) - 4));
        }
        "minimal" => {
            top(ui, y, 64);
            y += 64 + 6;
            line(ui, &mut y);
            nothing(ui, st, R::new(b.x, y, b.w, 20));
        }
        _ => {
            top(ui, y, ART);
            y += ART + 10;
            if viz_on(st) {
                viz::draw(ui, st, R::new(b.x, y, b.w, 80), &st.set.media_viz, t.red);
                y += 86;
            }
            line(ui, &mut y);
            nothing(ui, st, R::new(b.x, y, b.w, 20));
        }
    }
}

/// текст просили, а его нет: почему
fn nothing(ui: &mut Ui, st: &State, r: R) {
    if crate::popups::lyrics_none(st) {
        let l = &st.lyrics;
        let s = if l.instrumental { "без слов — только музыка" } else if l.failed { "служба текстов не ответила" } else { "текста не нашлось" };
        ui.text_in(PX, r, s, ui.t.text_faint);
    }
}

fn lyrics(ui: &mut Ui, st: &State, r: R) {
    if !st.lyrics.done || st.lyrics.busy {
        let t = ui.t;
        ui.text_in(PX, R::new(r.x, r.y, r.w, 20), "ищу текст…", t.text_faint);
        return;
    }
    songtext::list(ui, st, r);
}

// ── всплывашка по наведению ─────────────────────────────────────────────────

fn peek_line(st: &State) -> bool {
    st.set.music.hover_lyrics && songtext::synced(st).is_some()
}

pub fn peek_size(st: &State) -> (i32, i32) {
    let m = &st.set.music;
    let time = if st.media.length > 0.0 { 20 } else { 0 };
    let text = if peek_line(st) { 48 } else { 0 };
    let eq = |h: i32| if viz_on(st) { h } else { 0 };
    let (w, h) = match m.hover_view.as_str() {
        "cover" => (272, 234 + 8 + 42 + 28 + eq(40)),
        "viz" => (400, 44 + eq(108)),
        _ => (372, 92 + eq(54)),
    };
    (w, h + time + text + 34)
}

/// маленький плеер под модулем бара; щелчок мимо кнопок — большая всплывашка
pub fn peek(ui: &mut Ui, st: &State, fr: R, b: R) {
    let t = ui.t;
    let m = &st.set.music;
    ui.zone(fr, Act::Popup("media"), Cur::Pointer);
    light(ui, st, R::new(fr.x + 2, fr.y + 2, fr.w - 4, fr.h - 4), 0.9);
    let mut y = b.y + 2;
    let eq = |ui: &mut Ui, y: &mut i32, h: i32| {
        if viz_on(st) {
            viz::draw(ui, st, R::new(b.x, *y, b.w, h), &st.set.media_viz, t.red);
            *y += h;
        }
    };
    match m.hover_view.as_str() {
        "cover" => {
            let a = R::new(b.x, y, b.w, b.w);
            let style = if m.cover == "vinyl" { "disc" } else { &m.cover };
            cover::pulse(ui, st, a, style == "disc");
            cover::draw(ui, st, a, style);
            y += b.w + 8;
            names(ui, st, R::new(b.x, y, b.w, 40), false);
            y += 42;
            eq(ui, &mut y, 36);
            buttons(ui, st, b.x + (b.w - 86) / 2, y + if viz_on(st) { 4 } else { 0 });
            y += 28 + if viz_on(st) { 4 } else { 0 };
        }
        "viz" => {
            names(ui, st, R::new(b.x, y, b.w - 98, 40), false);
            buttons(ui, st, b.right() - 86, y + 8);
            y += 44;
            eq(ui, &mut y, 102);
            y += eq_gap(st);
        }
        _ => {
            let side = 84;
            let a = R::new(b.x, y, side, side);
            cover::pulse(ui, st, a, m.cover == "disc");
            cover::draw(ui, st, a, &m.cover);
            let x = a.right() + cover::extra(&m.cover, side) + 14;
            names(ui, st, R::new(x, y, b.right() - x, 40), false);
            buttons(ui, st, x, a.bottom() - 24);
            y += side + 8;
            eq(ui, &mut y, 48);
            y += eq_gap(st);
        }
    }
    if st.media.length > 0.0 {
        track(ui, st, R::new(b.x, y + 2, b.w, 12), t.red);
        y += 20;
    }
    if peek_line(st) {
        songtext::stage(ui, st, R::new(b.x, y + 4, b.w, 42), 16, false);
    }
}

fn eq_gap(st: &State) -> i32 {
    if viz_on(st) { 6 } else { 0 }
}

// ── виджеты стола и карточка звука ──────────────────────────────────────────

/// строка плеера: обложка, имена, кнопки, полоса и под ними визуализатор стилем style ("off" — без него)
pub fn card(ui: &mut Ui, st: &State, r: R, style: &str, art: &str, c: C, label: bool) {
    let t = ui.t;
    if st.media.title.is_empty() {
        silence(ui, R::new(r.x, r.y + (r.h - 66) / 2, r.w, 60));
        return;
    }
    // обложка — на всю высоту, но не больше трети ширины; низкой карточке визуализатор — под именами
    let side = r.h.min(r.w * 2 / 5);
    let a = R::new(r.x, r.y, side, side);
    cover::pulse(ui, st, a, art == "disc");
    cover::draw(ui, st, a, art);
    ui.zone(a, Act::MediaPlay, Cur::Pointer);
    let x = a.right() + cover::extra(art, side) + 14;
    let b = R::new(x, r.y, r.right() - x, r.h);
    if b.w < 60 {
        return;
    }
    run(ui, st, PX, R::new(b.x, b.y, b.w, 18), &st.media.title, t.text_hi);
    let mut y = b.y + 20;
    if label || !st.media.artist.is_empty() {
        run(ui, st, PX, R::new(b.x, y, b.w, 18), who(st), t.text_dim);
        y += 20;
    }
    y += 4;
    buttons(ui, st, b.x, y);
    if b.w > 170 {
        track(ui, st, R::new(b.x + 98, y + 5, b.w - 98, 12), c);
    }
    y += 28;
    if style != "off" && b.bottom() - y >= 10 {
        viz::draw(ui, st, R::new(b.x, y, b.w, b.bottom() - y), style, c);
    }
}

/// постер: обложка во всю ширину, поверх её низа — визуализатор, под ней имена
fn poster(ui: &mut Ui, st: &State, r: R, style: &str, art: &str, c: C) {
    let t = ui.t;
    if st.media.title.is_empty() {
        silence(ui, R::new(r.x, r.y + (r.h - 66) / 2, r.w, 60));
        return;
    }
    let foot = 42 + if st.media.length > 0.0 { 18 } else { 0 };
    let side = r.w.min(r.h - foot - 6).max(24);
    let a = R::new(r.x + (r.w - side) / 2, r.y, side, side);
    let art = if art == "vinyl" { "disc" } else { art };
    let over = ui.hover(r) && !st.editing;
    cover::pulse(ui, st, a, art == "disc");
    cover::draw(ui, st, a, art);
    ui.zone(a, Act::MediaPlay, Cur::Pointer);
    if art != "disc" {
        let h = side / 4;
        // тень снизу клетками Байера: столбики читаются и на светлой обложке
        for y in 0..h / 2 {
            for x in 0..side / 2 {
                if y * 32 / h > crate::gfx::BAYER[(y & 3) as usize][(x & 3) as usize] as i32 {
                    ui.cv.fill(R::new(a.x + x * 2, a.bottom() - h + y * 2, 2, 2), C(0xff00_0000).alpha(0.55));
                }
            }
        }
        viz::draw(ui, st, R::new(a.x + 4, a.bottom() - h + 4, side - 8, h - 8), style, c);
    }
    let mut y = a.bottom() + 6;
    run(ui, st, PX, R::new(r.x, y, r.w - if over { 94 } else { 0 }, 18), &st.media.title, t.text_hi);
    run(ui, st, PX, R::new(r.x, y + 18, r.w - if over { 94 } else { 0 }, 18), who(st), t.text_dim);
    if over {
        buttons(ui, st, r.right() - 86, y + 7);
    }
    y += 42;
    track(ui, st, R::new(r.x, y, r.w, 12), c);
}

/// полоса: всё в одну строку, визуализатор — фоном справа
fn strip(ui: &mut Ui, st: &State, r: R, style: &str, art: &str, c: C) {
    let t = ui.t;
    let art = if art == "vinyl" { "disc" } else { art };
    let a = R::new(r.x, r.y, r.h, r.h);
    if st.media.title.is_empty() {
        ui.cv.icon("music", r.x, r.cy() - 7, 2, t.text_faint);
        ui.text_in(PX, R::new(r.x + 24, r.y, r.w - 24, r.h), "тишина — ничего не играет", t.text_dim);
        return;
    }
    cover::draw(ui, st, a, art);
    ui.zone(a, Act::MediaPlay, Cur::Pointer);
    let x = a.right() + 12;
    let bx = r.right() - 86;
    let vw = ((bx - x) / 3).min(220);
    viz::draw(ui, st, R::new(bx - vw - 8, r.y + 2, vw, r.h - 4), style, c);
    let w = bx - vw - 20 - x;
    let mid = r.cy();
    run(ui, st, PX, R::new(x, mid - 19, w, 18), &st.media.title, t.text_hi);
    run(ui, st, PX, R::new(x, mid, w, 18), who(st), t.text_dim);
    buttons(ui, st, bx, mid - 11);
}

/// виджет музыки
pub fn widget(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let b = r.inset(if w.frame { 12 } else { 4 });
    let art = crate::scene::cover_of(st, w);
    if w.frame && w.plate_tone != "clear" && !st.media.title.is_empty() {
        light(ui, st, R::new(r.x + 2, r.y + 2, r.w - 4, r.h - 4), 0.7);
    }
    match w.layout.as_str() {
        "poster" => poster(ui, st, b, &w.style, art, c),
        "strip" => strip(ui, st, b, &w.style, art, c),
        _ => card(ui, st, b, &w.style, art, c, w.label),
    }
}

/// виджет-визуализатор: один звук во всё поле
pub fn viz_widget(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let mut b = r.inset(if w.frame { 10 } else { 2 });
    if w.label && !st.media.title.is_empty() && b.h > 60 {
        let m = &st.media;
        let s = if m.artist.is_empty() { m.title.clone() } else { format!("{} — {}", m.artist, m.title) };
        let dim = ui.t.text_dim;
        run(ui, st, PX, R::new(b.x, b.y, b.w, 18), &s, dim);
        b = R::new(b.x, b.y + 22, b.w, b.h - 22);
    }
    viz::draw(ui, st, b, &w.style, c);
}

// ── модуль бара ─────────────────────────────────────────────────────────────

/// модуль лежачего бара: обложка, столбики, название или строка песни, нить позиции; возвращает ширину
pub fn bar(ui: &mut Ui, st: &State, x: i32, h: i32, measure: bool) -> i32 {
    let me = &st.media;
    if me.title.is_empty() {
        return 0;
    }
    let m = &st.set.music;
    let eq = viz_on(st);
    let art = if m.bar_cover { 28 } else { 0 };
    let vw = if eq { 36 } else if m.bar_cover { 0 } else { 20 };
    let text = m.bar_text != "none";
    let w = if text { st.set.num("mus_bar_width").max(art + vw + 40) } else { (art + vw).max(24) - 4 };
    if measure {
        return w;
    }
    let was = ui.t;
    ui.t = theme(st, was);
    let t = ui.t;
    let r = R::new(x, 0, w, h - 1);
    let hov = ui.hover(r) || st.popup_is("media") || st.popup_is("peek");
    if hov {
        ui.cv.plate(R::new(x - 4, 3, w + 8, h - 7), t.surface_hi.alpha(0.6));
    }
    let mut tx = x;
    if m.bar_cover {
        let a = R::new(x, (h - 23) / 2, 22, 22);
        cover::draw(ui, st, a, if matches!(m.cover.as_str(), "vinyl" | "disc") { "disc" } else { "sharp" });
        tx += art;
    }
    if eq {
        viz::draw(ui, st, R::new(tx, (h - 19) / 2, 30, 18), &st.set.media_viz, t.red);
        tx += vw;
    } else if !m.bar_cover {
        ui.cv.icon("music", tx, h / 2 - 7, 2, if me.playing() { t.red } else { t.text_faint });
        tx += vw;
    }
    if text {
        let b = R::new(tx, 0, x + w - tx, h - if m.bar_seek { 4 } else { 1 });
        let c = if hov { t.text_hi } else { t.text_dim };
        if m.bar_text == "lyrics" && songtext::synced(st).is_some() {
            songtext::row(ui, st, b);
        } else {
            let label = if me.artist.is_empty() { me.title.clone() } else { format!("{} — {}", me.artist, me.title) };
            if m.bar_scroll {
                run(ui, st, PX, b, &label, c);
            } else {
                ui.cv.text_in(ui.f, PX, b, &label, c);
            }
        }
        if m.bar_seek && me.length > 0.0 {
            let y = h - 6;
            ui.cv.fill(R::new(b.x, y, b.w, 1), t.border);
            ui.cv.fill(R::new(b.x, y, (b.w as f32 * at(st)) as i32, 1), t.red);
        }
    }
    ui.zone(r, Act::Popup("media"), Cur::Pointer);
    ui.t = was;
    w
}

/// модуль стоячего бара шириной w: обложка и под ней столбики; возвращает высоту
pub fn bar_v(ui: &mut Ui, st: &State, (x, y): (i32, i32), w: i32, measure: bool) -> i32 {
    if st.media.title.is_empty() {
        return 0;
    }
    let (art, eq) = (st.set.music.bar_cover, viz_on(st));
    let h = if art { 22 } else { 0 } + if art && eq { 4 } else { 0 } + if eq || !art { 14 } else { 0 };
    if measure {
        return h;
    }
    let was = ui.t;
    ui.t = theme(st, was);
    let t = ui.t;
    let cx = x + w / 2;
    let mut ty = y;
    if art {
        cover::draw(ui, st, R::new(cx - 11, y, 22, 22), if matches!(st.set.music.cover.as_str(), "vinyl" | "disc") { "disc" } else { "sharp" });
        ty += 26;
    }
    if eq {
        viz::draw(ui, st, R::new(cx - 11, ty, 22, 14), &st.set.media_viz, t.red);
    } else if !art {
        ui.cv.icon("music", cx - 7, ty, 2, if st.media.playing() { t.red } else { t.text_faint });
    }
    ui.zone(R::new(x, y - 2, w, h + 4), Act::Popup("media"), Cur::Pointer);
    ui.t = was;
    h
}

// ── наведение ───────────────────────────────────────────────────────────────

/// сколько всплывашка ждёт курсор, ушедший с неё и с модуля, мс
const GRACE: u64 = 260;

impl App {
    /// курсор двинулся: он над модулем музыки в баре (true — открывать) или над самой всплывашкой
    pub fn peek_over(&mut self) {
        let open = self.st.popup_is("peek");
        if !open && !(self.st.set.music.hover && self.st.set.on_bar("media")) {
            return;
        }
        let on = self.peek_spot().is_some() || (open && self.ptr.is_some_and(|p| self.surf_kind(p.0) == Some(SKind::Popup)));
        if on == self.peek.0 {
            return;
        }
        // прежний отсчёт — недействителен
        self.peek = (on, self.peek.1.wrapping_add(1));
        // окно только что закрыли щелчком по модулю: пусть курсор сперва уйдёт с него
        let shut = on && self.peek_off.take().is_some_and(|t| t.elapsed().as_millis() < 400);
        if on == open || shut {
            return;
        }
        let gen = self.peek.1;
        let ms = if on { self.st.set.music.hover_ms.max(0) as u64 } else { GRACE };
        let t = calloop::timer::Timer::from_duration(std::time::Duration::from_millis(ms));
        let _ = self.handle.insert_source(t, move |_, _, app: &mut App| {
            if app.peek.1 == gen {
                app.peek_turn();
            }
            calloop::timer::TimeoutAction::Drop
        });
    }

    /// модуль музыки под курсором: монитор и место для всплывашки
    fn peek_spot(&self) -> Option<(String, (i32, i32))> {
        let (sid, x, y) = self.ptr?;
        if self.surf_kind(sid) != Some(SKind::Bar) {
            return None;
        }
        let z = self.zone_at(sid, x, y).filter(|z| z.act == Act::Popup("media"))?;
        let (out, ax, ay) = self.anchor(sid, z.r);
        Some((out, (ax, ay - z.r.h / 2)))
    }

    fn peek_turn(&mut self) {
        if !self.peek.0 {
            if self.st.popup_is("peek") {
                self.close_popup();
            }
            return;
        }
        let busy = self.st.popup.is_some() || self.st.menu.is_some() || self.st.modal.is_some() || self.st.locked || self.st.editing || self.press.is_some();
        if let Some((out, at)) = self.peek_spot().filter(|_| !busy && !self.st.media.title.is_empty()) {
            self.open_popup("peek", &out, at);
        }
    }

    /// другой из похожих текстов (кнопка в шапке)
    pub fn lyrics_next(&mut self) {
        let l = &mut self.st.lyrics;
        if l.busy || !l.done || self.st.media.title.is_empty() {
            return;
        }
        l.busy = true;
        let nth = if l.pick.1 == 0 { 0 } else { l.pick.0 + 1 };
        let how = crate::lyrics::How { net: true, level: self.st.set.music.lyr_match.clone(), nth: Some(nth) };
        crate::lyrics::fetch(&self.st.media, how, self.tx.clone());
        self.dirty(&SKind::Popup);
    }
}
