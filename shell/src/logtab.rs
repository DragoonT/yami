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
    Dir,
    Clear,
    Debug,
}

/// что видно при этих фильтрах: номера строк, новое впереди
#[derive(Default)]
struct Seen {
    key: (u64, Option<Level>, Option<String>, String),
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
        *self = Logs { from: self.from, src: self.src.take(), ..Default::default() };
    }

    pub fn set(&mut self, rows: Vec<Row>) {
        self.srcs = rows.iter().map(|r| r.src.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        self.rows = rows;
        self.ready = true;
        self.gen += 1;
    }

    fn seen(&self) -> (Rc<Vec<usize>>, [usize; 3]) {
        let q = self.q.text.trim().to_lowercase();
        let key = (self.gen, self.from, self.src.clone(), q);
        let mut s = self.seen.borrow_mut();
        if s.key != key || self.gen == 0 {
            let mut count = [0; 3];
            let mut list = vec![];
            for (i, r) in self.rows.iter().enumerate().rev() {
                if self.src.as_ref().is_some_and(|s| *s != r.src) || !fits(r, &key.3) {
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

/// все слова запроса есть в строке, модуле или источнике
fn fits(r: &Row, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let hay = format!("{} {} {}", r.src, r.target, r.text).to_lowercase();
    q.split_whitespace().all(|w| hay.contains(w))
}

pub fn id(r: &Row) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (r.at, r.pid, &r.src, &r.text).hash(&mut h);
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
    // поиск и что сделать с показанным
    let bw = 116;
    let fw = b.w - (bw + 6) * 3;
    ui.field(R::new(b.x, y, fw, 28), &lg.q, "найти в журнале", st.field_focus == Some("log_q"), false, Act::SField("log_q"));
    let mut x = b.x + fw + 6;
    ui.button(R::new(x, y, bw, 28), if lg.copied { "скопировано" } else { "скопировать" }, if lg.copied { "check" } else { "copy" }, Tone::Plain, false, !list.is_empty(), Act::Logs(LogAct::Copy));
    x += bw + 6;
    ui.button(R::new(x, y, bw, 28), "папка", "folder", Tone::Plain, false, true, Act::Logs(LogAct::Dir));
    x += bw + 6;
    ui.button(R::new(x, y, bw, 28), if lg.sure { "точно?" } else { "очистить" }, "trash", if lg.sure { Tone::Danger } else { Tone::Plain }, false, true, Act::Logs(LogAct::Clear));
    y += 38;
    // важность, затем источники — рядами
    x = b.x;
    for (l, name, n) in [(Level::Debug, "все", count[0]), (Level::Warn, "предупреждения", count[1]), (Level::Error, "ошибки", count[2])] {
        let label = format!("{} {n}", crate::i18n::tr(name));
        x += chip(ui, x, y, &label, lg.from.unwrap_or(Level::Debug) == l, LogAct::From(l));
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
    y += 48;
    ui.cv.fill(R::new(b.x, y, b.w, 1), t.border);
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
                ui.cv.text_in(ui.f, PX, R::new(tx, y0 + 4 + h, b.right() - tx, LINE), &meta, t.text_faint);
            } else {
                let mut x = tx;
                if !r.target.is_empty() && r.target.len() < 24 {
                    x += ui.cv.text_in(ui.f, PX, R::new(x, y0, b.right() - x, LINE), &r.target, t.text_faint) + 8;
                }
                let line = r.text.lines().next().unwrap_or("");
                let line = if r.text.len() > line.len() { format!("{line} …") } else { line.to_string() };
                let line = ui.f.elide(PX, &line, (b.right() - x).max(0)).to_string();
                ui.cv.text_in(ui.f, PX, R::new(x, y0, b.right() - x, LINE), &line, if hov { t.text_hi } else { c });
            }
            ui.zone(row, Act::Logs(LogAct::Line(key)), Cur::Pointer);
        }
        y += full;
    }
    ui.cv.reach = ui.cv.reach.max(y);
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
        let lg = &mut self.st.logs;
        // закрыли, пока нить читала; или нового нет
        if lg.live.is_none() || (lg.ready && lg.rows == rows) {
            return;
        }
        if lg.ready && crate::settings::scroll_of(&self.st) > 0 {
            self.st.logs.fresh = Some(rows);
            return;
        }
        self.st.logs.set(rows);
        self.dirty(&SKind::Modal);
    }

    /// лента снова наверху — показать, что пришло за это время
    pub fn logs_top(&mut self) {
        if let Some(rows) = self.st.logs.fresh.take() {
            self.st.logs.set(rows);
            self.dirty(&SKind::Modal);
        }
    }

    pub fn logs_click(&mut self, a: LogAct) {
        let lg = &mut self.st.logs;
        let sure = std::mem::take(&mut lg.sure);
        lg.copied = false;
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
            LogAct::Dir => App::open_dir(log::dir().to_string_lossy().into_owned()),
            LogAct::Clear if sure => {
                crate::logs::clear();
                let rows = crate::logs::read(false);
                self.st.logs.set(rows);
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
    let row = |s: i64, lvl, src: &str, target: &str, text: &str| Row { at: at + s * 1000, lvl, src: src.into(), target: target.into(), pid: 4242, text: text.into() };
    vec![
        row(-86_400, Level::Info, "update", "", "yami 4.0.0 installed"),
        row(-60, Level::Info, "shell", "app", "start: yami-shell 4.0.0, niri 26.04"),
        row(-59, Level::Info, "shell", "wayland", "output DP-1 2560x1440 scale 1"),
        row(-58, Level::Info, "agents", "main", "start: tray, polkit, automount"),
        row(-41, Level::Debug, "shell", "ipc", "command: launcher"),
        row(-40, Level::Warn, "shell", "proc", "cannot start gimp: not installed"),
        row(-22, Level::Warn, "niri", "niri::backend::tty", "error rendering frame: the output is gone"),
        row(-9, Level::Error, "files", "panic", "panicked at src/list.rs:120: index out of bounds\nthe length is 3 but the index is 3"),
        row(-3, Level::Info, "shell", "prefs", "settings: barPos, dockSize"),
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
        l.free();
        assert!(l.rows.is_empty() && l.from.is_some() && l.src.is_some());
    }
}
