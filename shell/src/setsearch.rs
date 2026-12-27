// Поиск по самим настройкам, а не только по именам вкладок: каждая вкладка один раз рисуется в
// никуда, виджеты записывают свои подписи с местом (Canvas::labels) — новая строка настроек
// находится сама, вести список руками не нужно. Щелчок открывает вкладку, прокрученную к строке, и
// подсвечивает её. Указатель живёт, пока идёт поиск.

use crate::app::State;
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::{find, page_of, show_tab, tab_matches, tabs, Page, Tab};
use crate::ui::{Act, Cur, Ui};
use std::rc::Rc;
use std::time::Instant;

/// указатель строк: язык, на котором собран, и сами строки
pub type Index = std::cell::RefCell<Option<(&'static str, std::rc::Rc<Vec<Hit>>)>>;

pub struct Hit {
    pub tab: &'static Tab,
    pub page: &'static Page,
    /// исходная строка (переводится при рисовании) и пояснение
    pub label: String,
    pub hint: String,
    pub y: i32,
}

/// сколько светится найденная строка, с
const GLOW: f32 = 2.4;
const ROW: i32 = 44;
const MAX: usize = 40;

/// слова без окончаний: «размытия» находит «размытие», «клавиш» — «клавиши»
fn stems(q: &str) -> Vec<String> {
    q.split_whitespace()
        .map(|w| {
            let n = w.chars().count();
            let cut = if n >= 7 { 2 } else if n >= 5 { 1 } else { 0 };
            w.chars().take(n - cut).collect()
        })
        .collect()
}

/// записать подписи всех вкладок
fn build(ui: &mut Ui, st: &State, w: i32) -> Vec<Hit> {
    let (zones, ptr, anim, reach) = (ui.zones.len(), ui.ptr.take(), ui.anim, ui.cv.reach);
    ui.cv.push_clip(R::new(0, 0, 0, 0));
    let mut out: Vec<Hit> = vec![];
    for tab in tabs().filter(|t| !t.own_scroll && !matches!(t.id, "home" | "news" | "logs" | "about") && show_tab(st, t.id, true)) {
        let Some(page) = page_of(tab.id) else { continue };
        ui.cv.labels = Some(vec![]);
        (tab.draw)(ui, st, R::new(0, 0, w, 520));
        for l in ui.cv.labels.take().unwrap_or_default() {
            if l.text.chars().count() < 3 || out.iter().any(|h| h.tab.id == tab.id && h.label == l.text) {
                continue;
            }
            out.push(Hit { tab, page, label: l.text, hint: l.hint, y: l.r.y });
        }
    }
    ui.cv.pop_clip();
    ui.zones.truncate(zones);
    (ui.ptr, ui.anim, ui.cv.reach) = (ptr, anim, reach);
    out
}

/// насколько строка подходит: меньше — лучше; None — не подходит
fn rank(h: &Hit, words: &[String]) -> Option<u8> {
    let tr = |s: &str| format!("{} {}", s, crate::i18n::tr(s)).to_lowercase();
    let label = tr(&h.label);
    if words.iter().all(|w| label.contains(w.as_str())) {
        return Some(if words.first().is_some_and(|w| crate::i18n::tr(&h.label).to_lowercase().starts_with(w.as_str())) { 0 } else { 1 });
    }
    let all = format!("{label} {} {} {}", tr(&h.hint), tr(h.tab.name), tr(h.page.name));
    words.iter().all(|w| all.contains(w.as_str())).then_some(2)
}

enum Row<'a> {
    Tab(&'static Tab),
    Line(&'a Hit),
}

fn rows<'a>(st: &State, hits: &'a [Hit], q: &str) -> Vec<Row<'a>> {
    let words = stems(q);
    let mut lines: Vec<(u8, &Hit)> = hits.iter().filter_map(|h| rank(h, &words).map(|r| (r, h))).collect();
    lines.sort_by_key(|x| x.0);
    // вкладка по имени — первой, по ключевым словам — после строк
    let (named, loose): (Vec<_>, Vec<_>) = tabs()
        .filter(|t| show_tab(st, t.id, true) && (tab_matches(t, q) || words.iter().all(|w| t.find.contains(w.as_str()))))
        .partition(|t| t.name.contains(q) || crate::i18n::tr(t.name).to_lowercase().contains(q));
    let mut out: Vec<Row> = named.into_iter().map(Row::Tab).collect();
    out.extend(lines.into_iter().map(|x| Row::Line(x.1)));
    out.extend(loose.into_iter().map(Row::Tab));
    out.truncate(MAX);
    out
}

/// что откроет Enter
pub fn first(st: &State, q: &str) -> Option<Act> {
    let hits = st.set_hits.borrow().as_ref().map(|h| h.1.clone()).unwrap_or_default();
    rows(st, &hits, q).first().map(act)
}

fn act(r: &Row) -> Act {
    match r {
        Row::Tab(t) => Act::STab(t.id),
        Row::Line(h) => Act::SHit(h.tab.id, h.y),
    }
}

/// список найденного вместо вкладки; возвращает высоту
pub fn draw(ui: &mut Ui, st: &State, b: R, q: &str) -> i32 {
    let t = ui.t;
    let lang = crate::i18n::code();
    let ready = st.set_hits.borrow().as_ref().filter(|h| h.0 == lang).map(|h| h.1.clone());
    let hits = ready.unwrap_or_else(|| {
        let h = Rc::new(build(ui, st, b.w));
        *st.set_hits.borrow_mut() = Some((lang, h.clone()));
        h
    });
    let rows = rows(st, &hits, q);
    let off = crate::settings::scroll_of(st);
    let mut y = b.y - off;
    if rows.is_empty() {
        ui.text_in(PX, R::new(b.x, y + 8, b.w, 22), "ничего не нашлось", t.text_dim);
        ui.text_in(PX, R::new(b.x, y + 32, b.w, 22), "попробуй другое слово или загляни в «главное»", t.text_faint);
        return b.h;
    }
    for (i, row) in rows.iter().enumerate() {
        let r = R::new(b.x, y, b.w, ROW - 4);
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if hov || i == 0 { t.red } else { t.border }).bevel(true));
        let (tab, label, hint) = match row {
            Row::Tab(t) => (*t, t.name, ""),
            Row::Line(h) => (h.tab, h.label.as_str(), h.hint.as_str()),
        };
        ui.cv.icon(tab.icon, r.x + 12, r.cy() - 7, 2, t.red);
        let path = match page_of(tab.id) {
            Some(p) if p.tabs.len() > 1 => format!("{} › {}", crate::i18n::tr(p.name), crate::i18n::tr(tab.name)),
            Some(p) => crate::i18n::tr(p.name).to_string(),
            None => String::new(),
        };
        // сверху — сама строка, под ней — где она живёт и, если влезает, её подсказка
        let (x, w) = (r.x + 38, r.w - 50);
        ui.text_in(PX, R::new(x, r.y + 2, w, 19), label, if hov { t.text_hi } else { t.text });
        ui.text_in(PX, R::new(x, r.y + 20, w, 16), &path, t.text_faint);
        let at = ui.f.width(PX, &path) + 18;
        let hint = crate::i18n::tr(hint);
        if !hint.is_empty() && at + ui.f.width(PX, hint) <= w {
            ui.text_in(PX, R::new(x + at, r.y + 20, w - at, 16), hint, t.text_dim);
        }
        ui.zone(r, act(row), Cur::Pointer);
        y += ROW;
    }
    (y + off - b.y).max(b.h)
}

/// подсветка строки, на которую привёл поиск: полоса слева и гаснущая плашка под строкой
pub fn glow(ui: &mut Ui, st: &State, b: R) {
    let Some((tab, y, at)) = st.sglow.as_ref() else { return };
    if find(st.stab).map(|t| t.id) != Some(*tab) {
        return;
    }
    let k = at.elapsed().as_secs_f32() / GLOW;
    if k >= 1.0 {
        return;
    }
    let t = ui.t;
    // плашка мигает дважды, потом гаснет; без анимаций просто горит
    let a = if st.set.anim() { (1.0 - k) * (0.65 + 0.35 * (k * GLOW * 6.0).cos()) } else { 0.8 };
    ui.cv.fill(R::new(b.x - 4, b.y + y - 2, b.w + 8, 30), t.selection.alpha(0.8 * a));
    ui.cv.fill(R::new(b.x - 4, b.y + y - 2, 3, 30), t.ember.alpha(a));
    ui.anim = true;
}

/// щелчок по найденной строке: вкладка, прокрутка к ней, свет
pub fn go(st: &mut State, tab: &'static str, y: i32) {
    st.stab = tab;
    st.sscroll = ((y - 90).max(0), tab);
    st.sglow = Some((tab, y, Instant::now()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_do_not_matter() {
        assert_eq!(stems("размытия окон"), ["размыт", "окон"]); // i18n-ok
        let tab = find("look").unwrap();
        let h = Hit { tab, page: page_of("look").unwrap(), label: "размытие под панелями".into(), hint: String::new(), y: 0 }; // i18n-ok
        assert_eq!(rank(&h, &stems("размытия")), Some(0)); // i18n-ok
        assert_eq!(rank(&h, &stems("панели")), Some(1)); // i18n-ok
        assert_eq!(rank(&h, &stems("стиль размытие")), Some(2)); // i18n-ok
        assert_eq!(rank(&h, &stems("звук")), None); // i18n-ok
    }

    #[test]
    fn every_tab_has_one_page_and_moved_ids_lead_somewhere() {
        let mut ids: Vec<_> = tabs().map(|t| t.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
        assert_eq!(find("terminal").map(|t| t.id), Some("color-apps"));
        assert!(tabs().all(|t| page_of(t.id).is_some()));
    }
}
