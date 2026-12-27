// Настройки → журнал: всё, что писали шелл, службы, модули и композитор, — одной лентой, новое
// сверху. Поиск, порог важности, источник; щелчок раскрывает строку целиком. Читает нить
// (logs.rs), пока вкладка открыта: свои файлы — раз в секунду по отпечатку, системный журнал — реже.
// Лента пролистана — новое ждёт, пока её не вернут наверх: строки не уезжают из-под курсора.

use crate::app::{App, Msg, SKind, State};
use crate::font::PX;
use crate::gfx::{BoxStyle, C, R};
use crate::logs::Row;
use crate::ui::{Act, Cur, Tone, Ui};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yami_px::ui::Field;
use yami_px::log::{self, Level};

const LINE: i32 = 20;
/// строк у раскрытой записи: паника с раскруткой стека — это десятки
const TALL: usize = 60;
/// системный журнал перечитывается и без перемен в своих файлах
const JOURNAL_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LogAct {
    /// показывать от этой важности
    From(Level),
    /// номер источника в списке; повторно — снять
    Src(usize),
    Line(u64),
    Copy,
    /// одну запись
    CopyLine(u64),
    Save,
    /// за какое время: 0 — всё, иначе часов
    Span(u32),
    Pause,
    /// к новым строкам
    Top,
    Dir,
    Clear,
    Debug,
}

/// что видно при этих фильтрах: номера строк, новое впереди
#[derive(Default)]
struct Seen {
    key: (u64, Option<Level>, Option<String>, String, u32),
    list: Rc<Vec<usize>>,
    /// всех строк источника, предупреждений и ошибок, ошибок
    count: [usize; 3],
}

#[derive(Default)]
pub struct Logs {
    pub rows: Vec<Row>,
    /// прочитано, но лента пролистана
    fresh: Option<Vec<Row>>,
    pub srcs: Vec<String>,
    pub from: Option<Level>,
    pub src: Option<String>,
    pub q: Field,
    pub open: HashSet<u64>,
    /// «очистить» нажато один раз
    sure: bool,
    copied: bool,
    copied_line: Option<u64>,
    /// куда записан файл
    saved: Option<String>,
    /// часов; 0 — всё
    span: u32,
    /// лента стоит: новое копится, но не показывается
    paused: bool,
    /// ответ нити уже был
    pub ready: bool,
    gen: u64,
    seen: RefCell<Seen>,
    live: Option<Arc<AtomicBool>>,
}

impl Logs {
    /// вкладка закрыта: нить уходит, строки не держим; фильтры остаются
    pub fn free(&mut self) {
        if let Some(l) = self.live.take() {
            l.store(false, Ordering::Relaxed);
        }
        *self = Logs { from: self.from, src: self.src.take(), span: self.span, ..Default::default() };
    }

    pub fn set(&mut self, rows: Vec<Row>) {
        self.srcs = rows.iter().map(|r| r.src.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        self.rows = rows;
        self.ready = true;
        self.gen += 1;
    }

    fn seen(&self) -> (Rc<Vec<usize>>, [usize; 3]) {
        let q = self.q.text.trim().to_lowercase();
        let key = (self.gen, self.from, self.src.clone(), q, self.span);
        // отсчёт — от самой новой строки: список не меняется сам, пока в него не пришло новое
        let since = if self.span == 0 { 0 } else { self.rows.last().map_or(0, |r| r.at) - i64::from(self.span) * 3_600_000 };
        let mut s = self.seen.borrow_mut();
        if s.key != key || self.gen == 0 {
            let mut count = [0; 3];
            let mut list = vec![];
            for (i, r) in self.rows.iter().enumerate().rev() {
                if r.at < since || self.src.as_ref().is_some_and(|s| *s != r.src) || !fits(r, &key.3) {
                    continue;
                }
                count[0] += 1;
                count[1] += usize::from(r.lvl >= Level::Warn);
                count[2] += usize::from(r.lvl >= Level::Error);
                if self.from.is_none_or(|l| r.lvl >= l) {
                    list.push(i);
                }
            }
            *s = Seen { key, list: Rc::new(list), count };
        }
        (s.list.clone(), s.count)
    }
}

impl Logs {
    /// сколько строк ждёт, пока лента пролистана или стоит
    fn waiting(&self) -> usize {
        let last = self.rows.last().map_or(0, |r| r.at);
        self.fresh.as_ref().map_or(0, |f| f.iter().rev().take_while(|r| r.at > last).count())
    }
}

/// все слова запроса есть в строке, модуле или источнике
pub fn fits(r: &Row, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let hay = format!("{} {} {}", r.src, r.target, r.text).to_lowercase();
    q.split_whitespace().all(|w| hay.contains(w))
}

pub fn id(r: &Row) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (r.first, r.pid, &r.src, &r.text).hash(&mut h);
    h.finish()
}

fn color(l: Level, ui: &Ui) -> C {
    match l {
        Level::Error => ui.t.red,
        Level::Warn => ui.t.warn,
        Level::Info => ui.t.text,
        Level::Debug => ui.t.text_faint,
    }
}

fn chip(ui: &mut Ui, x: i32, y: i32, label: &str, on: bool, act: LogAct) -> i32 {
    let t = ui.t;
    let w = ui.f.width(PX, label) + 20;
    let r = R::new(x, y, w, 24);
    let hov = ui.hover(r);
    ui.cv.pxbox(r, &BoxStyle::new(if on { t.blood } else if hov { t.surface_hi } else { t.surface }, if on || hov { t.red } else { t.border }).bevel(true));
    let c = if on { crate::theme::contrast_fg(t.blood) } else if hov { t.text_hi } else { t.text_dim };
    ui.cv.text_in(ui.f, PX, R::new(r.x + 10, r.y, w, r.h), label, c);
    ui.zone(r, Act::Logs(act), Cur::Pointer);
    w + 6
}

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let lg = &st.logs;
    let (list, count) = lg.seen();
    let mut y = b.y;
    // поиск; ниже — что сделать с показанным
    ui.field(R::new(b.x, y, b.w, 28), &lg.q, "найти в журнале", st.field_focus == Some("log_q"), false, Act::SField("log_q"));
    y += 34;
    let bw = (b.w - 18) / 4;
    let any = !list.is_empty();
    let copy = if lg.copied { ("скопировано", "check") } else { ("скопировать", "copy") };
    let save = if lg.saved.is_some() { ("записано", "check") } else { ("в файл", "save") };
    let wipe = if lg.sure { ("точно?", Tone::Danger) } else { ("очистить", Tone::Plain) };
    for (i, (text, icon, tone, on, act)) in [(copy.0, copy.1, Tone::Plain, any, LogAct::Copy), (save.0, save.1, Tone::Plain, any, LogAct::Save), ("папка", "folder", Tone::Plain, true, LogAct::Dir), (wipe.0, "trash", wipe.1, !lg.rows.is_empty(), LogAct::Clear)].into_iter().enumerate() {
        ui.button(R::new(b.x + i as i32 * (bw + 6), y, bw, 28), text, icon, tone, false, on, Act::Logs(act));
    }
    y += 34;
    // важность и время, затем источники — рядами
    let mut x = b.x;
    for (l, name, n) in [(Level::Debug, "все", count[0]), (Level::Warn, "предупреждения", count[1]), (Level::Error, "ошибки", count[2])] {
        let label = format!("{} {n}", crate::i18n::tr(name));
        x += chip(ui, x, y, &label, lg.from.unwrap_or(Level::Debug) == l, LogAct::From(l));
    }
    let when = [("за час", lg.span == 1, LogAct::Span(1)), ("за сутки", lg.span == 24, LogAct::Span(24)), ("на паузу", lg.paused, LogAct::Pause)];
    let w: i32 = when.iter().map(|c| ui.f.width(PX, crate::i18n::tr(c.0)) + 26).sum::<i32>() - 6;
    if x + 12 + w > b.right() {
        y += 28;
        x = b.x;
    } else {
        x = b.right() - w;
    }
    for (name, on, act) in when {
        x += chip(ui, x, y, crate::i18n::tr(name), on, act);
    }
    y += 32;
    x = b.x;
    for (i, s) in lg.srcs.iter().enumerate() {
        if x > b.x && x + ui.f.width(PX, s) + 20 > b.right() {
            x = b.x;
            y += 28;
        }
        x += chip(ui, x, y, s, lg.src.as_ref() == Some(s), LogAct::Src(i));
    }
    y += if lg.srcs.is_empty() { 0 } else { 34 };
    ui.toggle(R::new(b.x, y, b.w, 40), "подробный журнал", "включи, повтори поломку и посмотри сюда: пишется каждый шаг", log::debug_on(), Act::Logs(LogAct::Debug));
    // куда записан файл — справа в той же строке: кнопки под курсором не съезжают
    if let Some(p) = &lg.saved {
        let p = ui.f.elide(PX, p, b.w * 3 / 5).to_string();
        let w = ui.f.width(PX, &p);
        ui.cv.text_in(ui.f, PX, R::new(b.right() - w, y, w + 4, 20), &p, t.text_hi);
    }
    y += 48;
    ui.cv.fill(R::new(b.x, y, b.w, 1), t.border);
    let top = y;
    y += 8;
    if list.is_empty() {
        ui.text_in(PX, R::new(b.x, y + 6, b.w, 20), if lg.ready { "таких строк нет" } else { "читаю…" }, t.text_faint);
        return;
    }
    // колонки: время, метка важности, источник, текст
    let tw = ui.f.width(PX, "00:00:00") + 10;
    let sw = lg.srcs.iter().map(|s| ui.f.width(PX, s)).max().unwrap_or(0) + 10;
    let tx = b.x + tw + 14 + sw;
    let clip = ui.cv.clip_rect();
    let mut day = String::new();
    for &i in list.iter() {
        let r = &lg.rows[i];
        let vis = |ui: &Ui, y: i32, h: i32| y + ui.cv.oy < clip.bottom() && y + h + ui.cv.oy > clip.y;
        let at = log::stamp(r.at);
        if at[..10] != day {
            day = at[..10].to_string();
            if vis(ui, y, 24) {
                ui.cv.text_in(ui.f, PX, R::new(b.x, y, b.w, 24), &day, t.text_faint);
                let dx = b.x + ui.f.width(PX, &day) + 10;
                ui.cv.fill(R::new(dx, y + 12, (b.right() - dx).max(0), 1), t.border.alpha(0.5));
            }
            y += 24;
        }
        let key = id(r);
        let open = lg.open.contains(&key);
        let full = if open { ui.f.wrap_height(PX, &r.text, b.right() - tx, TALL).max(LINE) + LINE + 8 } else { LINE };
        let y0 = y;
        if vis(ui, y, full) {
            let row = R::new(b.x, y0, b.w, full);
            let hov = ui.hover(row);
            let mut one = None;
            if open || hov {
                ui.cv.fill(row, t.selection.alpha(if open { 0.35 } else { 0.22 }));
            }
            let c = color(r.lvl, ui);
            ui.cv.text_in(ui.f, PX, R::new(b.x, y0, tw, LINE), &at[11..19], t.text_faint);
            ui.cv.dot_mark(R::new(b.x + tw, y0 + 7, 6, 6), c);
            ui.cv.text_in(ui.f, PX, R::new(b.x + tw + 14, y0, sw, LINE), &r.src, t.text_dim);
            if open {
                let h = ui.cv.text_wrap(ui.f, PX, R::new(tx, y0 + 2, b.right() - tx, full), &r.text, c, TALL).max(LINE);
                let mut meta = at[..23].replace('T', " ");
                if !r.target.is_empty() {
                    meta += &format!(" · {}", r.target);
                }
                if r.pid > 0 {
                    meta += &format!(" · pid {}", r.pid);
                }
                if r.n > 1 {
                    let f = log::stamp(r.first);
                    let f = if f[..10] == at[..10] { &f[11..19] } else { &f[..10] };
                    meta += &format!(" · {}", crate::i18n::tr("{} раз с {}").replacen("{}", &r.n.to_string(), 1).replacen("{}", f, 1));
                }
                // «скопировать» — справа в той же строке
                let label = crate::i18n::tr(if lg.copied_line == Some(key) { "скопировано" } else { "скопировать" });
                let cw = ui.f.width(PX, label) + 8;
                one = Some((R::new(b.right() - cw, y0 + 4 + h, cw, LINE), key, label));
                let meta = ui.f.elide(PX, &meta, (b.right() - tx - cw - 8).max(0)).to_string();
                ui.cv.text_in(ui.f, PX, R::new(tx, y0 + 4 + h, b.right() - tx - cw - 8, LINE), &meta, t.text_faint);
            } else {
                let mut x = tx;
                if !r.target.is_empty() && r.target.len() < 24 {
                    x += ui.cv.text_in(ui.f, PX, R::new(x, y0, b.right() - x, LINE), &r.target, t.text_faint) + 8;
                }
                if r.n > 1 {
                    x += ui.cv.text_in(ui.f, PX, R::new(x, y0, b.right() - x, LINE), &format!("×{}", r.n), t.text_dim) + 8;
                }
                let line = r.text.lines().next().unwrap_or("");
                let line = if r.text.len() > line.len() { format!("{line} …") } else { line.to_string() };
                let line = ui.f.elide(PX, &line, (b.right() - x).max(0)).to_string();
                ui.cv.text_in(ui.f, PX, R::new(x, y0, b.right() - x, LINE), &line, if hov { t.text_hi } else { c });
            }
            ui.zone(row, Act::Logs(LogAct::Line(key)), Cur::Pointer);
            if let Some((r, key, label)) = one {
                let c = if ui.hover(r) { t.text_hi } else { t.red };
                ui.cv.text_in(ui.f, PX, R::new(r.x + 4, r.y, r.w, r.h), label, c);
                ui.zone(r, Act::Logs(LogAct::CopyLine(key)), Cur::Pointer);
            }
        }
        y += full;
    }
    ui.cv.reach = ui.cv.reach.max(y);
    // лента пролистана или стоит, а новое пришло: плашка на черте над списком, а если он пролистан — у верхнего края
    let n = lg.waiting();
    if n > 0 {
        let label = crate::i18n::tr("новых строк: {}").replace("{}", &n.to_string());
        let w = ui.f.width(PX, &label) + 20;
        chip(ui, b.x + (b.w - w) / 2, (clip.y - ui.cv.oy + 4).max(top - 12), &label, true, LogAct::Top);
    }
}

impl App {
    /// вкладка открыта: нить читает журналы, пока её не закроют
    pub fn logs_open(&mut self) {
        if self.st.logs.live.is_some() {
            return;
        }
        let live = Arc::new(AtomicBool::new(true));
        self.st.logs.live = Some(live.clone());
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("logs".into()).spawn(move || {
            let (mut mark, mut full) = (0, None::<Instant>);
            while live.load(Ordering::Relaxed) {
                let now = crate::logs::mark();
                if now != mark || full.is_none_or(|t| t.elapsed() > JOURNAL_EVERY) {
                    mark = now;
                    full = Some(Instant::now());
                    if tx.send(Msg::Logs(crate::logs::read(true))).is_err() {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }

    pub fn logs_got(&mut self, rows: Vec<Row>) {
        let away = crate::settings::scroll_of(&self.st) > 0;
        let lg = &mut self.st.logs;
        // закрыли, пока нить читала; или нового нет
        if lg.live.is_none() || (lg.ready && lg.rows == rows) {
            return;
        }
        if lg.ready && (lg.paused || away) {
            if lg.fresh.as_ref() != Some(&rows) {
                lg.fresh = Some(rows);
                self.dirty(&SKind::Modal);
            }
            return;
        }
        self.st.logs.set(rows);
        self.dirty(&SKind::Modal);
    }

    /// лента снова наверху — показать, что пришло за это время
    pub fn logs_top(&mut self) {
        if self.st.logs.paused {
            return;
        }
        if let Some(rows) = self.st.logs.fresh.take() {
            self.st.logs.set(rows);
            self.dirty(&SKind::Modal);
        }
    }

    pub fn logs_click(&mut self, a: LogAct) {
        let lg = &mut self.st.logs;
        let sure = std::mem::take(&mut lg.sure);
        lg.copied = false;
        lg.copied_line = None;
        lg.saved = None;
        match a {
            LogAct::From(l) => {
                lg.from = (l != Level::Debug).then_some(l);
                self.st.sscroll = (0, "logs");
            }
            LogAct::Src(i) => {
                let s = lg.srcs.get(i).cloned();
                lg.src = if lg.src == s { None } else { s };
                self.st.sscroll = (0, "logs");
            }
            LogAct::Line(k) => {
                if !lg.open.remove(&k) {
                    lg.open.insert(k);
                }
            }
            LogAct::Copy => {
                // в буфер — по порядку времени и без секретов
                let rows: Vec<&Row> = lg.seen().0.iter().rev().map(|&i| &lg.rows[i]).collect();
                let text = crate::logs::text(&rows);
                lg.copied = true;
                crate::launcher::wl_copy(text.into_bytes(), "text/plain;charset=utf-8");
            }
            LogAct::CopyLine(k) => {
                if let Some(r) = lg.rows.iter().find(|r| id(r) == k) {
                    let text = crate::logs::text(&[r]);
                    lg.copied_line = Some(k);
                    crate::launcher::wl_copy(text.into_bytes(), "text/plain;charset=utf-8");
                }
            }
            LogAct::Save => {
                let rows: Vec<&Row> = lg.seen().0.iter().rev().map(|&i| &lg.rows[i]).collect();
                match crate::logs::save(&rows, None) {
                    Ok(p) => lg.saved = Some(yami_px::paths::pretty(&p)),
                    Err(e) => log_error!("log not saved: {e}"),
                }
            }
            LogAct::Span(h) => {
                lg.span = if lg.span == h { 0 } else { h };
                self.st.sscroll = (0, "logs");
            }
            LogAct::Pause => lg.paused = !lg.paused,
            LogAct::Top => {
                lg.paused = false;
                self.st.sscroll = (0, "logs");
            }
            LogAct::Dir => App::open_dir(log::dir().to_string_lossy().into_owned()),
            LogAct::Clear if sure => {
                crate::logs::clear();
                // метка времени прячет и системный журнал: перечитывать нечего
                lg.fresh = None;
                lg.set(vec![]);
                self.st.sscroll = (0, "logs");
            }
            LogAct::Clear => lg.sure = true,
            LogAct::Debug => log::set_debug(!log::debug_on()),
        }
        self.logs_top_if_there();
        self.dirty(&SKind::Modal);
    }

    fn logs_top_if_there(&mut self) {
        if crate::settings::scroll_of(&self.st) == 0 {
            self.logs_top();
        }
    }
}

/// строки для снимка вкладки
pub fn mock() -> Vec<Row> {
    let at = 1_798_381_443_000;
    let row = |s: i64, lvl, src: &str, target: &str, text: &str| Row::new(at + s * 1000, lvl, src.into(), target.into(), 4242, text.into());
    let times = |n: u32, r: Row| Row { n, first: r.at - 50_000, ..r };
    vec![
        row(-86_400, Level::Info, "update", "", "yami 4.0.0 installed"),
        row(-60, Level::Info, "shell", "app", "start: yami-shell 4.0.0, niri 26.04"),
        row(-59, Level::Info, "shell", "wayland", "output DP-1 2560x1440 scale 1"),
        row(-58, Level::Info, "agents", "main", "start: tray, polkit, automount"),
        row(-41, Level::Debug, "shell", "ipc", "command: launcher"),
        row(-40, Level::Warn, "shell", "proc", "cannot start gimp: not installed"),
        times(12, row(-22, Level::Warn, "niri", "niri::backend::tty", "error rendering frame: the output is gone")),
        row(-9, Level::Error, "files", "panic", "panicked at src/list.rs:120: index out of bounds\nthe length is 3 but the index is 3"),
        row(-3, Level::Info, "shell", "prefs", "settings: barPos top → bottom, dockSize 44 → 52"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_counts() {
        let mut l = Logs::default();
        l.set(mock());
        assert_eq!(l.seen().1, [9, 3, 1]);
        l.from = Some(Level::Warn);
        let (v, _) = l.seen();
        assert_eq!(v.iter().map(|&i| l.rows[i].src.as_str()).collect::<Vec<_>>(), ["files", "niri", "shell"], "новое впереди"); // i18n-ok
        l.src = Some("shell".into());
        assert_eq!((l.seen().0.len(), l.seen().1), (1, [5, 1, 0]));
        l.q.set("GIMP proc");
        assert_eq!(l.seen().0.len(), 1);
        l.q.set("nothing like it");
        assert!(l.seen().0.is_empty());
        l.q.set("");
        (l.src, l.from, l.span) = (None, None, 1);
        assert_eq!(l.seen().1[0], 8, "вчерашнее не попало"); // i18n-ok
        let mut more = mock();
        more.push(Row::new(more[8].at + 5, Level::Info, "shell".into(), String::new(), 1, "new".into()));
        l.fresh = Some(more);
        assert_eq!(l.waiting(), 1);
        (l.src, l.from) = (Some("shell".into()), Some(Level::Warn));
        l.free();
        assert!(l.rows.is_empty() && l.from.is_some() && l.src.is_some());
    }
}
