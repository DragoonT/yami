// Немедленный UI: каждый кадр рисуем заново и записываем зоны (прямоугольник → действие).
// Клик ищет верхнюю зону под курсором и выполняет её действие; наведение — просто
// «курсор внутри прямоугольника» в момент рисования, без анимаций, а значит без мерцания.

use crate::font::{self, Face, Fonts};
use crate::gfx::{BoxStyle, Canvas, C, R};
use crate::icons::Icons;
use crate::theme::{Theme, CLEAR};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cur {
    Default,
    Pointer,
    Grab,
    Text,
    /// угол окна: тянуть — размер
    Resize,
}

#[derive(Clone, Debug)]
pub struct Zone<A> {
    pub r: R,
    pub act: A,
    pub cur: Cur,
}

/// однострочное поле ввода. Выделение — от `anchor` до курсора (Shift со стрелками, Home, End, Ctrl+A,
/// мышь): ввод заменяет выделенное, стирание убирает его, Ctrl+C/X берут его (`selected`, `cut`)
#[derive(Default, Clone)]
pub struct Field {
    pub text: String,
    pub cur: usize,
    /// второй край выделения (в символах); None — выделения нет
    anchor: Option<usize>,
}

impl Drop for Field {
    fn drop(&mut self) {
        self.wipe();
    }
}

impl Field {
    pub fn set(&mut self, s: &str) {
        wipe(&mut self.text);
        self.text.push_str(s);
        self.cur = self.len();
        self.anchor = None;
    }
    fn len(&self) -> usize {
        self.text.chars().count()
    }
    /// выделить всё (пустое поле выделять нечего)
    pub fn select_all(&mut self) {
        self.cur = self.len();
        self.anchor = (!self.text.is_empty()).then_some(0);
    }
    /// выделение в символах: начало и конец, пустое — None
    pub fn sel(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.cur).then(|| (a.min(self.cur), a.max(self.cur)))
    }
    /// выделенный текст (для копирования)
    pub fn selected(&self) -> Option<&str> {
        let (a, b) = self.sel()?;
        Some(&self.text[self.byte(a)..self.byte(b)])
    }
    /// вырезать выделенное (Ctrl+X): текст уходит из поля и возвращается
    pub fn cut(&mut self) -> Option<String> {
        let s = self.selected()?.to_string();
        self.take_sel();
        Some(s)
    }
    /// убрать выделенный текст; true — было что убирать
    fn take_sel(&mut self) -> bool {
        let Some((a, b)) = self.sel() else {
            self.anchor = None;
            return false;
        };
        let (ba, bb) = (self.byte(a), self.byte(b));
        self.text.replace_range(ba..bb, "");
        self.cur = a;
        self.anchor = None;
        true
    }
    fn byte(&self, ci: usize) -> usize {
        self.text.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(self.text.len())
    }
    pub fn insert(&mut self, s: &str) {
        self.take_sel();
        let b = self.byte(self.cur);
        let add_bytes: usize = s.chars().filter(|c| !c.is_control()).map(char::len_utf8).sum();
        if add_bytes == 0 {
            return;
        }
        // при росте буфера затираем старую аллокацию, чтобы префиксы пароля не оставались в куче
        if self.text.len() + add_bytes > self.text.capacity() {
            let new_cap = (self.text.len() + add_bytes).max(self.text.capacity().saturating_mul(2)).max(64);
            let mut next = String::with_capacity(new_cap);
            next.push_str(&self.text[..b]);
            for c in s.chars().filter(|c| !c.is_control()) {
                next.push(c);
            }
            next.push_str(&self.text[b..]);
            wipe(&mut self.text);
            self.text = next;
        } else {
            let mut pos = b;
            for c in s.chars().filter(|c| !c.is_control()) {
                let mut buf = [0u8; 4];
                let enc = c.encode_utf8(&mut buf);
                self.text.insert_str(pos, enc);
                pos += enc.len();
            }
        }
        self.cur += s.chars().filter(|c| !c.is_control()).count();
    }
    pub fn backspace(&mut self, word: bool) {
        if self.take_sel() || self.cur == 0 {
            return;
        }
        let total = self.len();
        let cur = self.cur.min(total);
        if cur == 0 {
            self.cur = 0;
            return;
        }
        let mut from = cur - 1;
        if word {
            let b_cur = self.byte(cur);
            let before = &self.text[..b_cur];
            let mut it = before.chars().rev();
            let mut skipped = 0usize;
            while let Some(c) = it.next() {
                if c == ' ' {
                    skipped += 1;
                } else {
                    skipped += 1;
                    for c2 in it {
                        if c2 == ' ' {
                            break;
                        }
                        skipped += 1;
                    }
                    break;
                }
            }
            from = cur.saturating_sub(skipped);
        }
        let (a, b) = (self.byte(from), self.byte(cur));
        self.text.replace_range(a..b, "");
        self.cur = from;
    }
    pub fn delete(&mut self) {
        if self.take_sel() {
            return;
        }
        if self.cur < self.len() {
            let (a, b) = (self.byte(self.cur), self.byte(self.cur + 1));
            self.text.replace_range(a..b, "");
        }
    }
    /// курсор в позицию ci; extend — выделение тянется от прежнего места (Shift, мышь с зажатой кнопкой)
    pub fn place(&mut self, ci: usize, extend: bool) {
        let ci = ci.min(self.len());
        if extend {
            self.anchor.get_or_insert(self.cur);
        } else {
            self.anchor = None;
        }
        self.cur = ci;
    }
    pub fn left(&mut self) {
        // как в любом поле: стрелка снимает выделение и встаёт к его левому краю
        if let Some((a, _)) = self.sel() {
            self.place(a, false);
            return;
        }
        self.place(self.cur.saturating_sub(1), false);
    }
    pub fn right(&mut self) {
        if let Some((_, b)) = self.sel() {
            self.place(b, false);
            return;
        }
        self.place(self.cur + 1, false);
    }
    pub fn home(&mut self) {
        self.place(0, false);
    }
    pub fn end(&mut self) {
        self.place(self.len(), false);
    }
    /// Shift+стрелка, Shift+Home, Shift+End: выделение растёт от того места, где оно началось
    pub fn select_left(&mut self) {
        self.place(self.cur.saturating_sub(1), true);
    }
    pub fn select_right(&mut self) {
        self.place(self.cur + 1, true);
    }
    pub fn select_home(&mut self) {
        self.place(0, true);
    }
    pub fn select_end(&mut self) {
        self.place(self.len(), true);
    }
    /// слово под символом ci (двойной щелчок): буквы, цифры и всё, кроме пробела и разделителей пути
    pub fn select_word(&mut self, ci: usize) {
        let stop = |c: char| c.is_whitespace() || "/\\.,;:=".contains(c);
        let total = self.len();
        let ci = ci.min(total);
        let b_ci = self.byte(ci);
        let mut a = ci;
        for c in self.text[..b_ci].chars().rev() {
            if stop(c) {
                break;
            }
            a -= 1;
        }
        let mut b = ci;
        for c in self.text[b_ci..].chars() {
            if stop(c) {
                break;
            }
            b += 1;
        }
        if a == b {
            return;
        }
        self.anchor = Some(a);
        self.cur = b;
    }
    pub fn clear(&mut self) {
        self.text.clear();
        self.cur = 0;
        self.anchor = None;
    }

    /// стереть (пароль): байты затираются нулями, а не просто отпускаются
    pub fn wipe(&mut self) {
        wipe(&mut self.text);
        self.cur = 0;
        self.anchor = None;
    }

    /// сдвиг текста поля с внутренней шириной w: прокрутка держит курсор на виду (как его рисует field)
    pub fn shift(&self, fonts: &mut font::Fonts, face: font::Face, w: i32) -> i32 {
        let bw = fonts.width(face, &self.text[..self.byte(self.cur)]);
        (bw - (w - 10)).max(0)
    }

    /// какой символ под точкой x поля, текст которого начинается в x0 (с учётом прокрутки): ближайшая
    /// граница между буквами (O(n) без аллокаций)
    pub fn char_at(&self, fonts: &mut font::Fonts, face: font::Face, x0: i32, x: i32) -> usize {
        let mut prev = 0;
        let rel = x - x0;
        for (i, c) in self.text.chars().enumerate() {
            let w = prev + if c == '\n' { 0 } else { fonts.advance(face, c) };
            if rel < (prev + w) / 2 {
                return i;
            }
            prev = w;
        }
        self.len()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Primary,
    Danger,
    Ghost,
}

pub struct Ui<'a, 'b, A> {
    pub cv: Canvas<'b>,
    pub f: &'a mut Fonts,
    pub ic: &'a mut Icons,
    pub t: Theme,
    pub zones: Vec<Zone<A>>,
    pub ptr: Option<(f64, f64)>,
    pub down: bool,
    /// нужен ещё кадр (идёт анимация)
    pub anim: bool,
    /// мигание курсора ввода
    pub blink: bool,
    /// перевод надписей приложения (у каждого своя таблица)
    pub tr: fn(&str) -> &str,
}

/// действие зоны: каждое приложение со своим набором; `block` глушит клики по фону рамки
pub trait Action: Clone {
    fn block() -> Self;
}

impl<'a, 'b, A: Action> Ui<'a, 'b, A> {
    pub fn hover(&self, r: R) -> bool {
        let r = R::new(r.x + self.cv.ox, r.y + self.cv.oy, r.w, r.h);
        self.ptr.map(|(x, y)| r.contains(x, y)).unwrap_or(false)
    }
    /// зона щелчка; её часть за обрезкой холста не ловит ничего: строка, прокрученная под шапку
    /// списка, не перехватывает щелчки шапки
    pub fn zone(&mut self, r: R, act: A, cur: Cur) {
        self.cv.reach = self.cv.reach.max(r.y + r.h);
        let r = R::new(r.x + self.cv.ox, r.y + self.cv.oy, r.w, r.h).inter(&self.cv.clip_rect());
        if r.w > 0 && r.h > 0 {
            self.zones.push(Zone { r, act, cur });
        }
    }

    /// виджет записывает себя для поиска по настройкам (Canvas::labels), обычно ничего не делает
    pub fn note(&mut self, text: &str, hint: &str, r: R) {
        if let Some(l) = self.cv.labels.as_mut().filter(|_| !text.is_empty()) {
            l.push(crate::gfx::Label { text: text.into(), hint: hint.into(), r });
        }
    }

    pub fn text(&mut self, face: Face, x: i32, y: i32, s: &str, c: C) -> i32 {
        let s = (self.tr)(s);
        self.cv.text(self.f, face, x, y, s, c)
    }
    /// ширина цифр часов: своим шрифтом d или шрифтом шелла
    pub fn num_w(&mut self, d: Option<&mut crate::digits::Digits>, big: u16, s: &str) -> i32 {
        match d {
            Some(d) => d.width(big, s),
            None => self.w(font::px(big), s),
        }
    }
    /// цифры часов; y — верх строки шрифта шелла: свой шрифт встаёт на ту же базовую линию
    pub fn num(&mut self, d: Option<&mut crate::digits::Digits>, big: u16, (x, y): (i32, i32), s: &str, c: C) -> i32 {
        match d {
            Some(d) => {
                let base = y + self.f.ascent(font::px(big));
                self.cv.digits(d, big, (x, base), s, c)
            }
            None => self.text(font::px(big), x, y, s, c),
        }
    }
    pub fn text_in(&mut self, face: Face, r: R, s: &str, c: C) -> i32 {
        let s = (self.tr)(s);
        self.cv.text_in(self.f, face, r, s, c)
    }
    pub fn text_center(&mut self, face: Face, r: R, s: &str, c: C) -> i32 {
        let s = (self.tr)(s);
        self.cv.text_center(self.f, face, r, s, c)
    }
    pub fn text_right(&mut self, face: Face, r: R, s: &str, c: C) -> i32 {
        let s = (self.tr)(s);
        self.cv.text_right(self.f, face, r, s, c)
    }
    pub fn wrap(&mut self, face: Face, r: R, s: &str, c: C, lines: usize) -> i32 {
        let s = (self.tr)(s);
        self.cv.text_wrap(self.f, face, r, s, c, lines)
    }
    pub fn w(&mut self, face: Face, s: &str) -> i32 {
        let s = (self.tr)(s);
        self.f.width(face, s)
    }

    pub fn app_icon(&mut self, name: &str, x: i32, y: i32, size: i32, k: f32) {
        let r = R::new(x, y, size, size);
        // гладкий значок на экране с масштабом готовится сразу в его пикселях, а не растягивается
        let sharp = self.cv.hi() && self.cv.style.smooth && !self.ic.pixel();
        let n = if sharp { let p = self.cv.mr(r); p.w.max(p.h) } else { size };
        if let Some(img) = self.ic.app(name, n) {
            if sharp {
                self.cv.image_linear(&img, r, k);
            } else {
                self.cv.image(&img, x, y, k);
            }
        }
    }

    /// кнопка с фаской (px.rs Button): светлая грань сверху-слева, тёмная снизу-справа,
    /// жёсткая тень; при нажатии вдавливается на пиксель
    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, r: R, text: &str, icon: &str, tone: Tone, selected: bool, enabled: bool, act: A) -> bool {
        self.note(text, "", r);
        let t = self.t;
        let hov = enabled && self.hover(r);
        let down = hov && self.down;
        let h = if hov { 1.0 } else { 0.0 };
        let mut base = match tone {
            Tone::Primary => t.red,
            Tone::Danger => t.blood,
            Tone::Ghost => CLEAR,
            Tone::Plain => t.surface,
        };
        if selected {
            base = t.blood;
        }
        if !enabled {
            base = base.lerp(t.surface, 0.7);
        }
        let fill = if tone == Tone::Ghost && !selected {
            t.selection.alpha(0.6 * h)
        } else if tone == Tone::Primary && !selected {
            base.lerp(t.ember, h * 0.45)
        } else {
            base.lerp(t.surface_hi, h)
        };
        // на глубоком акценте (выбранное, «опасные») — контрастный цвет по WCAG
        let on_deep = crate::theme::contrast_fg(fill);
        let fg = if !enabled {
            t.text_faint
        } else if tone == Tone::Ghost && !selected {
            t.text_dim.lerp(t.text_hi, h)
        } else if tone == Tone::Plain && !selected {
            t.text
        } else if tone == Tone::Primary && !selected {
            t.on_accent
        } else {
            on_deep
        };
        let d = if down { 1 } else { 0 };
        if tone != Tone::Ghost || selected || hov {
            let solid = tone != Tone::Ghost || selected;
            let outline = if tone == Tone::Plain && !selected { t.border.lerp(t.red, h) } else { CLEAR };
            let st = BoxStyle::new(fill, outline).shadow(if solid { 2 } else { 0 }).bevel(solid).pressed(down);
            self.cv.pxbox(R::new(r.x + d, r.y + d, r.w, r.h), &st);
        }
        // содержимое по центру (переводим и меряем один раз)
        let face = font::PX;
        let label = if text.is_empty() { "" } else { (self.tr)(text) };
        let tw = if label.is_empty() { 0 } else { self.f.width(face, label) };
        // длинная надпись (другой язык) важнее значка: значок уступает ей место
        let iw = if icon.is_empty() || (tw > 0 && tw + 21 + 8 > r.w) { 0 } else { 14 };
        let gap = if tw > 0 && iw > 0 { 7 } else { 0 };
        let total = tw + iw + gap;
        let mut x = (r.x + (r.w - total) / 2).max(r.x + 4) + d;
        if iw > 0 {
            self.cv.icon(icon, x, r.y + (r.h - 14) / 2 + d, 2, fg);
            x += iw + gap;
        }
        if tw > 0 {
            let avail = r.right() - x - 4;
            self.cv.text_in_w(self.f, face, R::new(x, r.y + d, avail.max(0), r.h), label, tw, fg);
        }
        if enabled {
            self.zone(r, act, Cur::Pointer);
        }
        hov
    }

    /// маленькая кнопка-иконка без подложки
    pub fn ghost(&mut self, r: R, icon: &str, act: A) -> bool {
        self.button(r, "", icon, Tone::Ghost, false, true, act)
    }

    /// кнопка вкладки боковой панели: значок и подпись выровнены по левому краю в одну вертикаль
    pub fn tab_button(&mut self, r: R, text: &str, icon: &str, selected: bool, act: A) -> bool {
        let t = self.t;
        let hov = self.hover(r);
        let down = hov && self.down;
        let h = if hov { 1.0 } else { 0.0 };
        let fill = if selected {
            t.blood.lerp(t.surface_hi, h * 0.45)
        } else {
            t.selection.alpha(0.6 * h)
        };
        let on_deep = crate::theme::contrast_fg(fill);
        let fg = if selected { on_deep } else { t.text_dim.lerp(t.text_hi, h) };
        let ic = if selected { on_deep } else if hov { t.red } else { t.text_dim };
        let d = if down { 1 } else { 0 };
        if selected || hov {
            let st = BoxStyle::new(fill, CLEAR).shadow(if selected { 2 } else { 0 }).bevel(selected).pressed(down);
            self.cv.pxbox(R::new(r.x + d, r.y + d, r.w, r.h), &st);
        }
        let mut x = r.x + 10 + d;
        if !icon.is_empty() {
            self.cv.icon(icon, x, r.y + (r.h - 14) / 2 + d, 2, ic);
            x += 22;
        }
        let avail = (r.right() - x - 6).max(0);
        self.text_in(font::PX, R::new(x, r.y + d, avail, r.h), text, fg);
        self.zone(r, act, Cur::Pointer);
        hov
    }

    /// отступ подписи переключателя от его левого края: гладкий выключатель шире клетки
    pub fn toggle_text(&self) -> i32 {
        if self.cv.style.smooth {
            40
        } else {
            26
        }
    }

    /// верх и низ строчных букв (без хвостов) в строке `r`: ровнять по буквам, а не по высоте строки
    fn letters(&mut self, face: Face, r: R) -> (i32, i32) {
        let base = r.y + (r.h - self.f.line(face)) / 2 + self.f.ascent(face);
        // top — от базовой линии, вверх со знаком минус
        self.f.glyph(face, 'x').map_or((base - face.px as i32 / 2, base), |g| (base + g.top, base + g.top + g.h))
    }

    /// выключатель гладкого вида. Середина — точно на середине букв подписи, а с пояснением — обеих
    /// строк сразу; высота той же чётности, что и текст, чтобы не съезжать на полпикселя
    fn switch(&mut self, r: R, two: bool, on: bool, hov: bool) {
        let t = self.t;
        let (top, mut low) = self.letters(font::PX, R::new(r.x, r.y + 2, r.w, 20));
        if two {
            low = self.letters(font::PX, R::new(r.x, r.y + 22, r.w, 16)).1;
        }
        let h = 18 + (top + low).rem_euclid(2);
        let b = R::new(r.x, (top + low - h) / 2, 32, h);
        let knob = |d: i32| R::new(if on { b.right() - d - (h - d) / 2 } else { b.x + (h - d) / 2 }, b.y + (h - d) / 2, d, d);
        if on {
            let track = if hov { t.red.lerp_rgb(t.text_hi, 0.12) } else { t.red };
            // ручка светлая и в тёмной теме, и в светлой; на светлом акценте — контрастная
            let lum = crate::theme::luminance;
            let light = if lum(t.text_hi) > lum(t.bg) { t.text_hi } else { t.bg };
            let k = if (lum(light) + 0.05) / (lum(track) + 0.05) < 1.6 { t.on_accent } else { light };
            self.cv.rounded(b, h / 2, track);
            self.cv.rounded(knob(h - 4), (h - 4) / 2, k);
        } else {
            self.cv.rounded(b, h / 2, if hov { t.text_dim } else { t.border.lerp(t.text_dim, 0.45) });
            self.cv.rounded(b.inset(1), h / 2 - 1, t.surface);
            self.cv.rounded(knob(h - 8), (h - 8) / 2, if hov { t.text } else { t.text_dim });
        }
    }

    /// пиксельный флажок: квадрат с «лампочкой» внутри и подпись
    pub fn toggle(&mut self, r: R, text: &str, hint: &str, on: bool, act: A) {
        self.note(text, hint, r);
        let t = self.t;
        let hov = self.hover(r);
        if self.cv.style.smooth {
            self.switch(r, !hint.is_empty(), on, hov);
        } else {
            let b = R::new(r.x, r.y + 4, 16, 16);
            self.cv.pxbox(b, &BoxStyle::new(t.code_bg, if hov { t.red } else { t.border }));
            if on {
                self.cv.fill(R::new(b.x + 4, b.y + 4, 8, 8), t.ember);
            }
        }
        let tx = self.toggle_text();
        if !text.is_empty() {
            self.text_in(font::PX, R::new(r.x + tx, r.y + 2, r.w - tx, 20), text, if hov { t.text_hi } else { t.text });
        }
        if !hint.is_empty() {
            self.text_in(font::PX, R::new(r.x + tx, r.y + 22, r.w - tx, 16), hint, t.text_faint);
        }
        self.zone(r, act, Cur::Pointer);
    }

    /// ползунок из клеток: подпись, значение справа, шкала под ними
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, r: R, text: &str, v: f32, vtext: &str, segments: i32, act: A) {
        self.note(text, "", r);
        let t = self.t;
        let vw = self.w(font::PX, vtext).min(r.w * 2 / 3);
        let lw = (r.w - vw - 10).max(24);
        self.text_in(font::PX, R::new(r.x, r.y, lw, 20), text, t.text);
        self.text_right(font::PX, R::new(r.x + lw + 6, r.y, (r.w - lw - 6).max(0), 20), vtext, t.red);
        let g = R::new(r.x, r.y + 24, r.w, 12);
        let hov = self.hover(R::new(r.x, r.y + 18, r.w, 22));
        let (full, empty) = (if hov { t.ember } else { t.red }, if hov { t.surface_hi } else { t.surface.lerp(t.border, 0.3) });
        if self.cv.style.cells {
            self.cv.gauge(g, segments, v, full, empty, 2);
        } else {
            // дорожка и ручка: ручка не выходит за края, середина — на значении
            let k = 14;
            let at = g.x + ((g.w - k) as f32 * v.clamp(0.0, 1.0)).round() as i32;
            let track = R::new(g.x, g.cy() - 2, g.w, 4);
            self.cv.notched(track, 1, empty);
            self.cv.notched(R::new(g.x, track.y, at - g.x + k / 2, 4), 1, full);
            let knob = R::new(at, g.cy() - k / 2, k, k);
            self.cv.dot_mark(knob, full);
            self.cv.dot_mark(knob.inset(4), t.on_accent);
        }
        self.zone(R::new(r.x, r.y + 18, r.w, 22), act, Cur::Pointer);
    }

    /// поле ввода: тёмное, рамка, при фокусе — акцент, курсор-уголь
    pub fn field(&mut self, r: R, f: &Field, placeholder: &str, focused: bool, masked: bool, act: A) {
        let t = self.t;
        self.cv.pxbox(r, &BoxStyle::new(t.code_bg, if focused { t.red } else { t.border }));
        let inner = R::new(r.x + 10, r.y, r.w - 20, r.h);
        let face = font::PX;
        let mask_buf: String;
        let shown: &str = if masked {
            mask_buf = if self.cv.style.smooth { "•" } else { "■" }.repeat(f.text.chars().count());
            &mask_buf
        } else {
            &f.text
        };
        let char_byte = |s: &str, ci: usize| s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len());
        let b_cur = char_byte(shown, f.cur);
        // введённое — как есть, без перевода интерфейса (набранное «сон» не станет «sleep»)
        let bw = self.f.width(face, &shown[..b_cur]);
        // прокрутка: курсор всегда виден
        let shift = (bw - (inner.w - 10)).max(0);
        self.cv.push_clip(inner);
        if shown.is_empty() {
            // в фокусе подсказка начинается за курсором, иначе он закрывает её первую букву
            let off = if focused { 12 } else { 0 };
            self.text_in(face, R::new(inner.x + off, inner.y, inner.w - off, inner.h), placeholder, t.text_faint);
        } else {
            let y = inner.y + (inner.h - self.f.line(face)) / 2;
            self.cv.text(self.f, face, inner.x - shift, y, shown, t.text);
            if let Some((a, b)) = f.sel() {
                // выделение: подложка цвета выделения и светлые буквы поверх — только под выделенным
                let (ba, bb) = (char_byte(shown, a), char_byte(shown, b));
                let xa = self.f.width(face, &shown[..ba]);
                let mid = &shown[ba..bb];
                let xb = xa + self.f.width(face, mid);
                self.cv.fill(R::new(inner.x - shift + xa - 1, y - 1, xb - xa + 2, self.f.line(face) + 2), t.selection);
                self.cv.text(self.f, face, inner.x - shift + xa, y, mid, t.text_hi);
            }
        }
        if focused && self.blink {
            let lh = self.f.line(face);
            let w = if self.cv.style.smooth { 2 } else { 8 };
            self.cv.fill(R::new(inner.x - shift + bw, r.y + (r.h - lh) / 2, w, lh), t.ember);
        }
        self.cv.pop_clip();
        self.zone(r, act, Cur::Text);
    }

    /// поле пароля: то же поле, а справа — чем он сейчас набирается: раскладка (layout, «» — не
    /// показывать) и Caps Lock. Пароля не видно, и русская раскладка или Caps иначе не заметны:
    /// неверный ввод три раза подряд — и система запирает учётку. Нелатинские буквы в набранном —
    /// раскладка загорается предупреждением
    #[allow(clippy::too_many_arguments)]
    pub fn secret(&mut self, r: R, f: &Field, placeholder: &str, focused: bool, caps: bool, layout: &str, act: A) {
        let t = self.t;
        let odd = !f.text.is_ascii();
        let layout = if layout.is_empty() && odd { "а-я?" } else { layout };
        let mut chips: Vec<(&str, C)> = vec![];
        if !layout.is_empty() {
            chips.push((layout, if odd { t.warn } else { t.text_faint }));
        }
        if caps {
            chips.push(("CAPS", t.warn));
        }
        let widths: Vec<i32> = chips.iter().map(|(s, _)| self.f.width(font::PX, s) + 12).collect();
        let total: i32 = widths.iter().map(|w| w + 4).sum();
        self.field(r, f, placeholder, focused, true, act);
        // длинный пароль уходит под значки: их подложка — цвет самого поля
        if total > 0 && total < r.w / 2 {
            self.cv.fill(R::new(r.right() - total - 6, r.y + 2, total + 4, r.h - 4), t.code_bg);
            let mut x = r.right() - total - 2;
            for ((s, c), w) in chips.into_iter().zip(widths) {
                let b = R::new(x, r.cy() - 9, w, 18);
                self.cv.pxbox(b, &BoxStyle::new(c.alpha(0.12), c.alpha(0.7)));
                self.cv.text_center(self.f, font::PX, b, s, c);
                x += w + 4;
            }
        }
    }

    /// шапка панели: квадрат-маркер, заголовок, справа — кнопки
    pub fn header(&mut self, r: R, icon: &str, title: &str, sub: &str) {
        let t = self.t;
        self.cv.header(&t, r);
        let mut x = r.x + 10;
        if icon.is_empty() {
            self.cv.dot_mark(R::new(x, r.cy() - 3, 6, 6), t.red);
            x += 14;
        } else {
            self.cv.icon(icon, x, r.cy() - 7, 2, t.red);
            x += 22;
        }
        let title_w = (r.right() - x - 40).max(0);
        let w = self.text_in(font::PX, R::new(x, r.y, title_w, r.h - 1), title, t.text);
        if !sub.is_empty() {
            let sx = x + w + 8;
            let sw = (r.right() - sx - 40).max(0);
            if sw > 8 {
                self.text_in(font::PX, R::new(sx, r.y, sw, r.h - 1), sub, t.text_faint);
            }
        }
    }

    /// рамка окна шелла: стекло, контур, тень
    pub fn frame(&mut self, r: R, accent: bool) {
        let t = self.t;
        self.cv.pxbox(r, &BoxStyle::new(t.glass_bg(), if accent { t.red } else { t.border }).shadow(6));
        self.zone(r, A::block(), Cur::Default);
    }
}

/// затереть байты нулями так, что компилятор не выбросит запись: память дальше никто не читает,
/// и обычная запись (write_bytes) перед освобождением — «мёртвая», её вправе убрать оптимизатор
pub fn wipe_bytes(b: &mut [u8]) {
    for p in b.iter_mut() {
        // SAFETY: p — ссылка на живой байт среза
        unsafe { std::ptr::write_volatile(p, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// затереть строку нулями (включая хвост в capacity после Backspace/clear) и очистить
pub fn wipe(s: &mut String) {
    // SAFETY: длина Vec обнуляется до записи нулей, инвариант UTF-8 не нарушается
    let v = unsafe { s.as_mut_vec() };
    v.clear();
    for b in v.spare_capacity_mut() {
        // SAFETY: b указывает на выделенный буфер Vec в пределах capacity
        unsafe { std::ptr::write_volatile(b.as_mut_ptr(), 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// текст из буфера обмена для поля ввода: не дольше секунды и не больше 64 КБ — зависшая
/// программа-владелец буфера не должна замораживать окно
pub fn paste() -> Option<String> {
    use std::io::Read;
    let mut ch = std::process::Command::new("wl-paste").args(["-n", "-t", "text"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut out = ch.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = (&mut out).take(64 * 1024).read_to_end(&mut b);
        if let Err(e) = tx.send(b) {
            // приёмник уже ушёл по таймауту: затираем содержимое буфера обмена перед освобождением
            let mut v = e.0;
            wipe_bytes(&mut v);
        }
    });
    let r = rx.recv_timeout(std::time::Duration::from_secs(1)).ok();
    let _ = ch.kill();
    let _ = ch.wait();
    r.map(|mut b| {
        let mut cow = String::from_utf8_lossy(&b);
        let out = cow.replace(['\n', '\r'], " ");
        if let std::borrow::Cow::Owned(ref mut owned) = cow {
            wipe(owned);
        }
        wipe_bytes(&mut b);
        out
    })
}

#[cfg(test)]
mod tests {
    use super::{Canvas, Field, Fonts, Icons, R, font};

    #[derive(Clone)]
    struct Nothing;
    impl super::Action for Nothing {
        fn block() -> Self {
            Nothing
        }
    }

    fn f(s: &str) -> Field {
        let mut f = Field::default();
        f.set(s);
        f
    }

    /// выделение Shift-ом, Ctrl+A и словом; ввод и стирание заменяют выделенное; Ctrl+X забирает его
    #[test]
    fn selection() {
        let mut a = f("~/Видео/кот.mp4");
        assert_eq!(a.selected(), None);
        a.select_left();
        a.select_left();
        a.select_left();
        assert_eq!(a.selected(), Some("mp4"));
        a.insert("mkv");
        assert_eq!(a.text, "~/Видео/кот.mkv");
        a.select_all();
        assert_eq!(a.selected(), Some("~/Видео/кот.mkv"));
        a.left();
        assert_eq!((a.cur, a.selected()), (0, None));
        a.select_word(4);
        assert_eq!(a.selected(), Some("Видео"));
        assert_eq!(a.cut().as_deref(), Some("Видео"));
        assert_eq!(a.text, "~//кот.mkv");
        a.select_end();
        a.backspace(false);
        assert_eq!(a.text, "~/");
        // выделение тянется от места, где началось, в обе стороны
        let mut b = f("abcdef");
        b.place(3, false);
        b.select_right();
        b.select_home();
        assert_eq!(b.selected(), Some("abc"));
        b.right();
        assert_eq!((b.cur, b.selected()), (3, None));
        b.select_all();
        b.delete();
        assert_eq!(b.text, "");
        b.select_all();
        assert_eq!(b.sel(), None);
    }

    /// выключатель гладкого вида стоит ровно по буквам: по одной строке и по двум, при любом кегле
    #[test]
    fn the_switch_is_level_with_its_letters() {
        let _one = crate::style::test_lock();
        crate::style::set(crate::style::Style::PLAIN);
        let t = crate::theme::Theme::new(0xa8687f, 0.0, 0.8, 0.0, 0.5, false);
        let (mut f, mut ic) = (Fonts::new(), Icons::new("hicolor"));
        for two in [false, true] {
            for on in [false, true] {
                let (w, h) = (60, 44);
                let mut px = vec![0u32; (w * h) as usize];
                let r = R::new(2, 2, 50, 40);
                let (top, mut low);
                {
                    let mut ui: super::Ui<Nothing> = super::Ui { cv: Canvas::new(&mut px, w, h), f: &mut f, ic: &mut ic, t, zones: vec![], ptr: None, down: false, anim: false, blink: false, tr: |s| s };
                    (top, low) = ui.letters(font::PX, R::new(r.x, r.y + 2, r.w, 20));
                    if two {
                        low = ui.letters(font::PX, R::new(r.x, r.y + 22, r.w, 16)).1;
                    }
                    ui.switch(r, two, on, false);
                }
                let rows: Vec<i32> = (0..h).filter(|y| px[(y * w + 18) as usize] != 0).collect();
                let (a, b) = (rows[0], rows[rows.len() - 1] + 1);
                assert_eq!(a + b, top + low, "two {two} on {on}: switch {a}..{b}, letters {top}..{low}");
                assert!(a >= r.y && b <= r.bottom());
            }
        }
        crate::style::set(crate::style::Style::PIXEL);
    }

    #[test]
    fn wipe_zeros_spare_capacity() {
        let mut s = String::from("super-secret-password");
        let cap = s.capacity();
        s.truncate(5);
        super::wipe(&mut s);
        assert!(s.is_empty());
        // SAFETY: проверка через Vec::spare_capacity_mut (корректный provenance на 0..cap)
        let v = unsafe { s.as_mut_vec() };
        assert_eq!(v.spare_capacity_mut().len(), cap);
        assert!(v.spare_capacity_mut().iter().all(|b| unsafe { b.assume_init() } == 0));
    }
}
