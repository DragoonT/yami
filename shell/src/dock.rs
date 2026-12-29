// Док: закреплённые программы и открытые окна на краю экрана (снизу, сверху, слева, справа).
// Под курсором значки плавно крупнеют волной и ряд раздвигается, запуск — прыжки, пока не появится окно;
// значок тащат мышью: переставить, закрепить, унести прочь — открепить. Скрытие: никогда (занимает
// место), всегда (выезжает у края), умно (виден на пустом столе, иначе — у края).
// ЛКМ — открыть или переключиться (ещё раз — свернуть, несколько окон — по кругу), СКМ — новое окно,
// колесо — окна по кругу, ПКМ — меню: действия программы, окна, закрепить, закрыть все.

use crate::app::{App, SKind, State};
use crate::config::Settings;
use crate::font::PX;
use crate::gfx::{BoxStyle, Canvas, C, R};
use crate::icons::{self, App as DApp};
use crate::menu::{MAct, MItem, MenuState};
use crate::niri::Win;
use crate::theme::{Theme, CLEAR};
use crate::ui::{Act, Cur, Ui, Zone};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;
use std::collections::HashMap;
use std::time::Instant;
use yami_px::style::{Corners, Shadow};

/// подпись над значком: высота и просвет
const TIP_H: i32 = 22;
const TIP_GAP: i32 = 6;
/// самая длинная подсказка: 260 текста и поля
const TIP_W: i32 = 278;
/// черта в ряду вместе с просветами
const SEP: f32 = 9.0;
/// поле с каждого конца ряда
const END: f32 = 8.0;
/// щель между соседями раскрывается и закрывается за столько мс
const GAP_MS: f32 = 170.0;
/// волна под курсором: сколько мест в каждую сторону она захватывает
const WAVE: f32 = 2.6;

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub exec: String,
    pub terminal: bool,
    pub pinned: bool,
    pub wins: Vec<Win>,
}

impl Item {
    pub fn focused(&self) -> bool {
        self.wins.iter().any(|w| w.focused)
    }
}

/// место, куда встанет значок: номер среди остальных (без него самого) и сторона черты (закреплённые?)
pub type Slot = (usize, bool);

#[derive(Clone, Copy, Debug)]
struct Gap {
    slot: Slot,
    /// к чему идёт (0 или 1), откуда и когда пошла
    to: f32,
    from: f32,
    at: Instant,
}

/// значок, который тащат: соседи расходятся, сам он — на своей поверхности DockDrag. Ряд на это
/// время замирает (sync_dock ждёт), поэтому номера мест не сдвигаются под рукой
#[derive(Clone, Debug)]
pub struct Drag {
    pub id: String,
    pub icon: String,
    /// угол поверхности дока на мониторе и курсор на ней
    org: (i32, i32),
    at: (f32, f32),
    /// куда встанет, если отпустить; None — унесли от дока: отпустить — открепить
    target: Option<Slot>,
    gaps: Vec<Gap>,
}

impl Gap {
    fn now(&self, speed: f32, anim: bool) -> f32 {
        if !anim {
            return self.to;
        }
        self.from + (self.to - self.from) * smooth(ms(self.at) / (GAP_MS * speed))
    }
}

impl Drag {
    /// щель — сюда: прежняя закрывается с того места, где была, новая раскрывается
    fn aim(&mut self, to: Option<Slot>, speed: f32, anim: bool) {
        if self.target == to {
            return;
        }
        self.target = to;
        let at = Instant::now();
        for g in self.gaps.iter_mut() {
            let goal = if to == Some(g.slot) { 1.0 } else { 0.0 };
            if g.to != goal {
                *g = Gap { slot: g.slot, to: goal, from: g.now(speed, anim), at };
            }
        }
        if let Some(slot) = to.filter(|t| !self.gaps.iter().any(|g| g.slot == *t)) {
            self.gaps.push(Gap { slot, to: 1.0, from: 0.0, at });
        }
        self.gaps.retain(|g| g.to > 0.0 || g.now(speed, anim) > 0.001);
    }
}

/// волна под курсором: наведён ли, когда это сменилось, сила в тот миг и место курсора вдоль ряда в покое
#[derive(Clone, Copy, Debug)]
pub struct Mag {
    on: bool,
    at: Instant,
    from: f32,
    m: f32,
}

impl Default for Mag {
    fn default() -> Mag {
        Mag { on: false, at: Instant::now(), from: 0.0, m: -1e4 }
    }
}

impl Mag {
    /// сила 0..1: пришёл курсор — мягкий разгон, ушёл — чуть дольше и сразу вниз
    fn amount(&self, speed: f32) -> f32 {
        let (to, k) = if self.on { (1.0, smooth(ms(self.at) / (110.0 * speed))) } else { (0.0, out_quad(ms(self.at) / (140.0 * speed))) };
        self.from + (to - self.from) * k
    }
}

/// значок прыгает после запуска: программа, когда, сколько окон было, на какой мс закончить
#[derive(Clone, Debug)]
pub struct Bounce {
    id: String,
    at: Instant,
    wins: usize,
    end: Option<f32>,
}

/// всё, что док помнит между кадрами
#[derive(Default)]
pub struct Live {
    /// закрыт ли док окнами, по мониторам (dock_recheck)
    covered: Vec<bool>,
    /// ряд значков: собирается по событиям (sync_dock), а не в каждом кадре
    pub items: Vec<Item>,
    /// сколько места вдоль края (0 — ещё не известно) и во сколько раз ужат переполненный ряд
    pub room: i32,
    fit: f32,
    pub bounce: Vec<Bounce>,
    pop: Option<(String, Instant)>,
    mag: std::cell::Cell<Mag>,
    pub drag: std::cell::RefCell<Option<Drag>>,
    /// фокус программы: сила в миг смены, к чему идёт, когда сменился
    focus: std::cell::RefCell<HashMap<String, (f32, bool, Instant)>>,
    urgent: std::cell::RefCell<HashMap<String, Instant>>,
    /// последняя подпись: где, что и когда курсор с неё ушёл
    tip: std::cell::RefCell<Option<(R, String, Option<Instant>)>>,
    /// чья программа окно: (app_id, pid) → id .desktop (поиск по сотням программ — один раз на окно)
    known: HashMap<(String, u32), String>,
    /// счётчики и ход дела от самих программ (com.canonical.Unity.LauncherEntry)
    pub badges: HashMap<String, Badge>,
}

/// счётчик на значке: непрочитанное (Telegram, почта) и ход дела 0..1 (загрузки)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Badge {
    /// имя на шине: ушёл процесс — ушёл и счётчик
    pub owner: String,
    pub count: Option<i64>,
    pub progress: Option<f32>,
    pub urgent: bool,
}

fn ms(t: Instant) -> f32 {
    t.elapsed().as_secs_f32() * 1000.0
}

/// 6x⁵ − 15x⁴ + 10x³: мягкий старт и мягкая остановка
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

fn out_quad(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x) * (1.0 - x)
}

/// программа окна: .desktop с тем же id, StartupWMClass, последний кусок id
pub fn app_for<'a>(apps: &'a [DApp], app_id: &str) -> Option<&'a DApp> {
    let low = app_id.to_lowercase();
    let tail = low.rsplit('.').next().unwrap_or(&low);
    apps.iter()
        .find(|a| a.id.to_lowercase() == low)
        .or_else(|| apps.iter().find(|a| !a.wm_class.is_empty() && a.wm_class.to_lowercase() == low))
        .or_else(|| apps.iter().find(|a| a.id.to_lowercase().rsplit('.').next() == Some(tail)))
        .or_else(|| apps.iter().find(|a| a.name.to_lowercase() == low))
}

/// окно, чей app_id ни с чем не сходится (сборки Discord, Electron): по исполняемому файлу процесса и Exec
fn app_by_exe(apps: &[DApp], pid: u32) -> Option<&DApp> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let base = exe.file_name()?.to_os_string();
    apps.iter().find(|a| {
        let Some(first) = icons::exec_argv(&a.exec).into_iter().next() else { return false };
        if base.to_string_lossy().eq_ignore_ascii_case(&a.id) {
            return true;
        }
        let p = std::path::Path::new(&first);
        if !p.is_absolute() {
            return p.file_name() == Some(base.as_os_str());
        }
        let Ok(c) = std::fs::canonicalize(p) else { return false };
        // запускалка в папке программы, а окно у бинарника там же глубже; общие bin — не в счёт
        c == exe || c.parent().is_some_and(|d| !d.ends_with("bin") && d.components().count() > 3 && exe.starts_with(d))
    })
}

fn known_key(w: &Win) -> (String, u32) {
    (w.app_id.clone(), w.pid.unwrap_or(0))
}

fn key_of(st: &State, w: &Win) -> String {
    if let Some(k) = st.dock.known.get(&known_key(w)) {
        return k.clone();
    }
    app_for(&st.apps, &w.app_id).or_else(|| w.pid.filter(|p| *p > 0).and_then(|p| app_by_exe(&st.apps, p))).map(|a| a.id.clone()).unwrap_or_else(|| w.app_id.clone())
}

/// закреплённые (по порядку) + открытые, сгруппированные по программе
fn items(st: &State) -> Vec<Item> {
    let mut wins: Vec<(String, &Win)> = st.niri.wins.iter().filter(|w| !w.app_id.is_empty()).map(|w| (key_of(st, w), w)).collect();
    wins.sort_by_key(|w| w.1.id);
    let item = |id: &str, pinned: bool, w: Option<&Win>| {
        let a = st.apps.iter().find(|a| a.id == id);
        Item {
            id: id.into(),
            name: a.map_or_else(|| id.to_string(), |a| a.name.clone()),
            icon: a.map_or_else(|| w.map_or_else(|| id.to_string(), |w| icons::icon_for(&st.apps, &w.app_id)), |a| a.icon.clone()),
            exec: a.map(|a| a.exec.clone()).unwrap_or_default(),
            terminal: a.is_some_and(|a| a.terminal),
            pinned,
            wins: vec![],
        }
    };
    // закреплённое, но не установленное — не показываем
    let mut out: Vec<Item> = st.set.dock_pins.iter().filter(|id| st.apps.iter().any(|a| a.id == **id) || wins.iter().any(|w| w.0 == **id)).map(|id| item(id, true, None)).collect();
    for (k, w) in wins {
        let i = match out.iter().position(|i| i.id == k) {
            Some(i) => i,
            None if !st.set.dock_running => continue,
            None => {
                out.push(item(&k, false, Some(w)));
                out.len() - 1
            }
        };
        out[i].wins.push(w.clone());
    }
    out
}

/// пересобрать ряд под `room` пикселей вдоль края
pub fn rebuild(st: &mut State, room: i32) {
    let live: Vec<((String, u32), String)> = st.niri.wins.iter().map(|w| (known_key(w), key_of(st, w))).collect();
    st.dock.known = live.into_iter().collect();
    let list = items(st);
    let has = |id: &String| list.iter().any(|i| i.id == *id);
    st.dock.focus.get_mut().retain(|id, _| has(id));
    st.dock.urgent.get_mut().retain(|id, _| has(id));
    st.dock.items = list;
    st.dock.room = room;
    // переполненный ряд ужимается целиком, как в macOS: значки мельче, но видны все
    let s = &st.set;
    let full = (slots(st) * (s.dock_size + s.dock_gap)).max(1) as f32;
    let extra = 2.0 * END + 3.0 * SEP;
    st.dock.fit = if full + extra <= room as f32 { 1.0 } else { ((room as f32 - extra).max(1.0) / full).clamp(0.3, 1.0) };
}

pub fn vertical(s: &Settings) -> bool {
    matches!(s.dock_side.as_str(), "left" | "right")
}

fn fit(st: &State) -> f32 {
    if st.dock.fit > 0.0 { st.dock.fit } else { 1.0 }
}

/// размер значка в покое с учётом ужатия
fn icon_px(st: &State) -> i32 {
    ((st.set.dock_size as f32 * fit(st)).round() as i32).max(12)
}

/// место значка вдоль ряда: значок и промежуток
fn cell(st: &State) -> i32 {
    icon_px(st) + (st.set.dock_gap as f32 * fit(st)).round() as i32
}

/// толщина панели: значок и поля с обеих сторон
fn thick(st: &State) -> i32 {
    icon_px(st) + 2 * st.set.dock_pad
}

/// число мест: запуск, программы, корзина
fn slots(st: &State) -> i32 {
    st.dock.items.len() as i32 + st.set.dock_launcher as i32 + st.set.dock_trash as i32
}

/// во сколько раз растёт значок под курсором (1 — не растёт)
fn zoom(st: &State) -> f32 {
    match st.set.dock_anim.as_str() {
        "wave" | "grow" => (st.set.dock_zoom as f32 / icon_px(st) as f32).max(1.0),
        _ => 1.0,
    }
}

/// на сколько мест в стороны расходится волна: «волна» захватывает соседей, остальное — только своё место
fn reach(st: &State) -> f32 {
    cell(st) as f32 * if st.set.dock_anim == "wave" { WAVE } else { 1.0 }
}

/// место под тень панели, не больше отступа от края экрана
fn shade_room(st: &State) -> i32 {
    let need = if !st.set.dock_shadow || st.set.dock_bg == "none" { 0 } else if look(&st.set.dock_shape).1 == Shadow::Soft { 12 } else { 4 };
    need.min(st.set.dock_margin)
}

/// сколько пикселей у края экрана занимает видимый док (панель + отступ от края)
pub fn reserve(st: &State) -> i32 {
    thick(st) + st.set.dock_margin
}

/// длина панели в покое
fn row_len(st: &State) -> i32 {
    if st.set.dock_fill {
        return (st.dock.room - 2 * st.set.dock_margin).max(120);
    }
    (places(st, None, &[]).1.round() as i32).max(thick(st))
}

/// докуда от края панели достают значки: выросший, подпрыгнувший или «щёлкнувший»
fn tallest(st: &State) -> i32 {
    let sz = icon_px(st) as f32;
    let lift = if st.set.dock_anim == "lift" { 8.0 } else { 0.0 };
    let top = (sz * zoom(st) * 1.05).max(sz * 1.42).max(sz + lift);
    (st.set.dock_pad + 2 + top.ceil() as i32).max(thick(st))
}

/// размер поверхности: длина вдоль края с запасом под волну, толщина — под рост значков и подпись
pub fn size(st: &State) -> (i32, i32) {
    let sz = icon_px(st) as f32;
    // волна cos² в сумме даёт не больше (k − 1) · размер · 3.6, один значок — (k − 1) · 1.3
    let grow = ((zoom(st) - 1.0) * sz * if st.set.dock_anim == "wave" { 3.6 } else { 1.3 }).ceil() as i32;
    let len = row_len(st) + if st.set.dock_fill { 0 } else { grow } + 24;
    let deep = shade_room(st) + tallest(st) + TIP_GAP;
    if vertical(&st.set) {
        (deep + if st.set.dock_labels { 200 } else { 4 }, len)
    } else {
        // док из пары значков уже подсказки: поверхность шире панели, иначе имя окна резалось (#75)
        (len.max(if st.set.dock_labels { TIP_W } else { 120 } + 4), deep + if st.set.dock_labels { TIP_H + 2 } else { 4 })
    }
}

/// панель в покое: по середине поверхности вдоль края, у края — с местом под тень
fn panel(st: &State, w: i32, h: i32) -> R {
    let (th, len, m) = (thick(st), row_len(st), shade_room(st));
    match st.set.dock_side.as_str() {
        "top" => R::new((w - len) / 2, m, len, th),
        "left" => R::new(m, (h - len) / 2, th, len),
        "right" => R::new(w - m - th, (h - len) / 2, th, len),
        _ => R::new((w - len) / 2, h - m - th, len, th),
    }
}

/// множитель на расстоянии d от курсора: cos² до края волны
fn wave_at(d: f32, reach: f32) -> f32 {
    if d >= reach {
        return 0.0;
    }
    (d / reach * std::f32::consts::FRAC_PI_2).cos().powi(2)
}

/// прыжок после запуска: дуга на 0.42 размера, 300 мс вверх и 300 вниз
fn bounce(st: &State, id: &str) -> f32 {
    let Some(b) = st.dock.bounce.iter().find(|b| b.id == id) else { return 0.0 };
    let t = ms(b.at) / speed(st);
    if b.end.is_some_and(|e| t >= e) {
        return 0.0;
    }
    let x = (t % 600.0) / 300.0 - 1.0;
    icon_px(st) as f32 * 0.42 * (1.0 - x * x)
}

/// отклик на щелчок: значок сжимается на миг и возвращается
fn pop(st: &State, id: &str) -> f32 {
    match &st.dock.pop {
        Some((p, t)) if p == id => 1.0 - 0.14 * (1.0 - (ms(*t) / speed(st) / 120.0 - 1.0).powi(2)).max(0.0),
        _ => 1.0,
    }
}

fn speed(st: &State) -> f32 {
    st.set.anim_speed.max(0.1)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tile {
    Launcher,
    App(usize),
    /// щель под значок, который тащат
    Gap,
    Trash,
}

/// место в ряду без увеличения: что стоит, черта ли перед ним, где начинается и какую долю места занимает
#[derive(Clone, Copy, Debug)]
struct Place {
    tile: Tile,
    sep: bool,
    at: f32,
    k: f32,
}

/// ряд: запуск, программы (без `skip` — вместо неё щели), корзина; и его длина с полями
fn places(st: &State, skip: Option<usize>, gaps: &[(Slot, f32)]) -> (Vec<Place>, f32) {
    let list = &st.dock.items;
    let rest: Vec<usize> = (0..list.len()).filter(|j| Some(*j) != skip).collect();
    let mut seq: Vec<(Tile, Option<bool>, f32)> = vec![];
    if st.set.dock_launcher {
        seq.push((Tile::Launcher, None, 1.0));
    }
    for r in 0..=rest.len() {
        for side in [true, false] {
            // закрывшаяся щель не в счёт: пустая держала бы лишнюю черту
            seq.extend(gaps.iter().filter(|((g, s), f)| *g == r && *s == side && *f > 0.001).map(|(_, f)| (Tile::Gap, Some(side), *f)));
        }
        if let Some(&j) = rest.get(r) {
            seq.push((Tile::App(j), Some(list[j].pinned), 1.0));
        }
    }
    if st.set.dock_trash {
        seq.push((Tile::Trash, None, 1.0));
    }
    let c = cell(st) as f32;
    let mut at = END;
    let mut out: Vec<Place> = Vec::with_capacity(seq.len());
    for (i, &(tile, side, k)) in seq.iter().enumerate() {
        let prev = i.checked_sub(1).map(|p| seq[p]);
        let sep = prev.is_some_and(|p| p.0 == Tile::Launcher || tile == Tile::Trash || (st.set.dock_sep && side == Some(false) && p.1 == Some(true)));
        at += if sep { SEP } else { 0.0 };
        out.push(Place { tile, sep, at, k });
        at += c * k;
    }
    (out, at + END)
}

/// куда встанет значок `j`, если отпустить его в точке `m` вдоль ряда (от начала ряда без щели)
fn slot_for(st: &State, j: usize, m: f32) -> Slot {
    let list = &st.dock.items;
    let c = cell(st) as f32;
    let (row, _) = places(st, Some(j), &[]);
    let apps: Vec<(usize, f32)> = row.iter().filter_map(|p| if let Tile::App(k) = p.tile { Some((k, p.at)) } else { None }).collect();
    let pins = apps.iter().filter(|a| list[a.0].pinned).count();
    let lead = END + if st.set.dock_launcher { c + SEP } else { 0.0 };
    let pin_end = if pins > 0 { apps[pins - 1].1 + c } else { lead };
    let mut best = ((pins, true), f32::MAX);
    let mut add = |slot: Slot, at: f32| {
        let d = (at + c / 2.0 - m).abs();
        if d < best.1 {
            best = (slot, d);
        }
    };
    for (g, a) in apps.iter().take(pins).enumerate() {
        add((g, true), a.1);
    }
    add((pins, true), pin_end);
    // к просто открытым — на своё место: там порядок задают окна, а не док
    if st.set.dock_running && !list[j].wins.is_empty() {
        let first = |k: usize| list[k].wins.iter().map(|w| w.id).min().unwrap_or(0);
        let g = pins + apps[pins..].iter().filter(|a| first(a.0) < first(j)).count();
        add((g, false), apps.get(g).map_or_else(|| apps.last().map_or(lead, |a| a.1 + c), |a| a.1).max(pin_end + SEP));
    }
    best.0
}

/// узкий переход между двумя поднятыми соседями: курсор, идущий над панелью, не проваливается в щель
fn seam(side: &str, panel: R, a: R, b: R) -> Option<R> {
    let vert = matches!(side, "left" | "right");
    let (from, to, mut lo, mut hi) = if vert { (a.bottom(), b.y, a.x.max(b.x), a.right().min(b.right())) } else { (a.right(), b.x, a.y.max(b.y), a.bottom().min(b.bottom())) };
    match side {
        "left" => lo = lo.max(panel.right()),
        "right" => hi = hi.min(panel.x),
        "top" => lo = lo.max(panel.bottom()),
        _ => hi = hi.min(panel.y),
    }
    (to > from && hi > lo).then(|| if vert { R::new(lo, from, hi - lo, to - from) } else { R::new(from, lo, to - from, hi - lo) })
}

/// рисует док; `owner` — живой, а не уходящий (состояние наведения ведёт только он), `painted` — зоны
/// прошлого кадра: курсор ловят панель и значки, а не прозрачный запас вокруг
pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32, owner: bool, painted: &[Zone]) {
    let t = ui.t;
    let s = &st.set;
    let vert = vertical(s);
    let side = s.dock_side.as_str();
    let base = panel(st, w, h);
    let (list, c, sz, k) = (&st.dock.items, cell(st) as f32, icon_px(st), zoom(st));
    let (anim, speed) = (s.anim(), speed(st));
    let local = ui.ptr.map(|(x, y)| (x as f32 - ui.cv.ox as f32, y as f32 - ui.cv.oy as f32));
    let along = |p: (f32, f32)| if vert { p.1 } else { p.0 };
    let (b0, blen) = if vert { (base.y as f32, base.h as f32) } else { (base.x as f32, base.w as f32) };

    // ── протяжка: куда встанет значок ──
    let dj = st.dock.drag.borrow().as_ref().and_then(|d| list.iter().position(|i| i.id == d.id));
    if let (Some(j), Some(p), true) = (dj, local, owner) {
        let away = match side {
            "top" => p.1 - base.y as f32,
            "left" => p.0 - base.x as f32,
            "right" => base.right() as f32 - p.0,
            _ => base.bottom() as f32 - p.1,
        };
        let near = away < (thick(st) + sz.max(24)) as f32 && along(p) > b0 - c && along(p) < b0 + blen + c;
        // ряд со щелью той же длины, что и в покое, — начало у него то же
        let start = b0 + (blen - (places(st, Some(j), &[]).1 + c)) / 2.0;
        let to = near.then(|| slot_for(st, j, along(p) - start));
        if let Some(d) = st.dock.drag.borrow_mut().as_mut() {
            d.aim(to, speed, anim);
        }
    }
    let gaps: Vec<(Slot, f32)> = match (dj, st.dock.drag.borrow().as_ref()) {
        (Some(_), Some(d)) => {
            ui.anim |= anim && d.gaps.iter().any(|g| (g.now(speed, anim) - g.to).abs() > 0.001);
            d.gaps.iter().map(|g| (g.slot, g.now(speed, anim))).collect()
        }
        _ => vec![],
    };
    let (row, rest_len) = places(st, dj, &gaps);

    // ── волна под курсором ──
    let ptr = ui.ptr.filter(|(x, y)| owner && painted.iter().any(|z| z.r.contains(*x, *y))).and(local);
    let on = ptr.is_some() && st.menu.is_none() && dj.is_none() && s.dock_anim != "none";
    let mut mag = st.dock.mag.get();
    if owner {
        if on != mag.on {
            mag = Mag { on, at: Instant::now(), from: if anim { mag.amount(speed) } else { 0.0 }, ..mag };
        }
        if let Some(p) = ptr {
            // от начала ряда в покое: растущие значки не двигают точку отсчёта и не раскачивают сами себя
            mag.m = along(p) - b0 - (blen - rest_len) / 2.0;
        }
        st.dock.mag.set(mag);
    }
    let amount = if anim { mag.amount(speed) } else if mag.on { 1.0 } else { 0.0 };
    ui.anim |= anim && (amount - if mag.on { 1.0 } else { 0.0 }).abs() > 0.001;
    let wave: Vec<f32> = row.iter().map(|p| wave_at((mag.m - p.at - c * p.k / 2.0).abs(), reach(st)) * amount).collect();
    let live: f32 = rest_len + wave.iter().zip(&row).map(|(v, p)| sz as f32 * (k - 1.0) * v * p.k).sum::<f32>();

    // ── панель ── (растёт вместе с рядом; во всю ширину — стоит на месте)
    let row0 = b0 + (blen - live) / 2.0;
    let p = if s.dock_fill {
        base
    } else {
        let (a, b) = (row0.round() as i32, (row0 + live).round() as i32);
        if vert { R::new(base.x, a, base.w, b - a) } else { R::new(a, base.y, b - a, base.h) }
    };
    panel_bg(&mut ui.cv, &t, s, p, &s.dock_shape, s.dock_radius);
    if crate::festive::on(st) && s.dock_bg != "none" {
        // «квадратная» — без скругления, у остальных снег начинается там, где кончается угол
        let rad = if look(&s.dock_shape).0 == "square" { 0 } else { s.dock_radius.clamp(0, p.w.min(p.h) / 2) };
        crate::festive::cap(ui, p, rad);
    }
    ui.zone(p, Act::DockBg, Cur::Default);

    let mut tip: Option<(R, String)> = None;
    let mut prev: Option<R> = None;
    let mut x = row0;
    for (i, pl) in row.iter().enumerate() {
        x += if i == 0 { pl.at } else { 0.0 };
        if pl.sep {
            separator(&mut ui.cv, &t, p, x.round() as i32 + if i == 0 { 0 } else { 4 }, vert);
            x += SEP;
        }
        let span = (c + sz as f32 * (k - 1.0) * wave[i]) * pl.k;
        let (a0, a1) = (x.round() as i32, (x + span).round() as i32);
        let mid = x + span / 2.0;
        x += span;
        // место — живое, на всю толщину панели: по нему щёлкают и его подсвечивают
        let r = if vert { R::new(p.x, a0, p.w, a1 - a0) } else { R::new(a0, p.y, a1 - a0, p.h) };
        let (id, act) = match pl.tile {
            Tile::Gap => {
                // куда встанет: пустая рамка по размеру значка
                if pl.k > 0.6 {
                    let q = sz - 4;
                    let m = mid.round() as i32 - q / 2;
                    let g = if vert { R::new(p.x + (p.w - q) / 2, m, q, q) } else { R::new(m, p.y + (p.h - q) / 2, q, q) };
                    ui.cv.pxbox(g, &BoxStyle::new(t.selection.alpha(0.35), t.border));
                }
                continue;
            }
            Tile::Launcher => ("\0launcher", Act::DockLauncher),
            Tile::Trash => ("\0trash", Act::DockTrash),
            Tile::App(j) => (list[j].id.as_str(), Act::DockItem(list[j].id.clone())),
        };
        let badge = st.dock.badges.get(id);
        let urgent = matches!(pl.tile, Tile::App(j) if list[j].wins.iter().any(|w| w.urgent)) || badge.is_some_and(|b| b.urgent);
        let hop = urgent_hop(st, id, urgent, owner);
        ui.anim |= urgent && s.dock_urgent && anim;
        let lift = if s.dock_anim == "lift" { 8.0 * wave[i] } else { 0.0 };
        let up = if anim { bounce(st, id).max(hop).max(lift) } else { lift };
        let isz = sz as f32 * (1.0 + (k - 1.0) * wave[i]) * if anim { pop(st, id) } else { 1.0 };
        // низ значка стоит у края на поле панели (+2: место под метки окон), растёт он от края
        let off = s.dock_pad as f32 + if s.dock_marks == "none" { 0.0 } else { 2.0 } + up;
        let a = mid - isz / 2.0;
        let (fx, fy) = match side {
            "top" => (a, p.y as f32 + off),
            "left" => (p.x as f32 + off, a),
            "right" => (p.right() as f32 - off - isz, a),
            _ => (a, p.bottom() as f32 - off - isz),
        };
        let ic = R::new(fx.round() as i32, fy.round() as i32, isz.round() as i32, isz.round() as i32);
        if mag.on {
            if let Some(q) = prev.and_then(|b| seam(side, p, b, ic)) {
                ui.zone(q, Act::DockBg, Cur::Default);
            }
        }
        prev = Some(ic);
        // над панелью ловит только сам поднятый значок, а не пустота по бокам от него
        if r.inter(&ic) != ic {
            ui.zone(ic, act.clone(), Cur::Pointer);
        }
        ui.zone(r, act, Cur::Pointer);
        let hov = dj.is_none() && st.menu.is_none() && ptr.is_some_and(|(x, y)| r.contains(x as f64, y as f64) || ic.contains(x as f64, y as f64));
        match pl.tile {
            Tile::Gap => {}
            Tile::Launcher => {
                let open = hov || st.modal == Some(crate::app::Modal::Launcher);
                let q = (ic.w / 2 - 3).max(4);
                let o = (ic.w - 2 * q - 3) / 2;
                for n in 0..4 {
                    let col = if n == 0 || open { t.red } else { t.dim };
                    ui.cv.pxbox(R::new(ic.x + o + (n % 2) * (q + 3), ic.y + o + (n / 2) * (q + 3), q, q), &BoxStyle::new(col, CLEAR).bevel(true));
                }
                if hov {
                    tip = Some((ic, crate::i18n::tr("программы").to_string()));
                }
            }
            Tile::Trash => {
                let q = (ic.w / 9).max(2);
                let ti = R::new(ic.x + (ic.w - 7 * q) / 2, ic.y + (ic.h - 7 * q) / 2, 7 * q, 7 * q);
                ui.cv.icon(if st.trash_full { "litter" } else { "trash" }, ti.x, ti.y, q, if hov { t.ember } else { t.text_dim });
                if hov {
                    tip = Some((ic, crate::i18n::tr("корзина").to_string()));
                }
            }
            Tile::App(j) => {
                let it = &list[j];
                let f = focus_k(st, &it.id, it.focused(), owner);
                ui.anim |= anim && (f - if it.focused() { 1.0 } else { 0.0 }).abs() > 0.001;
                // подсветка — размером с место в покое, у края: с волной не прыгает
                let hl = {
                    let half = (c as i32 / 2 - 2).min(sz / 2 + 5);
                    let m = mid.round() as i32;
                    if vert { R::new(p.x + 3, m - half, p.w - 6, half * 2) } else { R::new(m - half, p.y + 3, half * 2, p.h - 6) }
                };
                if f > 0.0 && s.dock_bg != "none" {
                    ui.cv.pxbox(hl, &BoxStyle::new(t.selection.alpha(0.5 * f), t.border.fade(0.6 * f)));
                }
                if hov && k <= 1.0 && s.dock_bg != "none" {
                    ui.cv.pxbox(hl, &BoxStyle::new(t.surface_hi.alpha(0.7), CLEAR));
                }
                let dim = !it.wins.is_empty() && it.wins.iter().all(|w| st.niri.is_min(w));
                icon(ui, st, &it.icon, (fx, fy), isz, if dim { 0.5 } else { 1.0 });
                let n = it.wins.len().min(3) as i32;
                if n > 0 {
                    marks(&mut ui.cv, &t, s, p, mid.round() as i32, n, f, urgent, dim);
                }
                if let Some(b) = badge.filter(|_| s.dock_badges) {
                    draw_badge(ui, s, b, ic);
                }
                if hov && s.dock_labels {
                    let one = it.wins.len() == 1 && !it.wins[0].title.is_empty();
                    tip = Some((ic, if one { it.wins[0].title.clone() } else { it.name.clone() }));
                }
            }
        }
    }
    if s.dock_labels {
        tooltip(ui, st, (w, h), tip, owner);
    }
    ui.anim |= anim && (!st.dock.bounce.is_empty() || st.dock.pop.as_ref().is_some_and(|p| ms(p.1) < 260.0 * speed));
}

/// значок программы в дробном месте. Пиксельный растёт из своей же сетки — клетки крупнее, рисунок тот
/// же; обычный берётся из крупного исходника
fn icon(ui: &mut Ui, st: &State, name: &str, at: (f32, f32), isz: f32, alpha: f32) {
    let sz = icon_px(st);
    let big = (sz as f32 * zoom(st)).ceil() as i32;
    let still = (isz - sz as f32).abs() < 0.01;
    // крупный исходник — ещё в покое: его загрузка иначе пришлась бы на первый кадр наведения
    if !st.set.icon_pixel && still && big > sz {
        let _ = ui.ic.app(name, big);
    }
    let src = if st.set.icon_pixel || still { sz } else { big };
    let Some(img) = ui.ic.app(name, src) else { return };
    if still && img.w == sz && at.0.fract() == 0.0 && at.1.fract() == 0.0 {
        return ui.cv.image(&img, at.0 as i32, at.1 as i32, alpha);
    }
    if still {
        return ui.cv.image(&img, at.0.round() as i32, at.1.round() as i32, alpha);
    }
    let m = img.w.max(img.h).max(1) as f32;
    let (iw, ih) = (isz * img.w as f32 / m, isz * img.h as f32 / m);
    ui.cv.image_smooth_at(&img, (at.0 + (isz - iw) / 2.0, at.1 + (isz - ih) / 2.0), (iw, ih), alpha);
}

/// черта между частями ряда: в пиксельном виде — пунктир клетками, в гладком — тонкая линия
fn separator(cv: &mut Canvas, t: &Theme, p: R, at: i32, vert: bool) {
    let (len, from) = if vert { (p.w, p.x) } else { (p.h, p.y) };
    if cv.style.smooth {
        return cv.fill(if vert { R::new(from + 10, at, len - 20, 1) } else { R::new(at, from + 10, 1, len - 20) }, t.border);
    }
    let n = ((len - 20) / 6).max(1);
    let o = from + (len - (n * 6 - 4)) / 2;
    for i in 0..n {
        cv.fill(if vert { R::new(o + i * 6, at - 1, 2, 2) } else { R::new(at - 1, o + i * 6, 2, 2) }, t.border);
    }
}

/// подпись над значком: сразу под курсором, а ушёл — тает на прежнем месте
fn tooltip(ui: &mut Ui, st: &State, (w, h): (i32, i32), tip: Option<(R, String)>, owner: bool) {
    let mut last = st.dock.tip.borrow_mut();
    let mut a = 1.0;
    if let Some((r, s)) = tip {
        *last = Some((r, s, None));
    } else {
        if let (Some(l), true) = (last.as_mut(), owner) {
            l.2.get_or_insert_with(Instant::now);
        }
        a = last.as_ref().and_then(|l| l.2).map_or(0.0, |t| 1.0 - ms(t) / (110.0 * speed(st)));
        if a <= 0.0 || !st.set.anim() || st.dock.drag.borrow().is_some() {
            *last = None;
            return;
        }
        ui.anim = true;
    }
    let Some((r, s, _)) = last.as_ref() else { return };
    let max = if vertical(&st.set) { w - r.right().min(w - r.x) - TIP_GAP - 2 } else { w };
    let tw = (ui.w(PX, s).min(260) + 18).min(max.max(40));
    let (cx, cy) = ((r.x + r.w / 2 - tw / 2).clamp(0, (w - tw).max(0)), (r.y + (r.h - TIP_H) / 2).clamp(0, (h - TIP_H).max(0)));
    let tr = match st.set.dock_side.as_str() {
        "top" => R::new(cx, r.bottom() + TIP_GAP, tw, TIP_H),
        "left" => R::new(r.right() + TIP_GAP + 2, cy, tw, TIP_H),
        "right" => R::new((r.x - tw - TIP_GAP - 2).max(0), cy, tw, TIP_H),
        _ => R::new(cx, (r.y - TIP_H - TIP_GAP).max(0), tw, TIP_H),
    };
    let o = ui.cv.opacity;
    ui.cv.opacity = o * a;
    label(ui, &st.set.dock_label_style, tr, s);
    ui.cv.opacity = o;
}

/// подпись значка в заданном виде (им же рисуется образец в настройках)
pub fn label(ui: &mut Ui, style: &str, tr: R, s: &str) {
    let t = ui.t;
    let inner = R::new(tr.x + 9, tr.y, tr.w - 14, tr.h);
    match style {
        "plain" => {
            ui.text_in(PX, R::new(inner.x + 2, inner.y + 2, inner.w, inner.h), s, t.bg.alpha(0.85));
        }
        "round" => ui.cv.stepped(tr, 2, tr.h / 2, &BoxStyle::new(t.panel.alpha(0.97), t.border)),
        _ => ui.cv.pxbox(tr, &BoxStyle::new(t.panel.alpha(0.97), t.red)),
    }
    ui.text_in(PX, inner, s, t.text);
}

/// цифры счётчика клетками 3×5: крупность — как у пиксельных значков, от шрифта шелла не зависит
const GLYPHS: [[u8; 5]; 11] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
    // плюс: «99+»
    [0b000, 0b010, 0b111, 0b010, 0b000],
];

/// счётчик в углу значка и шкала хода дела по его низу
fn draw_badge(ui: &mut Ui, s: &Settings, b: &Badge, ic: R) {
    let t = ui.t;
    if let Some(v) = b.progress {
        let r = R::new(ic.x + 2, ic.bottom() - 8, ic.w - 4, 6);
        ui.cv.fill(r, t.bg.alpha(0.9));
        let n = (r.w - 2) / 4;
        let on = (n as f32 * v.clamp(0.0, 1.0)).round() as i32;
        for i in 0..n {
            ui.cv.fill(R::new(r.x + 1 + i * 4, r.y + 1, 3, 4), if i < on { t.ember } else { t.surface_hi });
        }
    }
    let Some(n) = b.count.filter(|n| *n > 0) else { return };
    let txt = if n > 99 { "99+".to_string() } else { n.to_string() };
    if ui.cv.style.smooth {
        let w = (ui.w(PX, &txt) + 8).max(16);
        let r = R::new(ic.right() - w + 5, ic.y - 4, w, 16);
        ui.cv.pxbox(r, &BoxStyle::new(t.red, t.bg));
        ui.text_center(PX, r, &txt, crate::theme::contrast_fg(t.red));
        return;
    }
    let q = if ic.w >= 56 { 3 } else { 2 };
    let (w, h) = ((txt.len() as i32 * 4 + 3) * q, 7 * q);
    let r = R::new(ic.right() - w + q, ic.y - q, w, h);
    // вырез в клетку вокруг: счётчик лежит отдельно от значка, а не сливается с ним
    for g in [R::new(r.x - q, r.y, w + 2 * q, h), R::new(r.x, r.y - q, w, h + 2 * q)] {
        ui.cv.erase(g);
        if s.dock_bg != "none" {
            ui.cv.fill(g, if s.dock_bg == "solid" { t.panel } else { t.glass_bg() }.fade(s.dock_opacity));
        }
    }
    // углы срезаны на клетку, нижний ряд темнее — как у клеток значка
    ui.cv.fill(R::new(r.x + q, r.y, w - 2 * q, q), t.ember);
    ui.cv.fill(R::new(r.x, r.y + q, w, h - 2 * q), t.ember);
    ui.cv.fill(R::new(r.x + q, r.bottom() - q, w - 2 * q, q), t.ember.lerp(t.blood, 0.6));
    let ink = crate::theme::contrast_fg(t.ember);
    for (i, c) in txt.bytes().enumerate() {
        let g = GLYPHS[if c.is_ascii_digit() { (c - b'0') as usize } else { 10 }];
        for (j, row) in g.iter().enumerate() {
            for k in (0..3).filter(|k| row >> (2 - k) & 1 == 1) {
                ui.cv.fill(R::new(r.x + (2 + i as i32 * 4 + k) * q, r.y + (1 + j as i32) * q, q, q), ink);
            }
        }
    }
}

/// форма углов и тень панели: «как в теме» берёт их у стиля шелла
fn look(shape: &str) -> (&'static str, Shadow) {
    let st = yami_px::style::current();
    match shape {
        "notch" => ("notch", Shadow::Hard),
        "steps" => ("steps", Shadow::Hard),
        "round" => ("round", Shadow::Soft),
        "square" => ("square", st.shadow),
        _ => match st.corners {
            Corners::Round => ("round", st.shadow),
            Corners::Square => ("square", st.shadow),
            Corners::Notch => ("steps", st.shadow),
        },
    }
}

/// фон панели по настройкам: стекло темы, сплошной или без фона; углы, рамка, тень, размытие под ней
pub fn panel_bg(cv: &mut Canvas, t: &Theme, s: &Settings, p: R, shape: &str, radius: i32) {
    if s.dock_bg == "none" {
        return;
    }
    let fill = if s.dock_bg == "solid" { t.panel } else { t.glass_bg() }.fade(s.dock_opacity);
    let (shape, shadow) = look(shape);
    let line = if s.dock_border { t.border } else { CLEAR };
    let mut b = BoxStyle::new(fill, line).shadow(if s.dock_shadow { 4 } else { 0 });
    let (style, before) = (cv.style, cv.blur.len());
    let rad = radius.clamp(0, p.w.min(p.h) / 2);
    let glass = s.dock_blur && fill.a() < 255;
    match shape {
        "steps" => {
            if glass && !s.dock_shadow {
                cv.blur_stepped(p, 2, rad);
            }
            cv.stepped(p, 2, rad, &b);
        }
        _ => {
            cv.style.shadow = shadow;
            cv.style.corners = match shape {
                "round" => Corners::Round,
                "square" => Corners::Square,
                _ => Corners::Notch,
            };
            cv.style.radius = rad as u8;
            // фаска — квадратная клетка в углу: крупнее 4 px она уже выглядит дырой
            b.notch = if shape == "round" { 2 } else { (rad / 3).clamp(2, 4) };
            if glass && !s.dock_shadow {
                cv.blur_rect(p, b.notch);
            }
            cv.pxbox(p, &b);
            cv.style = style;
        }
    }
    // плашка с тенью сама просит размытие под собой: выключено в настройках — убрать
    if !glass {
        cv.blur.truncate(before);
    }
}

/// сила фокуса программы 0..1: сменился фокус — метка перетекает, а не прыгает
fn focus_k(st: &State, id: &str, focused: bool, owner: bool) -> f32 {
    let to = if focused { 1.0 } else { 0.0 };
    if !st.set.anim() {
        return to;
    }
    let mut m = st.dock.focus.borrow_mut();
    let now = |e: &(f32, bool, Instant)| e.0 + (if e.1 { 1.0 } else { 0.0 } - e.0) * smooth(ms(e.2) / (200.0 * speed(st)));
    // впервые видим — сразу в нужном виде: при запуске шелла ничего не мигает
    let (k, fresh) = match m.get(id) {
        None => (to, true),
        Some(e) => (now(e), e.1 != focused),
    };
    if fresh && owner {
        m.insert(id.to_string(), (k, focused, Instant::now()));
    }
    k
}

/// программа просит внимания: два мягких подскока и пауза, круг 1.4 с
fn urgent_hop(st: &State, id: &str, urgent: bool, owner: bool) -> f32 {
    let mut m = st.dock.urgent.borrow_mut();
    if !urgent {
        if owner {
            m.remove(id);
        }
        return 0.0;
    }
    if owner && !m.contains_key(id) {
        m.insert(id.to_string(), Instant::now());
    }
    let Some(t) = m.get(id).filter(|_| st.set.dock_urgent) else { return 0.0 };
    let x = (ms(*t) / speed(st)) % 1400.0;
    let arc = |x: f32| (x.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
    icon_px(st) as f32 * if x < 320.0 { 0.2 * arc(x / 320.0) } else { 0.1 * arc((x - 320.0) / 240.0) }
}

/// метки окон у края панели: квадратик на окно, точка или черта. `f` — сила фокуса: форма и цвет перетекают
#[allow(clippy::too_many_arguments)]
pub fn marks(cv: &mut Canvas, t: &Theme, s: &Settings, p: R, mid: i32, n: i32, f: f32, urgent: bool, dim: bool) {
    let col = if urgent { t.warn } else { if dim { t.text_faint } else { t.red }.lerp(t.ember, f) };
    let edge = ((s.dock_pad - 4) / 2 - 1).clamp(2, 6);
    let grow = |a: i32, b: i32| (a as f32 + (b - a) as f32 * f).round() as i32;
    let bar = |cv: &mut Canvas, from: i32, len: i32, th: i32, c: C| {
        cv.dot_mark(
            match s.dock_side.as_str() {
                "top" => R::new(from, p.y + edge, len, th),
                "left" => R::new(p.x + edge, from, th, len),
                "right" => R::new(p.right() - edge - th, from, th, len),
                _ => R::new(from, p.bottom() - edge - th, len, th),
            },
            c,
        )
    };
    match s.dock_marks.as_str() {
        "none" => {}
        "dot" => {
            let len = grow(4, 8);
            bar(cv, mid - len / 2, len, 4, col);
        }
        "line" => {
            let len = grow(10, 20);
            bar(cv, mid - len / 2, len, 2, col);
        }
        _ => {
            // квадратики съезжаются к середине и сливаются в черту
            let (total, len) = (n * 4 + (n - 1) * 3, 14);
            // круглые точки, съехавшись, остались бы цепочкой: в гладком виде итог — одна черта
            if cv.style.smooth && f >= 1.0 {
                return bar(cv, mid - len / 2, len, 4, col);
            }
            for i in 0..n {
                let (a, w) = (mid - total / 2 + i * 7, 4);
                let (b, bw) = (mid - len / 2 + i * len / n, (i + 1) * len / n - i * len / n);
                let x = grow(a, b);
                bar(cv, x, grow(a + w, b + bw) - x, 4, col);
            }
        }
    }
}

/// значок, который тащат: своя поверхность, курсор — у нижнего края значка
pub fn draw_drag(ui: &mut Ui, st: &State, w: i32, h: i32) {
    let Some((name, away)) = st.dock.drag.borrow().as_ref().map(|d| (d.icon.clone(), d.target.is_none())) else { return };
    let sz = icon_px(st) as f32;
    let isz = sz * 1.15;
    icon(ui, st, &name, ((w as f32 - isz) / 2.0, (h as f32 - isz) / 2.0), isz, if away { 0.55 } else { 1.0 });
    // унесли от дока: крестик — отпустить значит открепить
    if away {
        let r = R::new(w - 20, 2, 18, 18);
        ui.cv.pxbox(r, &BoxStyle::new(ui.t.red, ui.t.bg));
        let c = crate::theme::contrast_fg(ui.t.red);
        ui.cv.icon("close", r.x + 2, r.y + 2, 2, c);
    }
}

fn drag_box(st: &State) -> i32 {
    (icon_px(st) as f32 * 1.15).ceil() as i32 + 16
}

/// двухпиксельный ловец у края нужен, пока док скрыт или курсор ещё идёт от края к панели
fn needs_edge(pinned: bool, hover: bool, existing: bool, over_dock: bool) -> bool {
    !pinned && (!hover || (existing && !over_dock))
}

impl App {
    /// виден ли док сам по себе, без курсора у края
    fn dock_pinned(&self, out: &str) -> bool {
        match self.st.set.dock_hide.as_str() {
            "never" => true,
            "smart" => !self.dock_covered(out),
            _ => false,
        }
    }

    /// лежит ли на месте дока окно: из раскладки — всегда, плавающее — только если правда задевает
    fn dock_covered(&self, out: &str) -> bool {
        let Some(ws) = self.st.niri.active_ws(out) else { return false };
        let ((ow, oh), long, deep) = (self.output_size(out), row_len(&self.st), reserve(&self.st));
        let r = match self.st.set.dock_side.as_str() {
            "top" => R::new((ow - long) / 2, 0, long, deep),
            "left" => R::new(0, (oh - long) / 2, deep, long),
            "right" => R::new(ow - deep, (oh - long) / 2, deep, long),
            _ => R::new((ow - long) / 2, oh - deep, long, deep),
        };
        self.st.niri.windows_on(ws.id).iter().any(|w| match w.layout.pos {
            Some((x, y)) if w.floating && !w.fullscreen => !R::new(x as i32, y as i32, w.layout.size.0 as i32, w.layout.size.1 as i32).inter(&r).empty(),
            _ => true,
        })
    }

    /// окна подвинули (событие приходит на каждый шаг мыши): док трогаем, только если он открылся или закрылся
    pub fn dock_recheck(&mut self) {
        if self.st.set.dock && self.st.set.dock_hide == "smart" {
            let now: Vec<bool> = self.output_names().iter().map(|o| self.dock_covered(o)).collect();
            if now != self.st.dock.covered {
                self.st.dock.covered = now;
                self.sync_dock();
            }
        }
    }

    fn dock_anchor(&self) -> Anchor {
        match self.st.set.dock_side.as_str() {
            "top" => Anchor::TOP,
            "left" => Anchor::LEFT,
            "right" => Anchor::RIGHT,
            _ => Anchor::BOTTOM,
        }
    }

    fn dock_drop_surfaces(&mut self) {
        self.dock_drag_reset();
        for k in [SKind::Dock, SKind::DockEdge] {
            for id in self.find(&k) {
                self.destroy(id);
            }
        }
    }

    /// монитор дока: выбранный в dockOutput (если он сейчас есть), иначе — за фокусом
    fn dock_out(&self) -> String {
        let want = self.st.set.dock_output.as_str();
        if !want.is_empty() && self.output_names().iter().any(|n| n == want) {
            return want.to_string();
        }
        self.focus_out()
    }

    /// поверхности дока и полоски-ловца у края — по настройкам и окнам
    pub fn sync_dock(&mut self) {
        let out = self.dock_out();
        // под оверлеем скриншота док не убираем: оверлей его и так закрывает, а пересоздание после
        // снимка двигало окна (исключённая зона) и заново проявляло док
        if !self.st.set.dock || self.st.locked || out.is_empty() {
            self.dock_drop_surfaces();
            self.st.dock.items.clear();
            return;
        }
        let moved = [SKind::Dock, SKind::DockEdge].iter().flat_map(|k| self.find(k)).any(|id| self.surfs.get(&id).is_some_and(|s| s.output != out));
        // пока значок тащат, ряд и размер стоят: иначе места поехали бы под рукой
        if self.st.dock.drag.borrow().is_some() && !moved {
            return;
        }
        if moved {
            self.dock_drop_surfaces();
        }
        // зовётся на каждое событие niri: корзину смотрим, только если док её показывает
        if self.st.set.dock_trash {
            self.st.trash_full = crate::desktop::trash_has_files();
        }
        let (ow, oh) = self.output_size(&out);
        // место бара (он может быть у любого края и плавать с отступом): док по середине экрана не должен до него дотянуться
        let (bt, br, bb, bl) = self.bar_reserve(&out);
        let vert = vertical(&self.st.set);
        let zoned = self.st.set.dock_hide == "never";
        let (full, taken) = if vert { (oh, if zoned { bt + bb } else { 2 * bt.max(bb) }) } else { (ow, if zoned { bl + br } else { 2 * bl.max(br) }) };
        rebuild(&mut self.st, full - taken);
        let pinned = self.dock_pinned(&out);
        let (w, h) = size(&self.st);
        let (w, h) = if vert { (w, h.min(full - taken)) } else { (w.min(full - taken), h) };
        let anchor = self.dock_anchor();
        let side = self.st.set.dock_side.clone();
        // бар у того же края: док и его полоса — за ним. С исключённой зоной композитор ставит док за баром сам
        let edge_at = |v: i32, bars: bool| {
            let bar = |b: i32| if bars { v + b } else { v };
            match side.as_str() {
                "top" => (bar(bt), 0, 0, 0),
                "left" => (0, 0, 0, bar(bl)),
                "right" => (0, bar(br), 0, 0),
                _ => (0, 0, bar(bb), 0),
            }
        };
        let dock = self.find(&SKind::Dock).into_iter().next();
        let edge = self.find_on(&SKind::DockEdge, &out);
        let over_dock = dock.is_some_and(|id| self.ptr.is_some_and(|p| p.0 == id));
        if needs_edge(pinned, self.st.dock_hover, edge.is_some(), over_dock) {
            let (size, m) = (if vert { (2, h) } else { (w, 2) }, edge_at(0, true));
            match edge {
                Some(id) => self.dock_place(id, &side, size, m, -1),
                None => {
                    let id = self.mk(SKind::DockEdge, &out, Layer::Top, "yami-dock-edge", anchor, size, m, -1, KeyboardInteractivity::None);
                    self.dock_place(id, &side, size, m, -1);
                }
            }
        } else if let Some(id) = edge {
            self.destroy(id);
        }
        if !pinned && !self.st.dock_hover {
            if let Some(id) = dock {
                self.close(id);
            }
            return;
        }
        // layer-shell сам прибавляет отступ к исключённой зоне: в ней только панель и место под тень
        let shade = shade_room(&self.st);
        let excl = if zoned { thick(&self.st) + shade } else { -1 };
        let m = edge_at(self.st.set.dock_margin - shade, !zoned);
        match dock {
            Some(id) => self.dock_place(id, &side, (w, h), m, excl),
            None => {
                let id = self.mk(SKind::Dock, &out, Layer::Top, "yami-dock", anchor, (w, h), m, excl, KeyboardInteractivity::None);
                let p = panel(&self.st, w, h);
                if let Some(s) = self.surfs.get_mut(&id) {
                    s.input = Some(vec![p]);
                }
                self.dock_place(id, &side, (w, h), m, excl);
            }
        }
    }

    /// размер, отступы и исключённая зона поверхности дока — композитору, только если сменились
    fn dock_place(&mut self, id: u32, side: &str, (w, h): (i32, i32), m: (i32, i32, i32, i32), excl: i32) {
        let anchor = self.dock_anchor();
        let Some(s) = self.surfs.get_mut(&id) else { return };
        let key = format!("{side}:{w}:{h}:{m:?}:{excl}");
        if s.anchor_side != key {
            if !s.anchor_side.is_empty() {
                s.layer.set_size(w as u32, h as u32);
                s.layer.set_anchor(anchor);
                s.layer.set_margin(m.0, m.1, m.2, m.3);
                s.layer.set_exclusive_zone(excl);
                s.layer.commit();
            }
            s.margin = (m.3, m.0);
            s.applied = s.margin;
            s.anchor_side = key;
        }
        s.dirty = true;
    }

    /// курсор у края / над доком / ушёл
    pub fn dock_hover(&mut self, on: bool) {
        if on {
            self.st.dock_leave = None;
            if !self.st.dock_hover {
                self.st.dock_hover = true;
                self.sync_dock();
            } else if self.ptr.is_some_and(|p| self.surf_kind(p.0) == Some(SKind::Dock)) {
                // курсор дошёл до самого дока: ловец у края больше не нужен
                for id in self.find(&SKind::DockEdge) {
                    self.destroy(id);
                }
            }
        } else if self.st.dock_hover && self.st.dock_leave.is_none() {
            self.st.dock_leave = Some(Instant::now());
        }
    }

    /// тик: курсор ушёл давно — спрятать; прыжки — пока не появилось окно
    pub fn dock_tick(&mut self) {
        if self.st.dock_leave.is_some_and(|t| t.elapsed().as_millis() > 650) && self.st.menu.is_none() && self.st.dock.drag.borrow().is_none() {
            self.st.dock_leave = None;
            self.st.dock_hover = false;
            self.sync_dock();
        }
        if !self.st.dock.bounce.is_empty() {
            let sp = speed(&self.st);
            let d = &mut self.st.dock;
            for b in d.bounce.iter_mut().filter(|b| b.end.is_none()) {
                let wins = d.items.iter().find(|i| i.id == b.id).map_or(0, |i| i.wins.len());
                // окно есть (или ждём уже 8 с) — допрыгнуть до земли, а не оборваться в воздухе
                if wins > b.wins || b.at.elapsed().as_secs() >= 8 {
                    b.end = Some((ms(b.at) / sp / 600.0).ceil().max(1.0) * 600.0);
                }
            }
            d.bounce.retain(|b| b.end.is_none_or(|e| ms(b.at) / sp < e));
        }
        if self.st.dock.pop.as_ref().is_some_and(|p| ms(p.1) > 300.0 * speed(&self.st)) {
            self.st.dock.pop = None;
        }
    }

    fn dock_spawn(&mut self, it: &Item, exec: &str) {
        if exec.is_empty() {
            return;
        }
        let argv = icons::exec_argv(exec);
        App::spawn(&if it.terminal { crate::proc::in_term(argv) } else { argv });
        self.st.dock.bounce.retain(|b| b.id != it.id);
        if self.st.set.dock_bounce && self.st.set.anim() {
            self.st.dock.bounce.push(Bounce { id: it.id.clone(), at: Instant::now(), wins: it.wins.len(), end: None });
        }
    }

    fn dock_item(&self, id: &str) -> Option<Item> {
        self.st.dock.items.iter().find(|i| i.id == id).cloned()
    }

    pub fn dock_click(&mut self, id: &str, button: u32, sid: u32, zone: R) {
        let Some(it) = self.dock_item(id) else { return };
        if button == 0x111 {
            return self.dock_menu(&it, sid, zone);
        }
        if self.st.set.anim() {
            self.st.dock.pop = Some((it.id.clone(), Instant::now()));
        }
        if button == 0x112 || it.wins.is_empty() {
            return self.dock_spawn(&it, &it.exec);
        }
        let next = match it.wins.iter().position(|w| w.focused) {
            // окна по кругу: ряд отсортирован по id
            Some(i) => it.wins[(i + 1) % it.wins.len()].id,
            None => it.wins.iter().max_by(|a, b| a.ts.total_cmp(&b.ts)).map_or(0, |w| w.id),
        };
        self.st.niri.toggle_minimize(next);
    }

    pub fn dock_wheel(&mut self, id: &str, up: bool) {
        let Some(it) = self.dock_item(id).filter(|i| i.wins.len() > 1) else { return };
        let i = it.wins.iter().position(|w| w.focused).unwrap_or(0) as i32;
        let next = it.wins[(i + if up { -1 } else { 1 }).rem_euclid(it.wins.len() as i32) as usize].id;
        self.st.niri.focus_window(next);
    }

    /// где поверхность дока на мониторе: она прибита к середине края, а не к углу
    pub(crate) fn dock_origin(&self, sid: u32) -> (String, i32, i32, R) {
        let Some(s) = self.surfs.get(&sid) else { return (self.focus_out(), 0, 0, R::default()) };
        let (ow, oh) = self.output_size(&s.output);
        let (bt, br, bb, bl) = self.bar_reserve(&s.output);
        let m = self.st.set.dock_margin - shade_room(&self.st);
        // с исключённой зоной композитор ставит док по середине места без бара, без неё — экрана
        let (cx, cy) = if self.st.set.dock_hide == "never" { (bl + (ow - bl - br - s.w) / 2, bt + (oh - bt - bb - s.h) / 2) } else { ((ow - s.w) / 2, (oh - s.h) / 2) };
        let (x, y) = match self.st.set.dock_side.as_str() {
            "top" => (cx, m + bt),
            "left" => (m + bl, cy),
            "right" => (ow - m - s.w - br, cy),
            _ => (cx, oh - m - s.h - bb),
        };
        (s.output.clone(), x, y, panel(&self.st, s.w, s.h))
    }

    /// меню — у значка: над нижним доком, под верхним, сбоку у боковых
    fn dock_open_menu(&mut self, title: &str, items: Vec<MItem>, sid: u32, zone: R) {
        let (out, ox, oy, p) = self.dock_origin(sid);
        let mut m = MenuState::new(&out, 0, 0, title, items);
        let (mw, mh) = crate::menu::size(&m, &mut self.res.fonts);
        let (cx, cy) = (ox + zone.x + zone.w / 2, oy + zone.y + zone.h / 2);
        (m.x, m.y) = match self.st.set.dock_side.as_str() {
            "top" => (cx - mw / 2, oy + p.bottom() + 6),
            "left" => (ox + p.right() + 6, cy - mh / 2),
            "right" => (ox + p.x - mw - 6, cy - mh / 2),
            _ => (cx - mw / 2, oy + p.y - mh - 6),
        };
        self.open_menu(m);
    }

    fn dock_menu(&mut self, it: &Item, sid: u32, zone: R) {
        let id = it.id.clone();
        let mut items = vec![];
        for w in &it.wins {
            let t: String = if w.title.is_empty() { &it.name } else { &w.title }.chars().take(40).collect();
            items.push(MItem::new(&t, if self.st.niri.is_min(w) { "min" } else { "max" }, MAct::Win(w.id, "focus")));
        }
        // действия самой программы: «новое приватное окно», «создать письмо»…
        let acts = yami_px::icons::app_actions(&it.id);
        if !items.is_empty() {
            items.push(MItem::sep());
        }
        items.extend(acts.iter().take(8).map(|(name, exec)| MItem::new(name, "right", MAct::DockRun(id.clone(), exec.clone()))));
        if !it.exec.is_empty() {
            items.push(MItem::new("новое окно", "plus", MAct::Dock(id.clone(), "new")));
        }
        if !self.st.set.dock_locked {
            items.push(MItem::new(if it.pinned { "открепить" } else { "закрепить" }, "pin", MAct::Dock(id.clone(), "pin")));
        }
        if !it.wins.is_empty() {
            items.push(MItem::sep());
            items.push(MItem::new(if it.wins.len() > 1 { "закрыть все" } else { "закрыть" }, "close", MAct::Dock(id, "close")).danger());
        }
        self.dock_open_menu(&it.name.clone(), items, sid, zone);
    }

    /// ПКМ по пустому месту панели и по корзине
    pub fn dock_bg_menu(&mut self, trash: bool, sid: u32, zone: R) {
        let own = |op: &'static str| MAct::Dock(String::new(), op);
        if trash {
            let mut items = vec![MItem::new("открыть", "folder", own("trash_open"))];
            if self.st.trash_full {
                items.extend([MItem::sep(), MItem::sub("очистить корзину", "trash", vec![MItem::new("удалить всё навсегда", "trash", own("trash_empty")).danger()])]);
            }
            return self.dock_open_menu("корзина", items, sid, zone);
        }
        let s = &self.st.set;
        let pick = |v: &str, cur: &str, name: &str, op: &'static str| (crate::i18n::tr(name).to_string(), own(op), v == cur);
        let sides = [("bottom", "снизу", "side_bottom"), ("left", "слева", "side_left"), ("right", "справа", "side_right"), ("top", "сверху", "side_top")];
        let hides = [("never", "никогда", "hide_never"), ("smart", "умно", "hide_smart"), ("always", "всегда", "hide_always")];
        let items = vec![
            MItem::chips("край", sides.iter().map(|x| pick(x.0, &s.dock_side, x.1, x.2)).collect()),
            MItem::chips("прятать", hides.iter().map(|x| pick(x.0, &s.dock_hide, x.1, x.2)).collect()),
            MItem::sep(),
            MItem::new("закрепить порядок", "lock", own("lock")).check(s.dock_locked),
            MItem::new("настройки дока", "gear", own("settings")),
        ];
        self.dock_open_menu("док", items, sid, zone);
    }

    /// значок тащат: первый сдвиг — оторвать его на свою поверхность, дальше она едет за курсором, а щель считает draw
    pub fn dock_drag(&mut self, id: &str, sid: u32, x: f64, y: f64) {
        if self.st.set.dock_locked || self.surf_kind(sid) != Some(SKind::Dock) {
            return;
        }
        let at = (x as f32, y as f32);
        let first = self.st.dock.drag.borrow().is_none();
        if first {
            let list = &self.st.dock.items;
            let Some(j) = list.iter().position(|i| i.id == id) else { return };
            let (out, ox, oy, _) = self.dock_origin(sid);
            // своё место — сразу раскрытая щель: ряд не дёргается
            let slot = (j, list[j].pinned);
            let gap = Gap { slot, to: 1.0, from: 1.0, at: Instant::now() };
            let drag = Drag { id: id.into(), icon: list[j].icon.clone(), org: (ox, oy), at, target: Some(slot), gaps: vec![gap] };
            *self.st.dock.drag.borrow_mut() = Some(drag);
            self.st.dock.pop = None;
            let n = drag_box(&self.st);
            let (bx, by) = self.drag_pos();
            let d = self.mk(SKind::DockDrag, &out, Layer::Overlay, "yami-dock-drag", Anchor::TOP | Anchor::LEFT, (n, n), (by, 0, 0, bx), -1, KeyboardInteractivity::None);
            // курсор — сквозь: протяжку держит док
            if let Some(s) = self.surfs.get_mut(&d) {
                s.input = Some(vec![]);
            }
            self.set_cursor(Cur::Grab);
        }
        if let Some(d) = self.st.dock.drag.borrow_mut().as_mut() {
            d.at = at;
        }
        self.mark(sid);
        let (bx, by) = self.drag_pos();
        for id in self.find(&SKind::DockDrag) {
            self.move_surface(id, bx, by);
            self.mark(id);
        }
    }

    fn drag_pos(&self) -> (i32, i32) {
        let n = drag_box(&self.st) as f32;
        self.st.dock.drag.borrow().as_ref().map_or((0, 0), |d| ((d.org.0 as f32 + d.at.0 - n / 2.0) as i32, (d.org.1 as f32 + d.at.1 - n * 0.7) as i32))
    }

    /// бросить протяжку без последствий: док пропал (выключили, экран заперт, другой монитор)
    pub fn dock_drag_reset(&mut self) {
        if self.st.dock.drag.borrow_mut().take().is_some() {
            for id in self.find(&SKind::DockDrag) {
                self.destroy(id);
            }
        }
    }

    /// отпустили: встал в щель среди закреплённых — новый порядок; за чертой или вдали от дока — откреплён
    pub fn dock_drop(&mut self) {
        let Some(d) = self.st.dock.drag.borrow_mut().take() else { return };
        for id in self.find(&SKind::DockDrag) {
            self.destroy(id);
        }
        let next = pins_after(&self.st.set.dock_pins, &self.st.dock.items, &d.id, d.target);
        if next != self.st.set.dock_pins {
            self.st.set.dock_pins = next;
            self.settings_changed();
        }
        self.sync_dock();
    }

    /// пункт из действий программы (.desktop «Desktop Action»)
    pub fn dock_run(&mut self, id: &str, exec: &str) {
        if let Some(it) = self.dock_item(id) {
            self.dock_spawn(&it, exec);
        }
    }

    pub fn dock_op(&mut self, id: &str, op: &str) {
        let pins = &mut self.st.set.dock_pins;
        match op {
            "new" => {
                if let Some(it) = self.dock_item(id) {
                    self.dock_spawn(&it, &it.exec);
                }
                return;
            }
            "close" => {
                for w in self.dock_item(id).map(|i| i.wins).unwrap_or_default() {
                    self.st.niri.close_window(w.id);
                }
                return;
            }
            "trash_open" => return App::open_dir("trash:///".into()),
            "trash_empty" => return self.trash_wipe(),
            "settings" => return self.open_settings_tab("dock"),
            "pin" if self.st.set.dock_locked => return,
            "pin" => match pins.iter().position(|p| p == id) {
                Some(i) => {
                    pins.remove(i);
                }
                None => pins.push(id.to_string()),
            },
            "lock" => self.st.set.dock_locked = !self.st.set.dock_locked,
            _ => {
                if let Some(v) = op.strip_prefix("side_") {
                    self.st.set.dock_side = v.into();
                } else if let Some(v) = op.strip_prefix("hide_") {
                    self.st.set.dock_hide = v.into();
                }
                // край сменился — меню осталось бы у прежнего
                self.close_menu();
                self.dock_drop_surfaces();
            }
        }
        self.settings_changed();
        self.sync_dock();
    }

    /// программа обновила свой счётчик (dbus.rs); владелец ушёл с шины — счётчик прочь
    pub fn dock_badge(&mut self, id: String, b: Option<Badge>) {
        let map = &mut self.st.dock.badges;
        let changed = match b {
            Some(b) => {
                let key = self.st.apps.iter().find(|a| a.id.eq_ignore_ascii_case(&id)).map_or(id, |a| a.id.clone());
                // чужих имён больше, чем программ, не бывает: предел от болтливого отправителя
                (map.len() < 64 || map.contains_key(&key)) && map.insert(key, b.clone()) != Some(b)
            }
            None => {
                let n = map.len();
                map.retain(|_, b| b.owner != id);
                map.len() != n
            }
        };
        if changed {
            self.dirty(&SKind::Dock);
        }
    }
}

/// снимки (shot.rs): волна уже поднялась или значок уже в руке
pub fn mock_pointer(st: &State, hover: bool, drag: bool) {
    let long_ago = Instant::now().checked_sub(std::time::Duration::from_secs(5)).unwrap_or_else(Instant::now);
    st.dock.mag.set(if hover { Mag { on: true, at: long_ago, from: 1.0, m: 0.0 } } else { Mag::default() });
    *st.dock.tip.borrow_mut() = None;
    *st.dock.drag.borrow_mut() = drag.then(|| st.dock.items.first()).flatten().map(|i| Drag { id: i.id.clone(), icon: i.icon.clone(), org: (0, 0), at: (0.0, 0.0), target: None, gaps: vec![] });
}

/// закреплённые после того, как значок `id` отпустили в `target`; не показанные (не установлены) стоят, где стояли
fn pins_after(pins: &[String], list: &[Item], id: &str, target: Option<Slot>) -> Vec<String> {
    let mut next: Vec<String> = pins.iter().filter(|p| *p != id).cloned().collect();
    if let Some((slot, true)) = target {
        let rest: Vec<&Item> = list.iter().filter(|i| i.id != id && i.pinned).collect();
        let at = |i: &Item| next.iter().position(|p| *p == i.id);
        // перед соседом справа; его нет — сразу за последним закреплённым
        let i = rest.get(slot).and_then(|i| at(i)).or_else(|| rest.last().and_then(|i| at(i)).map(|i| i + 1)).unwrap_or(0);
        next.insert(i.min(next.len()), id.to_string());
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, pinned: bool) -> Item {
        Item { id: id.into(), name: id.into(), icon: id.into(), exec: String::new(), terminal: false, pinned, wins: vec![] }
    }

    fn state(side: &str, anim: &str, n: usize) -> State {
        let set = Settings { dock_side: side.into(), dock_anim: anim.into(), dock_hide: "never".into(), ..Default::default() };
        let mut st = State::new(set, crate::niri::Niri::new());
        st.dock.items = (0..n).map(|i| item(&format!("a{i}"), true)).collect();
        st.dock.fit = 1.0;
        st.dock.room = 1200;
        st
    }

    #[test]
    fn panel_and_tallest_icon_fit_the_surface_on_each_edge() {
        for side in ["left", "right", "top", "bottom"] {
            for anim in ["wave", "grow", "lift", "none"] {
                for (n, fill, margin) in [(1, false, 6), (4, false, 0), (12, false, 14), (3, true, 0)] {
                    let mut st = state(side, anim, n);
                    st.set.dock_fill = fill;
                    st.set.dock_margin = margin;
                    let (w, h) = size(&st);
                    let p = panel(&st, w, h);
                    assert!(p.x >= 0 && p.y >= 0 && p.right() <= w && p.bottom() <= h, "{side} {anim} {n}: {p:?} в {w}x{h}"); // i18n-ok
                    let deep = if vertical(&st.set) { w } else { h };
                    assert!(tallest(&st) + shade_room(&st) <= deep, "{side} {anim} {n}");
                }
            }
        }
    }

    #[test]
    fn wave_peaks_under_the_cursor_and_fits_the_spare_length() {
        let (sz, c, k) = (40.0f32, 52.0f32, 1.8f32);
        assert!((wave_at(0.0, WAVE * c) - 1.0).abs() < 1e-5 && wave_at(WAVE * c, WAVE * c) == 0.0);
        let worst = |reach: f32| (0..2000).map(|m| (0..20).map(|i| sz * (k - 1.0) * wave_at((m as f32 * 0.5 - (i as f32 + 0.5) * c).abs(), reach)).sum::<f32>()).fold(0.0f32, f32::max);
        assert!(worst(WAVE * c) <= (k - 1.0) * sz * 3.6);
        assert!(worst(c) <= (k - 1.0) * sz * 1.3);
    }

    #[test]
    fn overfull_row_shrinks_to_the_edge() {
        let mut st = state("bottom", "none", 0);
        st.apps = (0..60).map(|i| DApp { id: format!("a{i}"), ..Default::default() }).collect();
        st.set.dock_pins = (0..60).map(|i| format!("a{i}")).collect();
        rebuild(&mut st, 1200);
        assert_eq!(st.dock.items.len(), 60);
        assert!(st.dock.fit < 1.0 && row_len(&st) <= 1200 + 62, "{}", row_len(&st));
    }

    #[test]
    fn dropped_icon_lands_between_neighbours() {
        let list: Vec<Item> = ["a", "b", "c"].iter().map(|i| item(i, true)).chain([item("run", false)]).collect();
        // «нет» закреплён, но не установлен: в ряду его не видно, а место он хранит
        let pins: Vec<String> = ["a", "нет", "b", "c"].iter().map(|s| s.to_string()).collect();
        let go = |id: &str, t: Option<Slot>| pins_after(&pins, &list, id, t).join(" ");
        assert_eq!(go("c", Some((0, true))), "c a нет b"); // i18n-ok
        assert_eq!(go("a", Some((2, true))), "нет b c a"); // i18n-ok
        assert_eq!(go("run", Some((1, true))), "a нет run b c"); // i18n-ok
        assert_eq!(go("b", None), "a нет c"); // i18n-ok
        assert_eq!(go("b", Some((2, false))), "a нет c"); // i18n-ok
        assert_eq!(pins_after(&[], &[item("x", false)], "x", Some((0, true))), ["x"]);
    }

    #[test]
    fn slot_follows_the_cursor_along_the_row() {
        let st = state("bottom", "none", 4);
        let c = cell(&st) as f32;
        let lead = END + c + SEP;
        assert_eq!(slot_for(&st, 0, lead + c * 0.5), (0, true));
        assert_eq!(slot_for(&st, 0, lead + c * 2.4), (2, true));
        assert_eq!(slot_for(&st, 0, lead + c * 9.0), (3, true));
    }

    #[test]
    fn hidden_dock_keeps_its_edge_until_the_pointer_reaches_the_panel() {
        assert!(needs_edge(false, false, false, false)); // скрыт
        assert!(needs_edge(false, true, true, false)); // курсор ещё у края
        assert!(!needs_edge(false, true, true, true)); // дошёл до панели
        assert!(!needs_edge(false, true, false, false)); // новый поверх видимого дока не нужен
        assert!(!needs_edge(true, false, true, false)); // пустой стол или «никогда»
    }

    #[test]
    fn seam_joins_only_the_shared_height_above_the_panel() {
        let p = R::new(0, 100, 300, 30);
        let (a, b) = (R::new(10, 30, 94, 94), R::new(110, 50, 74, 74));
        assert_eq!(seam("bottom", p, a, b), Some(R::new(104, 50, 6, 50)));
        assert_eq!(seam("bottom", p, a, R::new(110, 103, 21, 21)), None);
        assert_eq!(seam("bottom", p, a, R::new(100, 50, 74, 74)), None);
    }
}
