// Настройки → что нового: CHANGELOG выпусков, вшитый в шелл, — читать здесь, а не на сайте.
// Сверху версии, под ними счётчики «новое / иначе / исправлено» (они же фильтр), дальше записи:
// первая фраза ярко, остальное спокойным цветом, `код` и ссылки — акцентом. Длинная запись
// свёрнута до нескольких строк, щелчок раскрывает. Есть обновление — его список первым.
// Разбор и раскладка по строкам помнятся, пока не сменились язык, версия или ширина.

use crate::app::State;
use crate::font::{self, PX};
use crate::gfx::{BoxStyle, C, R};
use crate::ui::{Act, Cur, Ui};
use std::cell::RefCell;
use std::rc::Rc;

const EN: &str = include_str!("../../CHANGELOG.md");
const RU: &str = include_str!("../../CHANGELOG.ru.md");
/// строк у свёрнутой записи
const SHORT: usize = 4;
const LINE: i32 = 19;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    New,
    Changed,
    Fixed,
}

impl Kind {
    const ALL: [(Kind, &'static str, &'static str); 3] = [(Kind::New, "новое", "plus"), (Kind::Changed, "иначе", "rotate"), (Kind::Fixed, "исправлено", "check")];

    fn color(self, ui: &Ui) -> C {
        match self {
            Kind::New => ui.t.red,
            Kind::Changed => ui.t.text_dim,
            Kind::Fixed => ui.t.ok,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Lead,
    Body,
    Code,
}

struct Item {
    kind: Kind,
    /// слова с тоном: переносятся по одному
    words: Vec<(Tone, String)>,
}

pub struct Version {
    pub name: String,
    items: Vec<Item>,
}

/// раскладка открытой версии: строки записей под ширину
#[derive(Default)]
struct Laid {
    key: (usize, i32, &'static str),
    lines: Vec<Vec<(Tone, i32, String)>>,
}

/// разобранный список: язык и версии
type Log = RefCell<Option<(&'static str, Rc<Vec<Version>>)>>;

/// состояние вкладки
#[derive(Default)]
pub struct News {
    /// открытая версия (номер в списке) и фильтр
    pub at: usize,
    pub only: Option<Kind>,
    pub open: std::collections::HashSet<usize>,
    log: Log,
    laid: RefCell<Laid>,
}

impl News {
    /// вкладка закрыта — разобранное не держим
    pub fn free(&mut self) {
        *self = News { at: self.at, ..Default::default() };
    }
}

/// **жирное** и `код` → слова с тоном; ссылки — своим текстом
fn words(line: &str) -> Vec<(Tone, String)> {
    let mut out: Vec<(Tone, String)> = vec![];
    let (mut bold, mut code) = (false, false);
    // начало без жирного: ярко — до первой точки, двоеточия или скобки
    let lead_end = if line.starts_with("**") { 0 } else { line.find([':', ';', '(']).or_else(|| line.find(". ")).unwrap_or(line.len()).min(line.len()) };
    let mut cur = String::new();
    let mut tone = Tone::Body;
    let push = |cur: &mut String, tone: Tone, out: &mut Vec<(Tone, String)>| {
        if !cur.is_empty() {
            out.push((tone, std::mem::take(cur)));
        }
    };
    let mut it = line.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let want = if code { Tone::Code } else if bold || i < lead_end { Tone::Lead } else { Tone::Body };
        match c {
            '*' if !code && it.peek().is_some_and(|x| x.1 == '*') => {
                it.next();
                bold = !bold;
            }
            '`' => code = !code,
            '[' if !code && line[i..].contains("](") => {}
            ']' if !code && it.peek().is_some_and(|x| x.1 == '(') => {
                // адрес ссылки читателю не нужен
                for (_, c) in it.by_ref() {
                    if c == ')' {
                        break;
                    }
                }
            }
            ' ' => {
                // пробел — конец слова; слово из кусков разного тона остаётся слитным
                push(&mut cur, tone, &mut out);
                out.push((want, " ".into()));
            }
            c => {
                if want != tone {
                    push(&mut cur, tone, &mut out);
                }
                tone = want;
                cur.push(c);
            }
        }
    }
    push(&mut cur, tone, &mut out);
    out
}

/// к чему отнести запись: по подразделу (### Added…), иначе по первым словам
fn kind_of(head: Option<Kind>, line: &str) -> Kind {
    if let Some(k) = head {
        return k;
    }
    let low = line.trim_start_matches('*').to_lowercase();
    if ["fix", "исправ", "больше не", "no longer", "починен"].iter().any(|w| low.starts_with(w)) { // i18n-ok
        Kind::Fixed
    } else if line.starts_with("**") {
        Kind::New
    } else {
        Kind::Changed
    }
}

fn head_kind(h: &str) -> Option<Kind> {
    match h.trim() {
        "New" | "Added" | "Новое" | "Добавлено" => Some(Kind::New), // i18n-ok
        "Changed" | "Иначе" | "Изменено" => Some(Kind::Changed),     // i18n-ok
        "Fixed" | "Исправлено" => Some(Kind::Fixed),                 // i18n-ok
        _ => None,
    }
}

fn parse(log: &str) -> Vec<Version> {
    let mut out: Vec<Version> = vec![];
    let mut head = None;
    for l in log.lines() {
        if let Some(v) = l.strip_prefix("## ") {
            out.push(Version { name: v.trim().into(), items: vec![] });
            head = None;
        } else if let Some(h) = l.strip_prefix("### ") {
            head = head_kind(h);
        } else if let (Some(v), Some(text)) = (out.last_mut(), l.strip_prefix("- ")) {
            v.items.push(Item { kind: kind_of(head, text), words: words(text) });
        } else if let (Some(i), true) = (out.last_mut().and_then(|v| v.items.last_mut()), l.starts_with("  ")) {
            // продолжение записи на следующей строке
            i.words.push((Tone::Body, " ".into()));
            i.words.extend(words(l.trim()).into_iter().map(|(t, w)| (if t == Tone::Lead && !l.contains("**") { Tone::Body } else { t }, w)));
        }
    }
    out.retain(|v| !v.items.is_empty());
    out
}

/// слова → строки шириной до w; кусок шире строки остаётся один (обрежет холст)
fn layout(f: &mut font::Fonts, words: &[(Tone, String)], w: i32) -> Vec<Vec<(Tone, i32, String)>> {
    let mut lines: Vec<Vec<(Tone, i32, String)>> = vec![vec![]];
    let mut x = 0;
    let mut i = 0;
    while i < words.len() {
        if words[i].1 == " " {
            let sw = f.width(PX, " ");
            if x > 0 {
                x += sw.max(4);
            }
            i += 1;
            continue;
        }
        // всё до пробела переносится вместе: «`ключ`,» не рвётся перед запятой
        let end = words[i..].iter().position(|p| p.1 == " ").map_or(words.len(), |n| i + n);
        let ws: Vec<i32> = words[i..end].iter().map(|p| f.width(PX, &p.1)).collect();
        let sum: i32 = ws.iter().sum();
        if x > 0 && x + sum > w {
            lines.push(vec![]);
            x = 0;
        }
        for (p, pw) in words[i..end].iter().zip(ws) {
            if let Some(l) = lines.last_mut() {
                // соседние слова одного тона — одним куском: меньше вызовов рисования
                match l.last_mut() {
                    Some(last) if last.0 == p.0 && p.0 != Tone::Code && x > 0 && !last.2.is_empty() && last.1 + f.width(PX, &last.2) < x => {
                        last.2.push(' ');
                        last.2.push_str(&p.1);
                        x = last.1 + f.width(PX, &last.2);
                        continue;
                    }
                    _ => l.push((p.0, x, p.1.clone())),
                }
            }
            x += pw;
        }
        i = end;
    }
    lines.retain(|l| !l.is_empty());
    lines
}

fn log(st: &State) -> Rc<Vec<Version>> {
    let ru = if crate::i18n::translated() { "en" } else { "ru" };
    if let Some(l) = st.news.log.borrow().as_ref().filter(|l| l.0 == ru) {
        return l.1.clone();
    }
    let l = Rc::new(parse(if ru == "ru" { RU } else { EN }));
    *st.news.log.borrow_mut() = Some((ru, l.clone()));
    l
}

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let nw = &st.news;
    let log = log(st);
    // предложенный выпуск: его список пришёл вместе с проверкой, во вшитом файле его ещё нет
    let fresh = st.upd.info.as_ref().filter(|i| i.available && i.err.is_empty() && !i.notes().is_empty());
    let extra = usize::from(fresh.is_some());
    let at = nw.at.min(log.len() + extra - 1);
    let mut y = b.y;
    // версии фишками, рядами
    let mut x = b.x;
    let n = log.len() + extra;
    for i in 0..n {
        let (name, new) = match (i, fresh) {
            (0, Some(f)) => (f.latest.clone(), true),
            _ => {
                let v = &log[i - extra].name;
                (if v.starts_with(|c: char| c.is_ascii_digit()) { v.clone() } else { crate::i18n::tr("ещё не вышло").to_string() }, false)
            }
        };
        let w = ui.f.width(PX, &name) + if new { 38 } else { 20 };
        if x + w > b.right() && x > b.x {
            x = b.x;
            y += 28;
        }
        let r = R::new(x, y, w, 24);
        let on = i == at;
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if on { t.blood } else if hov { t.surface_hi } else { t.surface }, if on || hov || new { t.red } else { t.border }).bevel(true));
        let c = if on { crate::theme::contrast_fg(t.blood) } else if hov { t.text_hi } else { t.text_dim };
        if new {
            ui.cv.icon("download", r.x + 8, r.cy() - 7, 2, if on { c } else { t.red });
        }
        ui.cv.text_in(ui.f, PX, R::new(r.x + if new { 28 } else { 10 }, r.y, w, r.h), &name, c);
        ui.zone(r, Act::News(NewsAct::Version(i)), Cur::Pointer);
        x += w + 6;
    }
    y += 38;
    if let (0, Some(f)) = (at, fresh) {
        return offered(ui, b, y, f);
    }
    let v = &log[at - extra];
    // название выпуска и счётчики-фильтры
    let face = font::px(24);
    let name = if v.name.starts_with(|c: char| c.is_ascii_digit()) { format!("yami {}", v.name) } else { crate::i18n::tr("готовится").to_string() };
    ui.cv.text(ui.f, face, b.x, y, &name, t.text_hi);
    let mut fx = b.right();
    for (k, label, icon) in Kind::ALL.iter().rev() {
        let n = v.items.iter().filter(|i| i.kind == *k).count();
        if n == 0 {
            continue;
        }
        let label = format!("{} {n}", crate::i18n::tr(label));
        let w = ui.f.width(PX, &label) + 34;
        fx -= w;
        let r = R::new(fx, y + 2, w, 24);
        let on = nw.only == Some(*k);
        let hov = ui.hover(r);
        if on || hov {
            ui.cv.pxbox(r, &BoxStyle::new(t.selection.alpha(if on { 0.7 } else { 0.35 }), if on { t.red } else { t.border }));
        }
        let c = k.color(ui);
        ui.cv.icon(icon, r.x + 8, r.cy() - 7, 2, c);
        ui.cv.text_in(ui.f, PX, R::new(r.x + 26, r.y, w, r.h), &label, if on { t.text_hi } else { t.text_dim });
        ui.zone(r, Act::News(NewsAct::Only(*k)), Cur::Pointer);
        fx -= 6;
    }
    y += 38;
    ui.cv.fill(R::new(b.x, y, b.w, 1), t.border);
    y += 10;
    // раскладка по строкам — раз на версию, ширину и шрифт
    let tw = b.w - 34;
    let key = (at, tw, crate::i18n::code());
    if nw.laid.borrow().key != key || nw.laid.borrow().lines.is_empty() {
        let lines = v.items.iter().map(|i| layout(ui.f, &i.words, tw)).collect::<Vec<_>>();
        // строки записей подряд: пустая — граница
        let mut flat = vec![];
        for l in lines {
            flat.extend(l);
            flat.push(vec![]);
        }
        *nw.laid.borrow_mut() = Laid { key, lines: flat };
    }
    let laid = nw.laid.borrow();
    let clip = ui.cv.clip_rect();
    for (i, (item, lines)) in v.items.iter().zip(laid.lines.split(|l| l.is_empty())).enumerate() {
        if nw.only.is_some_and(|k| k != item.kind) {
            continue;
        }
        let open = nw.open.contains(&i) || lines.len() <= SHORT + 1;
        let shown = if open { lines.len() } else { SHORT };
        let h = shown as i32 * LINE + if lines.len() > SHORT + 1 { LINE } else { 0 } + 12;
        let r = R::new(b.x, y, b.w, h);
        // за краем окна только высота
        if y + ui.cv.oy < clip.bottom() && y + h + ui.cv.oy > clip.y {
            let hov = lines.len() > SHORT + 1 && ui.hover(r);
            if hov {
                ui.cv.fill(R::new(b.x, y - 4, b.w, h - 2), t.selection.alpha(0.22));
            }
            let c = item.kind.color(ui);
            let icon = Kind::ALL.iter().find(|k| k.0 == item.kind).map_or("plus", |k| k.2);
            ui.cv.icon(icon, b.x + 6, y + 2, 2, c);
            for (j, l) in lines.iter().take(shown).enumerate() {
                for (tone, x, s) in l {
                    let c = match tone {
                        Tone::Lead => t.text_hi,
                        Tone::Body => t.text_dim,
                        Tone::Code => t.ember,
                    };
                    ui.cv.text(ui.f, PX, b.x + 30 + x, y + j as i32 * LINE, s, c);
                }
            }
            if lines.len() > SHORT + 1 {
                let more = if open { "свернуть" } else { "дальше…" };
                ui.text(PX, b.x + 30, y + shown as i32 * LINE, more, if hov { t.ember } else { t.red });
            }
        }
        ui.cv.reach = ui.cv.reach.max(y + h);
        if lines.len() > SHORT + 1 {
            ui.zone(R::new(b.x, y - 4, b.w, h - 2), Act::News(NewsAct::Item(i)), Cur::Pointer);
        }
        y += h + 4;
    }
}

/// список предложенного выпуска: строки пришли с проверкой обновлений уже без разметки
fn offered(ui: &mut Ui, b: R, mut y: i32, f: &crate::update::Info) {
    let t = ui.t;
    ui.cv.text(ui.f, font::px(24), b.x, y, &format!("yami {}", f.latest), t.text_hi);
    ui.button(R::new(b.right() - 150, y, 150, 28), "к обновлению", "download", crate::ui::Tone::Primary, false, true, Act::STab("updates"));
    y += 48;
    for n in f.notes() {
        ui.cv.icon("plus", b.x + 6, y + 2, 2, t.red);
        y += ui.wrap(PX, R::new(b.x + 30, y, b.w - 34, 400), n, t.text, 20) + 12;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum NewsAct {
    Version(usize),
    Only(Kind),
    Item(usize),
}

impl crate::app::App {
    pub fn news_click(&mut self, a: NewsAct) {
        let n = &mut self.st.news;
        match a {
            NewsAct::Version(i) => {
                n.at = i;
                n.only = None;
                n.open.clear();
                self.st.sscroll = (0, "news");
            }
            NewsAct::Only(k) => {
                n.only = if n.only == Some(k) { None } else { Some(k) };
                self.st.sscroll = (0, "news");
            }
            NewsAct::Item(i) => {
                if !n.open.remove(&i) {
                    n.open.insert(i);
                }
            }
        }
        self.dirty(&crate::app::SKind::Modal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_logs_parse_into_the_same_versions() {
        let (en, ru) = (parse(EN), parse(RU));
        assert!(en.len() > 10);
        assert_eq!(en.len(), ru.len());
        for (a, b) in en.iter().zip(&ru) {
            assert_eq!(a.items.len(), b.items.len(), "{}", a.name);
        }
    }

    #[test]
    fn markup_becomes_tones() {
        let w = words("**New dock** (`dockPos`; see [docs](x.md)): waves");
        let of = |t: Tone| w.iter().filter(|x| x.0 == t && x.1 != " ").map(|x| x.1.as_str()).collect::<Vec<_>>();
        assert_eq!(of(Tone::Lead), ["New", "dock"]);
        assert_eq!(of(Tone::Code), ["dockPos"]);
        assert_eq!(of(Tone::Body), ["(", ";", "see", "docs):", "waves"]);
        assert_eq!(words("Fixed a crash: it is gone")[0], (Tone::Lead, "Fixed".into()));
    }

    #[test]
    fn headings_win_over_guessing() {
        let v = parse("## 1.0\n### Fixed\n- **Bold** thing\n## 0.9\n- Fixed a crash\n- **Shiny**\n- other\n");
        assert_eq!(v[0].items[0].kind, Kind::Fixed);
        assert_eq!(v[1].items.iter().map(|i| i.kind).collect::<Vec<_>>(), [Kind::Fixed, Kind::New, Kind::Changed]);
    }
}
