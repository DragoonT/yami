// Строка песни на экране: свой шрифт и кегль (настройки → музыка), подсветка по буквам в такт, проигрыш
// нотами, список строк, который плавно едет. Общее для всплывашки, карточки у бара и сцены.

use crate::app::State;
use crate::font::{self, Face, Fonts, PX};
use crate::gfx::{C, R};
use crate::lyrics::Lyrics;
use crate::ui::Ui;
use std::cell::RefCell;
use std::rc::Rc;

pub const ANIMS: &[(&str, &str)] = &[("sweep", "караоке"), ("type", "печатает"), ("beat", "в такт"), ("line", "строкой")];
pub const COLORS: &[(&str, &str)] = &[("bright", "яркий"), ("accent", "акцент"), ("text", "белый")];
pub const ALIGNS: &[(&str, &str)] = &[("left", "слева"), ("center", "по центру")];
/// кегли: сетка пиксельного шрифта, другие он рисует неровно
pub const SIZES: &[i32] = &[16, 24, 32];

/// открытый шрифт песен и его имя; пусто в настройках — шрифт шелла, второго нет в памяти
pub type Own = RefCell<Option<(String, Rc<RefCell<Fonts>>)>>;

/// нарисовать f шрифтом песен
fn with(ui: &mut Ui, st: &State, f: impl FnOnce(&mut Ui)) {
    let name = &st.set.music.lyr_font;
    if name.is_empty() {
        *st.lyr_fonts.borrow_mut() = None;
        return f(ui);
    }
    let own = {
        let mut o = st.lyr_fonts.borrow_mut();
        if o.as_ref().is_none_or(|x| x.0 != *name) {
            *o = Some((name.clone(), Rc::new(RefCell::new(Fonts::with(name)))));
        }
        o.as_ref().map(|x| x.1.clone())
    };
    let Some(own) = own else { return f(ui) };
    let mut own = own.borrow_mut();
    std::mem::swap(ui.f, &mut *own);
    f(ui);
    std::mem::swap(ui.f, &mut *own);
}

/// место в песне с поправкой из настроек
pub fn pos(st: &State) -> f64 {
    st.media.now_pos() + st.set.music.lyr_shift as f64 / 1000.0
}

/// текст песни кому-то нужен: окну музыки с текстом, всплывашке из бара, самому бару, сцене
pub fn wanted(st: &State) -> bool {
    let s = &st.set;
    (st.popup_is("media") && matches!(s.media_view.as_str(), "lyrics" | "both"))
        || (st.popup_is("peek") && s.music.hover_lyrics)
        || (s.music.bar_text == "lyrics" && s.on_bar("media"))
        || crate::scene::placed(st)
}

/// текст с метками именно этого трека
pub fn synced(st: &State) -> Option<&Lyrics> {
    let l = &st.lyrics;
    (l.done && l.synced && !l.lines.is_empty() && l.key == crate::lyrics::key(&st.media)).then_some(l)
}

/// доля строки i, которую уже спели: по меткам слов, а без них — ровно, чуть раньше следующей строки и
/// не дольше семи секунд (за ней бывает проигрыш)
pub fn sung(ly: &Lyrics, i: usize, pos: f64) -> f32 {
    let l = &ly.lines[i];
    let to = ly.lines.get(i + 1).map_or(l.at + 4.0, |l| l.at);
    let pos = pos + 0.15;
    if l.words.len() > 1 {
        let k = l.words.partition_point(|w| w.0 <= pos);
        if k == 0 {
            return 0.0;
        }
        let (a, b) = (l.words[k - 1], l.words.get(k).copied().unwrap_or((to, 1.0)));
        return a.1 + (b.1 - a.1) * ((pos - a.0) / (b.0 - a.0).max(0.05)).clamp(0.0, 1.0) as f32;
    }
    ((pos - l.at) / ((to - l.at) * 0.88).clamp(0.4, 7.0)).clamp(0.0, 1.0) as f32
}

fn lit(st: &State, t: &crate::theme::Theme) -> C {
    match st.set.music.lyr_color.as_str() {
        "accent" => t.red,
        "text" => t.text,
        _ => t.ember,
    }
}

fn x_of(ui: &mut Ui, st: &State, face: Face, s: &str, r: R) -> i32 {
    if st.set.music.lyr_align == "center" { r.x + ((r.w - ui.f.width(face, s)) / 2).max(0) } else { r.x }
}

/// ряды одной строки, спетые на долю k
fn sing(ui: &mut Ui, st: &State, face: Face, rows: &[String], r: R, lh: i32, k: f32) {
    let mid = st.set.music.lyr_align == "center";
    sing_at(ui, st, face, rows, r, lh, k, mid);
}

#[allow(clippy::too_many_arguments)]
fn sing_at(ui: &mut Ui, st: &State, face: Face, rows: &[String], r: R, lh: i32, k: f32, mid: bool) {
    let t = ui.t;
    let (dim, on) = (t.text_dim, lit(st, &t));
    let anim = if st.set.anim() { st.set.music.lyr_anim.as_str() } else { "line" };
    let mut left = (rows.iter().map(|s| ui.f.width(face, s)).sum::<i32>() as f32 * k) as i32;
    for (j, s) in rows.iter().enumerate() {
        let line = R::new(r.x, r.y + j as i32 * lh, r.w, lh);
        let x = if mid { line.x + ((line.w - ui.f.width(face, s)) / 2).max(0) } else { line.x };
        let whole = R::new(x, line.y, line.right() - x, lh);
        if matches!(anim, "line" | "beat") {
            let c = if anim == "beat" { on.lerp_rgb(t.text_hi, st.viz.f.beat * 0.7) } else { on };
            ui.cv.text_in(ui.f, face, whole, s, c);
            continue;
        }
        // граница спетого: целыми буквами
        let (mut w, mut cut) = (0, 0);
        for (i, c) in s.char_indices() {
            let to = i + c.len_utf8();
            let cw = ui.f.width(face, &s[i..to]);
            if w + cw / 2 >= left {
                break;
            }
            (w, cut) = (w + cw, to);
        }
        let all = ui.f.width(face, s);
        ui.cv.text_in(ui.f, face, whole, &s[..cut], on);
        if anim == "type" {
            // печатается: несказанного ещё нет, на его месте курсор
            if cut < s.len() && left >= 0 {
                let ch = ui.f.ascent(face).min(lh - 4);
                ui.cv.fill(R::new(x + w + 1, line.y + (lh - ch) / 2, (face.px as i32 / 8).max(2), ch), on.fade(0.4 + 0.6 * st.viz.f.beat));
            }
        } else {
            ui.cv.text_in(ui.f, face, R::new(x + w, line.y, line.right() - x - w, lh), &s[cut..], dim);
            // след звука под границей: короткая черта тянется за спетым
            if cut > 0 && cut < s.len() {
                let tail = w.min(18);
                ui.cv.fill(R::new(x + w - tail, line.y + lh - 2, tail, 2), on.fade(0.5));
            }
        }
        left -= all;
        if left <= 0 && anim == "type" {
            break;
        }
    }
}

/// звучащая строка в один ряд шрифтом шелла (бар): длинная едет за спетым
pub fn row(ui: &mut Ui, st: &State, r: R) {
    let Some(ly) = synced(st) else { return };
    let pos = pos(st);
    let cur = ly.now(pos);
    let Some(i) = cur.filter(|i| !ly.lines[*i].text.is_empty()) else { return rest(ui, st, r, gap(ly, cur, pos)) };
    let s = &ly.lines[i].text;
    let k = sung(ly, i, pos);
    let w = ui.f.width(PX, s);
    // спетое держится посередине
    let off = ((w as f32 * k) as i32 - r.w / 2).clamp(0, (w - r.w).max(0));
    let lh = ui.f.line(PX) + 2;
    ui.cv.push_clip(r);
    let line = R::new(r.x - off, r.y + (r.h - lh) / 2, w.max(r.w) + 4, lh);
    sing_at(ui, st, PX, std::slice::from_ref(s), line, lh, k, false);
    ui.cv.pop_clip();
}

/// образец для настроек: играть нечего — слова стоят на полпути
pub fn sample(ui: &mut Ui, st: &State, r: R) {
    let t = ui.t;
    with(ui, st, |ui| {
        let s = crate::i18n::tr("музыка громче, город тише").to_string();
        let (face, rows) = fit(ui.f, &s, r.w, r.h, st.set.music.lyr_size as u16);
        let lh = ui.f.line(face) + 2;
        let h = rows.len() as i32 * lh;
        ui.cv.fill(R::new(r.x, r.bottom(), r.w, 1), t.border);
        sing(ui, st, face, &rows, R::new(r.x, r.y + (r.h - h) / 2, r.w, h), lh, 0.55);
    });
}

/// проигрыш: три ноты загораются по очереди к следующей строке
fn rest(ui: &mut Ui, st: &State, r: R, k: f32) {
    let t = ui.t;
    let q = if r.h >= 24 { 2 } else { 1 };
    let step = q * 7 + 8;
    let x = if st.set.music.lyr_align == "center" { r.x + (r.w - step * 3 + 8) / 2 } else { r.x };
    for i in 0..3 {
        let on = k * 3.0 > i as f32;
        let up = if on && st.set.anim() { (st.viz.f.beat * 3.0) as i32 } else { 0 };
        ui.cv.icon("music", x + i * step, r.y + (r.h - q * 7) / 2 - up, q, if on { lit(st, &t) } else { t.text_faint });
    }
}

/// самый крупный шрифт, которым строка встаёт в место целиком; и самым мелким не встала — сколько влезет
pub fn fit(f: &mut Fonts, s: &str, w: i32, h: i32, max: u16) -> (Face, Vec<String>) {
    let mut out = (PX, vec![]);
    for px in [48, 32, 24, 16].into_iter().filter(|p| *p <= max.max(16)) {
        let face = font::px(px);
        let n = (h / (f.line(face) + 2)).max(1) as usize;
        out = (face, f.wrap(face, s, w, n + 1));
        if out.1.len() <= n && out.1.iter().all(|l| f.width(face, l) <= w) {
            return out;
        }
        out.1.truncate(n);
    }
    out
}

/// звучащая строка крупно в r, по высоте — посередине; around — соседние над и под ней
pub fn stage(ui: &mut Ui, st: &State, r: R, max: u16, around: bool) {
    let Some(ly) = synced(st) else { return };
    let t = ui.t;
    let pos = pos(st);
    let cur = ly.now(pos);
    with(ui, st, |ui| {
        let sh = ui.f.line(PX) + 4;
        let around = around && r.h >= 3 * sh;
        let text = |i: usize| ly.lines.get(i).map_or("", |l| l.text.as_str());
        let now = cur.map_or("", text);
        let (face, rows) = if now.is_empty() { (font::px(24), vec![]) } else { fit(ui.f, now, r.w, r.h - if around { 2 * sh } else { 0 }, max) };
        let lh = ui.f.line(face) + 2;
        let ch = rows.len().max(1) as i32 * lh;
        // новая строка поднимается на место за четверть секунды
        let rise = match cur {
            Some(i) if st.set.anim() && !st.still => ((1.0 - (pos + 0.15 - ly.lines[i].at) / 0.25).clamp(0.0, 1.0).powi(2) * sh as f64 * 0.6) as i32,
            _ => 0,
        };
        let y = r.y + (r.h - ch) / 2 + rise;
        ui.cv.push_clip(r);
        let side = |ui: &mut Ui, y: i32, s: &str, c: C| {
            let x = x_of(ui, st, PX, s, r);
            ui.cv.text_in(ui.f, PX, R::new(x, y, r.right() - x, sh), s, c);
        };
        if around {
            if let Some(i) = cur.and_then(|i| i.checked_sub(1)) {
                side(ui, y - sh, text(i), t.text_faint);
            }
            side(ui, y + ch, text(cur.map_or(0, |i| i + 1)), t.text_dim.fade(0.8));
        }
        match cur {
            Some(i) if !rows.is_empty() => sing(ui, st, face, &rows, R::new(r.x, y, r.w, ch), lh, sung(ly, i, pos)),
            _ => rest(ui, st, R::new(r.x, y, r.w, lh), gap(ly, cur, pos)),
        }
        ui.cv.pop_clip();
    });
}

/// сколько прошло от вступления или проигрыша
fn gap(ly: &Lyrics, cur: Option<usize>, pos: f64) -> f32 {
    let from = cur.map_or(0.0, |i| ly.lines[i].at);
    let to = ly.lines.get(cur.map_or(0, |i| i + 1)).map_or(from + 8.0, |l| l.at);
    ((pos - from) / (to - from).max(0.5)).clamp(0.0, 1.0) as f32
}

/// высота ряда списка
fn row_h(f: &Fonts, face: Face) -> i32 {
    f.line(face) + 6
}

/// весь текст: звучащая строка держится на трети высоты, список к ней плавно едет; простой текст
/// листается вместе с треком
pub fn list(ui: &mut Ui, st: &State, r: R) {
    let ly = &st.lyrics;
    let t = ui.t;
    let pos = pos(st);
    with(ui, st, |ui| {
        let face = font::px(st.set.music.lyr_size as u16);
        let lh = row_h(ui.f, face);
        // строки по ширине: (номер строки текста, ряды)
        let rows: Vec<(usize, Vec<String>)> = ly.lines.iter().enumerate().map(|(i, l)| (i, ui.f.wrap(face, &l.text, r.w - 8, 3))).collect();
        let total: i32 = rows.iter().map(|x| x.1.len() as i32 * lh).sum();
        let top = |n: usize| rows.iter().take(n).map(|x| x.1.len() as i32 * lh).sum::<i32>();
        let cur = ly.now(pos);
        let hold = |n: usize| (top(n) - r.h / 3).clamp(0, (total - r.h).max(0));
        let off = match cur {
            Some(c) => {
                let to = hold(c);
                let k = ((pos + 0.15 - ly.lines[c].at) / 0.4).clamp(0.0, 1.0) as f32;
                if k < 1.0 && c > 0 && st.set.anim() && !st.still {
                    let from = hold(c - 1);
                    ui.anim = true;
                    from + ((to - from) as f32 * (1.0 - (1.0 - k).powi(3))) as i32
                } else {
                    to
                }
            }
            None if ly.synced => 0,
            None => {
                let k = if st.media.length > 0.0 { (pos / st.media.length).clamp(0.0, 1.0) } else { 0.0 };
                ((total - r.h).max(0) as f64 * k) as i32
            }
        };
        ui.cv.push_clip(r);
        let mut y = r.y - off;
        for (i, parts) in &rows {
            let h = parts.len() as i32 * lh;
            if y + h > r.y && y < r.bottom() {
                let line = R::new(r.x + 4, y, r.w - 8, h);
                if cur == Some(*i) && ly.lines[*i].text.is_empty() {
                    rest(ui, st, line, gap(ly, cur, pos));
                } else if cur == Some(*i) {
                    sing(ui, st, face, parts, line, lh, sung(ly, *i, pos));
                } else {
                    // к краям списка строки гаснут
                    let edge = ((y + h / 2 - r.y).min(r.bottom() - y - h / 2) as f32 / (lh as f32 * 1.6)).clamp(0.25, 1.0);
                    let c = if cur.is_some_and(|c| *i < c) { t.text_faint } else { t.text_dim };
                    for (j, s) in parts.iter().enumerate() {
                        let x = x_of(ui, st, face, s, line);
                        ui.cv.text_in(ui.f, face, R::new(x, y + j as i32 * lh, line.right() - x, lh), s, c.fade(edge));
                    }
                }
            }
            y += h;
        }
        ui.cv.pop_clip();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_lights_up_between_its_marks() {
        let (lines, synced) = crate::lyrics::parse("[00:10.00]one\n[00:14.00]two\n[01:00.00]three");
        let ly = Lyrics { lines, synced, ..Default::default() };
        assert_eq!(sung(&ly, 0, 9.0), 0.0);
        assert!((0.3..0.7).contains(&sung(&ly, 0, 11.6)));
        assert_eq!(sung(&ly, 0, 13.9), 1.0);
        // за строкой долгий проигрыш: она допета за секунды, а не за минуту
        assert_eq!(sung(&ly, 1, 21.5), 1.0);
        assert!(sung(&ly, 2, 61.0) < 1.0 && sung(&ly, 2, 99.0) == 1.0);
        assert!(gap(&ly, None, 5.0) == 0.5 && gap(&ly, Some(2), 999.0) == 1.0);
    }

    #[test]
    fn word_marks_lead_the_light() {
        let (lines, synced) = crate::lyrics::parse("[00:10.00]<00:10.00>aaaa <00:18.00>bbbb\n[00:20.00]x");
        let ly = Lyrics { lines, synced, ..Default::default() };
        // половина времени прошла, а второе слово ещё не началось
        assert!(sung(&ly, 0, 15.0) < 0.5);
        assert!(sung(&ly, 0, 19.0) > 0.5);
        assert_eq!(sung(&ly, 0, 9.0), 0.0);
    }
}
