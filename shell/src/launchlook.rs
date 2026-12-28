//! Лаунчер: быстрый поиск по программам, вид строк, ряд любимых и вкладка настроек «лаунчер»
use crate::config::Settings;
use crate::font::PX;
use crate::gfx::{BoxStyle, BAYER, R};
use crate::icons::App as DApp;
use crate::launcher::{Kind, STRIP};
use crate::niri::Win;
use crate::settings::{num_btn, opt_btn, title};
use crate::app::State;
use crate::ui::{Act, Cur, Tone, Ui};
use smithay_client_toolkit::seat::keyboard::KeyEvent;

const SIZES: &[(&str, &str)] = &[("small", "мелкие"), ("normal", "обычные"), ("large", "крупные")];
const PLACES: &[(&str, &str)] = &[("center", "по центру"), ("top", "сверху"), ("bottom", "снизу")];
const ORDERS: &[(&str, &str)] = &[("often", "частые выше"), ("name", "по имени")];
const PICKS: &[(&str, &str)] = &[("fade", "растворение"), ("box", "рамка"), ("line", "полоска")];
/// что ещё находит поиск: ключ в launcher_skip, подпись, действие переключателя
const SOURCES: &[(&str, &str, &str)] = &[
    ("windows", "открытые окна", "launcher_src_windows"),
    ("settings", "настройки yami", "launcher_src_settings"),
    ("calc", "счёт и единицы", "launcher_src_calc"),
    ("timer", "таймеры", "launcher_src_timer"),
    ("system", "сон, выход, снимок", "launcher_src_system"),
];
/// закреплённых и спрятанных: столько хватит любому, а чужой конфиг не раздует память
const MANY: usize = 256;

/// высота строки списка
pub fn row_h(size: &str) -> i32 {
    match size {
        "small" => 26,
        "large" => 44,
        _ => 30,
    }
}

/// клетка сетки: значок, ширина (не меньше), высота
pub fn tile(size: &str) -> (i32, i32, i32) {
    match size {
        "small" => (24, 110, 66),
        "large" => (48, 180, 98),
        _ => (32, 150, 82),
    }
}

/// выжимка из настроек: поиск и рисунок не лезут в них на каждую букву
#[derive(Clone)]
pub struct Look {
    pub row: i32,
    /// сколько любимых стоит рядом над списком
    pub top: usize,
    pub by_name: bool,
    pub grid: bool,
    pub pins: Vec<String>,
    pub hidden: Vec<String>,
    skip: Vec<String>,
}

impl Look {
    /// w — ширина окна: в узком любимых меньше, чем просили
    pub fn of(s: &Settings, w: i32) -> Look {
        Look {
            row: row_h(&s.launcher_size),
            top: s.launcher_top.clamp(0, ((w - 36) / 76).max(0)) as usize,
            by_name: s.launcher_order == "name",
            grid: s.launcher_grid,
            pins: s.launcher_pins.clone(),
            hidden: s.launcher_hidden.clone(),
            skip: s.launcher_skip.clone(),
        }
    }
    pub fn src(&self, k: &str) -> bool {
        !self.skip.iter().any(|x| x == k)
    }
}

impl Default for Look {
    fn default() -> Look {
        Look::of(&Settings::default(), crate::launcher::SIZE.0)
    }
}

/// строки программы строчными буквами, готовые к поиску
pub struct Low {
    name: String,
    id: String,
    generic: String,
    keywords: String,
    comment: String,
    /// первые буквы слов имени: «vsc» — Visual Studio Code
    initials: String,
}

pub fn lowered(apps: &[DApp]) -> Vec<Low> {
    apps.iter()
        .map(|a| {
            let name = a.name.to_lowercase();
            Low {
                initials: name.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect(),
                id: a.id.strip_suffix(".desktop").unwrap_or(&a.id).to_lowercase(),
                generic: a.generic.to_lowercase(),
                keywords: a.keywords.to_lowercase(),
                comment: a.comment.to_lowercase(),
                name,
            }
        })
        .collect()
}

impl Low {
    pub fn name(&self) -> &str {
        &self.name
    }
    /// насколько подходит: сначала имя, дальше — только если ещё может выйти больше
    pub fn score(&self, q: &str) -> f32 {
        let mut s = score_low(&self.name, q) as f32;
        if s < 75.0 && q.chars().nth(1).is_some() && self.initials.starts_with(q) {
            s = 75.0;
        }
        for (hay, k) in [(&self.id, 0.95), (&self.generic, 0.8), (&self.keywords, 0.6), (&self.comment, 0.3)] {
            if s < 140.0 * k {
                s = s.max(score_low(hay, q) as f32 * k);
            }
        }
        s
    }
}

/// обе строки уже строчными: целиком, начало, начало слова, внутри, буквы по порядку
pub fn score_low(hay: &str, q: &str) -> i32 {
    if q.is_empty() {
        return 1;
    }
    if let Some(i) = hay.find(q) {
        return match hay[..i].chars().last() {
            None if hay.len() == q.len() => 140,
            None => 100,
            Some(' ' | '-' | '_' | '.') => 80,
            _ => 60,
        };
    }
    let mut left = q.chars();
    let mut want = left.next();
    for ch in hay.chars() {
        if want == Some(ch) {
            want = left.next();
        }
    }
    if want.is_none() { 20 } else { 0 }
}

const LAT: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";
const CYR: &str = "йцукенгшщзхъфывапролджэячсмитьбюё"; // i18n-ok

/// то же, набранное в другой раскладке: «ашкуащч» ↔ «firefox»
pub fn swap_layout(q: &str) -> Option<String> {
    q.chars().nth(1)?;
    let (from, to) = if q.chars().any(|c| CYR.contains(c)) { (CYR, LAT) } else { (LAT, CYR) };
    let out: String = q.chars().map(|c| from.chars().position(|x| x == c).and_then(|i| to.chars().nth(i)).unwrap_or(c)).collect();
    (out != q).then_some(out)
}

/// Alt+1…9 — по месту клавиши: на AZERTY и в русской раскладке цифры те же
pub fn digit(e: &KeyEvent) -> Option<usize> {
    (2..=10).contains(&e.raw_code).then(|| e.raw_code as usize - 2)
}

/// окно этой программы
pub fn owns(a: &DApp, w: &Win) -> bool {
    let id = a.id.strip_suffix(".desktop").unwrap_or(&a.id);
    !w.app_id.is_empty() && (w.app_id.eq_ignore_ascii_case(id) || w.app_id.eq_ignore_ascii_case(&a.wm_class))
}

/// где в имени набранное: байты начала и конца
fn hit(name: &str, q: &str) -> Option<(usize, usize)> {
    let low: Vec<(usize, char)> = name.char_indices().map(|(i, c)| (i, c.to_lowercase().next().unwrap_or(c))).collect();
    let q: Vec<char> = q.chars().collect();
    if q.is_empty() || q.len() > low.len() {
        return None;
    }
    let at = low.windows(q.len()).position(|w| w.iter().zip(&q).all(|(a, b)| a.1 == *b))?;
    Some((low[at].0, low.get(at + q.len()).map_or(name.len(), |x| x.0)))
}

/// подложка строки: выбранная — по настройке, под курсором — тихая
pub fn backdrop(ui: &mut Ui, r: R, pick: &str, cur: bool, hov: bool) {
    let t = ui.t;
    if !cur {
        if hov {
            ui.cv.pxbox(r, &BoxStyle::new(t.surface_hi, t.border).bevel(false));
        }
        return;
    }
    let smooth = ui.cv.style.smooth;
    match pick {
        // растворение — точками 2×2 вправо; в гладком стиле точек нет, там рамка
        "fade" if !smooth => {
            let solid = r.w * 2 / 5 / 8 * 8;
            ui.cv.fill(R::new(r.x, r.y + 2, 2, r.h - 4), t.selection);
            ui.cv.fill(R::new(r.x + 2, r.y, solid - 2, r.h), t.selection);
            let cols = (r.w - solid) / 2;
            for cx in 0..cols {
                let fill = 16 - cx * 17 / cols.max(1);
                for cy in 0..r.h / 2 {
                    if (BAYER[(cy & 3) as usize][(cx & 3) as usize] as i32) < fill {
                        ui.cv.fill(R::new(r.x + solid + cx * 2, r.y + cy * 2, 2, 2), t.selection);
                    }
                }
            }
        }
        "line" => {}
        _ => ui.cv.pxbox(r, &BoxStyle::new(t.selection, t.red).bevel(true)),
    }
    // у скруглённой строки полоска во всю высоту торчала бы из углов: короткая чёрточка внутри
    let mark = if smooth { R::new(r.x + 3, r.cy() - 7, 3, 14) } else { R::new(r.x, r.y + 2, 2, r.h - 4) };
    ui.cv.dot_mark(mark, t.ember);
}

/// имя, где набранные буквы выделены; возвращает занятую ширину
pub fn name(ui: &mut Ui, r: R, s: &str, q: &str, cur: bool) -> i32 {
    let t = ui.t;
    let c = if cur { t.text_hi } else { t.text };
    let found = if q.is_empty() || ui.f.width(PX, s) > r.w { None } else { hit(s, q).or_else(|| swap_layout(q).and_then(|o| hit(s, &o))) };
    let Some((a, b)) = found else {
        return ui.cv.text_in(ui.f, PX, r, s, c);
    };
    let y = r.y + (r.h - ui.f.line(PX)) / 2;
    let mut x = r.x;
    for (part, c) in [(&s[..a], c), (&s[a..b], t.ember), (&s[b..], c)] {
        if !part.is_empty() {
            x += ui.cv.text(ui.f, PX, x, y, part, c);
        }
    }
    x - r.x
}

/// точки под открытой программой: по одной на окно, не больше трёх
fn dots(ui: &mut Ui, cx: i32, y: i32, n: usize) {
    let n = n.min(3) as i32;
    let c = ui.t.ember;
    for i in 0..n {
        ui.cv.dot_mark(R::new(cx - (n * 5 - 2) / 2 + i * 5, y, 3, 3), c);
    }
}

/// сколько окон у программы (0, если отметки выключены)
pub fn open_n(st: &State, a: &DApp) -> usize {
    if st.set.launcher_marks { st.niri.wins.iter().filter(|w| owns(a, w)).count() } else { 0 }
}

/// значок программы крупно, имя под ним, булавка и точки: ряд любимых и сетка
pub fn app_tile(ui: &mut Ui, st: &State, vi: usize, r: R, icon: i32) {
    let l = &st.launcher;
    let Some(it) = l.items.get(vi) else { return };
    let t = ui.t;
    let cur = vi == l.cur;
    if cur || ui.hover(r) {
        ui.cv.pxbox(r, &BoxStyle::new(if cur { t.selection } else { t.surface_hi }, if cur { t.red } else { t.border }).bevel(cur));
    }
    let top = r.y + (r.h - icon - 24) / 2;
    ui.app_icon(&it.icon, r.x + (r.w - icon) / 2, top, icon, 1.0);
    let s = ui.f.elide(PX, &it.name, r.w - 6);
    ui.cv.text_center(ui.f, PX, R::new(r.x + 3, top + icon + 4, r.w - 6, 20), &s, if cur { t.text_hi } else { t.text });
    if let Kind::App(a) = it.kind {
        if let Some(a) = st.apps.get(a) {
            if l.look.pins.contains(&a.id) {
                ui.cv.icon("pin", r.right() - 11, r.y + 4, 1, t.red);
            }
            dots(ui, r.x + r.w / 2, r.bottom() - 5, open_n(st, a));
        }
    }
    ui.zone(r, Act::LRun(vi), Cur::Pointer);
}

/// ряд любимых и черта под ним
pub fn strip(ui: &mut Ui, st: &State, list: R) {
    let l = &st.launcher;
    let cw = list.w / l.look.top.max(1) as i32;
    for i in 0..l.strip {
        app_tile(ui, st, i, R::new(list.x + i as i32 * cw + 2, list.y, cw - 4, STRIP - 8), 32);
    }
    let y = list.y + STRIP - 5;
    let c = ui.t.border;
    if ui.cv.style.smooth {
        ui.cv.fill(R::new(list.x, y, list.w, 1), c);
    } else {
        for i in 0..list.w / 4 {
            ui.cv.fill(R::new(list.x + i * 4, y, 2, 2), c);
        }
    }
}

/// строка программы или найденного: значок, имя, описание, отметки справа
pub fn end_marks(ui: &mut Ui, st: &State, vi: usize, r: R, shown: usize) -> i32 {
    let l = &st.launcher;
    let t = ui.t;
    let mut x = r.right() - 10;
    if st.set.launcher_nums && shown < 9 {
        let n = (shown + 1).to_string();
        let b = R::new(x - 16, r.cy() - 8, 16, 16);
        ui.cv.pxbox(b, &BoxStyle::new(t.surface, t.border));
        ui.cv.text_center(ui.f, PX, b, &n, t.text_dim);
        x -= 24;
    }
    if let Some(a) = l.items.get(vi).and_then(|it| if let Kind::App(a) = it.kind { st.apps.get(a) } else { None }) {
        if l.look.pins.contains(&a.id) {
            ui.cv.icon("pin", x - 14, r.cy() - 7, 2, t.red);
            x -= 22;
        }
        let n = open_n(st, a);
        if n > 0 {
            dots(ui, x - 8, r.cy() - 1, n);
            x -= 24;
        }
    }
    r.right() - x
}

/// пусто: крупный значок и слово
pub fn nothing(ui: &mut Ui, r: R, icon: &str, msg: &str) {
    let t = ui.t;
    let y = r.y + (r.h - 70).max(0) / 2;
    ui.cv.icon(icon, r.x + r.w / 2 - 21, y, 6, t.border);
    ui.text_center(PX, R::new(r.x, y + 50, r.w, 20), msg, t.text_faint);
}

pub fn sanitize(s: &mut Settings) {
    for (v, l) in [(&mut s.launcher_size, SIZES), (&mut s.launcher_place, PLACES), (&mut s.launcher_order, ORDERS), (&mut s.launcher_pick, PICKS)] {
        if !l.iter().any(|x| x.0 == v) {
            *v = l[usize::from(l[0].0 == "small")].0.into();
        }
    }
    s.launcher_top = s.launcher_top.clamp(0, 12);
    s.launcher_skip.retain(|k| SOURCES.iter().any(|x| x.0 == k));
    for v in [&mut s.launcher_skip, &mut s.launcher_pins, &mut s.launcher_hidden] {
        let mut seen = std::collections::HashSet::new();
        v.retain(|x| !x.is_empty() && x.len() < 256 && seen.insert(x.clone()));
        v.truncate(MANY);
    }
}

fn label<'a>(l: &'a [(&str, &'a str)], v: &str) -> &'a str {
    l.iter().find(|x| x.0 == v).map_or(l[0].1, |x| x.1)
}

impl crate::app::App {
    pub fn launcher_cycle(&mut self, k: &str) -> bool {
        let s = &mut self.st.set;
        let next = |l: &[(&str, &str)], v: &mut String| *v = l[l.iter().position(|x| x.0 == v).map_or(0, |i| (i + 1) % l.len())].0.into();
        match k {
            "launcher_size" => next(SIZES, &mut s.launcher_size),
            "launcher_place" => next(PLACES, &mut s.launcher_place),
            "launcher_order" => next(ORDERS, &mut s.launcher_order),
            "launcher_pick" => next(PICKS, &mut s.launcher_pick),
            "launcher_forget" => self.st.launcher.forget(),
            _ => {
                let Some(src) = k.strip_prefix("launcher_src_") else { return false };
                match s.launcher_skip.iter().position(|x| x == src) {
                    Some(i) => drop(s.launcher_skip.remove(i)),
                    None => s.launcher_skip.push(src.into()),
                }
                s.sanitize();
            }
        }
        self.settings_changed();
        true
    }
    /// вернуть спрятанную программу в список
    pub fn launcher_unhide(&mut self, i: usize) {
        if i < self.st.set.launcher_hidden.len() {
            self.st.set.launcher_hidden.remove(i);
            self.settings_changed();
        }
    }
}

/// три строки списка такими, какими их сделают настройки
fn preview(ui: &mut Ui, st: &State, r: R) {
    let s = &st.set;
    let t = ui.t;
    ui.cv.pxbox(r, &BoxStyle::new(t.bg, t.border));
    let h = row_h(&s.launcher_size);
    let icon = if h > 40 { 32 } else { 16 };
    ui.cv.push_clip(R::new(r.x + 2, r.y + 2, r.w - 4, r.h - 4));
    for (i, (n, sub, ic)) in [("Firefox", "Web Browser", "firefox"), ("Files", "yami-files", "system-file-manager"), ("Kitty", "Terminal", "kitty")].into_iter().enumerate() {
        let b = R::new(r.x + 8, r.y + 8 + i as i32 * h, r.w - 16, h - 2);
        backdrop(ui, b, &s.launcher_pick, i == 0, false);
        ui.app_icon(ic, b.x + 10, b.cy() - icon / 2, icon, 1.0);
        let q = if s.launcher_match { "fi" } else { "" };
        texts(ui, R::new(b.x + 20 + icon, b.y, b.w - icon - 60, b.h), n, if s.launcher_sub { sub } else { "" }, q, i == 0, true);
        if s.launcher_nums {
            ui.cv.text_right(ui.f, PX, R::new(b.right() - 30, b.y, 20, b.h), &(i + 1).to_string(), t.text_dim);
        }
    }
    ui.cv.pop_clip();
}

/// имя и описание: рядом, в крупной строке — друг под другом; raw — описание не переводить
pub fn texts(ui: &mut Ui, r: R, n: &str, sub: &str, q: &str, cur: bool, raw: bool) {
    let t = ui.t;
    let sc = if cur { t.text } else { t.text_faint };
    let sr = if r.h > 36 && !sub.is_empty() {
        name(ui, R::new(r.x, r.y + 2, r.w, r.h / 2 - 2), n, q, cur);
        R::new(r.x, r.y + r.h / 2, r.w, r.h / 2 - 3)
    } else {
        // длинное имя не съедает описание целиком
        let nw = if sub.is_empty() { r.w } else { r.w - 90 };
        let used = name(ui, R::new(r.x, r.y, nw, r.h), n, q, cur) + 10;
        R::new(r.x + used, r.y, r.w - used, r.h)
    };
    if sub.is_empty() || sr.w < 20 {
    } else if raw {
        ui.cv.text_in(ui.f, PX, sr, sub, sc);
    } else {
        ui.text_in(PX, sr, sub, sc);
    }
}

/// вкладка «лаунчер»
pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let (l, r) = (b.x, b.x + half + 20);
    let mut y = b.y;
    preview(ui, st, R::new(l, y, b.w, 3 * row_h(&s.launcher_size) + 14));
    y += 3 * row_h(&s.launcher_size) + 24;
    opt_btn(ui, R::new(l, y, half, 26), "строки", label(SIZES, &s.launcher_size), Act::SCycle("launcher_size"));
    opt_btn(ui, R::new(r, y, half, 26), "выделение", label(PICKS, &s.launcher_pick), Act::SCycle("launcher_pick"));
    y += 32;
    num_btn(ui, R::new(l, y, half, 26), "ширина окна", s.launcher_w, "launcher_w");
    num_btn(ui, R::new(r, y, half, 26), "сколько строк", s.launcher_rows, "launcher_rows");
    y += 32;
    opt_btn(ui, R::new(l, y, half, 26), "место", label(PLACES, &s.launcher_place), Act::SCycle("launcher_place"));
    num_btn(ui, R::new(r, y, half, 26), "любимых сверху", s.launcher_top, "launcher_top");
    y += 32;
    opt_btn(ui, R::new(l, y, half, 26), "порядок", label(ORDERS, &s.launcher_order), Act::SCycle("launcher_order"));
    ui.toggle(R::new(r, y, half, 26), "сетка значков", "", s.launcher_grid, Act::SBool("launcher_grid"));
    y += 38;
    for (i, (name, on, key)) in [
        ("описания программ", s.launcher_sub, "launcher_sub"),
        ("выделять набранное", s.launcher_match, "launcher_match"),
        ("точки у открытых", s.launcher_marks, "launcher_marks"),
        ("номера строк (Alt+1…9)", s.launcher_nums, "launcher_nums"),
        ("подсказка внизу", s.launcher_hint, "launcher_hint"),
        ("открытую — показать", s.launcher_focus, "launcher_focus"),
    ]
    .into_iter()
    .enumerate()
    {
        ui.toggle(R::new(if i % 2 == 0 { l } else { r }, y, half, 26), name, "", on, Act::SBool(key));
        y += if i % 2 == 1 { 32 } else { 0 };
    }
    y += 8;
    y = title(ui, b.x, y, b.w, "что ещё искать");
    for (i, (k, name, act)) in SOURCES.iter().enumerate() {
        ui.toggle(R::new(if i % 2 == 0 { l } else { r }, y, half, 26), name, "", !s.launcher_skip.iter().any(|x| x == k), Act::SCycle(act));
        y += if i % 2 == 1 { 32 } else { 0 };
    }
    y += 40;
    y = title(ui, b.x, y, b.w, "программы");
    ui.text_in(PX, R::new(l, y, b.w, 20), "Ctrl+P или правая кнопка — закрепить, Ctrl+H — спрятать", ui.t.text_faint);
    y += 28;
    if !s.launcher_hidden.is_empty() {
        ui.text_in(PX, R::new(l, y, b.w, 20), "спрятаны (щелчок вернёт):", ui.t.text_dim);
        y += 24;
        let mut x = l;
        for (i, id) in s.launcher_hidden.iter().enumerate() {
            let n = st.apps.iter().find(|a| a.id == *id).map_or(id.strip_suffix(".desktop").unwrap_or(id), |a| &a.name);
            let n = ui.f.elide(PX, n, half);
            let w = ui.f.width(PX, &n) + 34;
            if x > l && x + w > b.right() {
                (x, y) = (l, y + 30);
            }
            ui.button(R::new(x, y, w, 24), &n, "eye", Tone::Plain, false, true, Act::LShow(i));
            x += w + 8;
        }
        y += 34;
    }
    ui.button(R::new(l, y, half, 26), "забыть частые", "trash", Tone::Plain, false, !st.launcher.counts.is_empty(), Act::SCycle("launcher_forget"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> DApp {
        DApp { id: format!("{name}.desktop"), name: name.into(), ..Default::default() }
    }

    #[test]
    fn finds_by_initials_and_in_the_wrong_layout() {
        let l = lowered(&[app("Visual Studio Code"), app("Firefox")]);
        assert_eq!(l[0].score("vsc"), 75.0);
        assert_eq!(l[1].score("vsc"), 0.0);
        assert_eq!(swap_layout("ашкуащч").as_deref(), Some("firefox")); // i18n-ok
        assert_eq!(swap_layout("cyjd").as_deref(), Some("снов")); // i18n-ok
        assert_eq!(swap_layout("f"), None, "one letter says nothing");
        assert_eq!(swap_layout("12"), None);
    }

    #[test]
    fn typed_letters_are_found_in_any_script() {
        assert_eq!(hit("Firefox", "fox"), Some((4, 7)));
        assert_eq!(hit("Файлы", "ай"), Some((2, 6))); // i18n-ok
        assert_eq!(hit("Файлы", "zz"), None); // i18n-ok
        assert_eq!(hit("a", "abc"), None);
    }

    #[test]
    fn a_foreign_config_is_brought_to_order() {
        let mut s = Settings { launcher_size: "huge".into(), launcher_place: "moon".into(), launcher_top: 99, ..Settings::default() };
        s.launcher_pins = vec!["a".into(), "a".into(), String::new()];
        s.launcher_skip = vec!["calc".into(), "nope".into()];
        s.sanitize();
        assert_eq!((s.launcher_size.as_str(), s.launcher_place.as_str(), s.launcher_top), ("normal", "center", 12));
        assert_eq!((s.launcher_pins.len(), s.launcher_skip.len()), (1, 1));
    }
}
