// Полка файлов, вид и действия: тащишь файл к бару — бар стекает к нему жидкостью (liquid.rs), бросил — файл
// лежит на полке, а от неё отрываются капли с форматами. Щёлкнул каплю — она влетает в файл, тот наполняется
// по мере дела, и на полке уже готовый: открыть, скопировать или утащить мышью в любое окно. Отошёл — полка
// втягивается в бар и остаётся там значком. Саму работу делает squeeze.rs. Кадры рисуются, только пока что-то
// движется; ход дела читается десять раз в секунду и только у открытой полки.

use crate::app::{App, Msg, SKind, State, Surf};
use crate::craft;
use crate::fileops::human;
use crate::font::{Fonts, PX};
use crate::gfx::{Img, R};
use crate::i18n::tr;
use crate::liquid::{Edge, Liquid, Want, CELL};
use crate::scour::{self, Found};
use crate::settings::{opt_btn, title};
use crate::squeeze::{self, Done, Kind, Meter, Opts};
use crate::ui::{Act, Cur, Tone, Ui};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use wayland_client::protocol::wl_data_device_manager::DndAction;

/// имя модуля бара: бар ставит его сам, пока полка убрана, а файлы на ней есть
pub const MODULE: &str = "shelf";
/// поля полки, плитка файла и картинка в ней, строка заголовка
const PAD: i32 = 14;
const TILE: i32 = 76;
const THUMB: i32 = 56;
const HEAD: i32 = 22;
/// сколько плиток видно; ширина подробностей; сколько неудач перечислить
const MAX: usize = 5;
const CARD: i32 = 420;
const ROWS: usize = 3;
/// груз ушёл с бара: столько ждём, что он идёт к полке
const GRACE: Duration = Duration::from_millis(400);
/// больше за раз не берём
const MANY: usize = 2000;
/// в стольких файлах полка сама смотрит, что они расскажут о хозяине
const PEEK: usize = 24;

const QUALITY: &[(&str, &str)] = &[("small", "меньше файл"), ("normal", "обычное"), ("high", "без видимых потерь")];
const POWER: &[(&str, &str)] = &[("quiet", "четверть ядер"), ("normal", "половина ядер"), ("full", "все ядра")];
pub const SIDES: &[i32] = &[0, 3840, 2560, 1920, 1280, 800];
pub const HEIGHTS: &[i32] = &[0, 2160, 1440, 1080, 720, 480];
pub const FITS: &[i32] = &[0, 8, 10, 25, 50, 100];
pub const GIF_W: &[i32] = &[0, 320, 480, 640, 800, 1080];
pub const GIF_FPS: &[i32] = &[8, 10, 15, 20, 25];

/// сколько секунд файлы лежат убранными; 0 — пока не уберут
pub const HOLD: &[i32] = &[20, 60, 300, 0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// файлы лежат, капли ждут
    Shelf,
    /// открыты подробности: размер, качество, звук
    Detail,
    Work,
    Done,
}

/// что налито: стадия полки или то, что бывает без неё
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    /// груз над баром
    Over,
    /// позвали без файлов
    Empty,
    At(Stage),
}

#[derive(Clone)]
struct Bite {
    path: PathBuf,
    name: String,
    /// вес становится известен чуть позже: папку надо обойти
    size: Option<u64>,
    img: Option<Img>,
    kind: Kind,
    icon: &'static str,
    /// место, камера, автор внутри; None — ещё не смотрели
    tells: Option<Found>,
}

impl Bite {
    fn new(path: PathBuf) -> Bite {
        let kind = squeeze::kind_of(&path);
        let icon = if squeeze::ext(&path) == "pdf" { "file" } else if kind == Kind::Pack && path.is_dir() { "folder" } else { icon_of(kind) };
        Bite { name: name_of(&path), kind, icon, path, size: None, img: None, tells: None }
    }
}

pub struct Shelf {
    pub stage: Stage,
    /// начало стадии
    born: Instant,
    files: Vec<Bite>,
    /// готовое: ложится на место исходных
    outs: Vec<Bite>,
    /// чем это можно сделать, кроме архива
    group: Kind,
    /// приёмы, которые подходят всем файлам (craft.rs)
    tools: Vec<&'static str>,
    opts: Opts,
    /// какой архив предложить рядом с форматами
    pack: String,
    meter: Option<Arc<Meter>>,
    done: Option<Done>,
    /// номер захода: ответ нити от прошлого не примется
    run: u64,
    /// когда втянулась в бар
    tucked: Instant,
}

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

/// форматы, которые здесь запишутся; пусто — ещё не спросили
static ABLE: OnceLock<Vec<&'static str>> = OnceLock::new();

fn able(f: &str) -> bool {
    ABLE.get().is_none_or(|l| l.contains(&f))
}

fn is_pack(f: &str) -> bool {
    squeeze::PACK.contains(&f)
}

fn is_tool(f: &str) -> bool {
    craft::TOOLS.contains(&f)
}

/// подпись формата или приёма и значок приёма
fn face(f: &'static str) -> (&'static str, &'static str) {
    match f {
        "clean" => (tr("почистить"), "shield"),
        "unpack" => (tr("распаковать"), "folder"),
        "join" => (tr("склеить"), "link"),
        "pdf" => (f, "file"),
        _ => (f, ""),
    }
}

/// строка карточки: её высота нужна и размеру, и рисунку
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Formats,
    Packs,
    Tools,
    Quality,
    /// размер и предел веса
    Size,
    Gif,
    /// звук, сведения, имя
    Flags,
}

impl Row {
    fn h(self) -> i32 {
        match self {
            Row::Flags => 46,
            _ => 34,
        }
    }
}

impl Shelf {
    fn new(run: u64) -> Shelf {
        let now = Instant::now();
        Shelf { stage: Stage::Shelf, born: now, files: vec![], outs: vec![], group: Kind::Pack, tools: vec![], opts: Opts::default(), pack: String::new(), meter: None, done: None, run, tucked: now }
    }

    fn go(&mut self, s: Stage) {
        (self.stage, self.born) = (s, Instant::now());
    }

    fn age(&self) -> f32 {
        self.born.elapsed().as_secs_f32()
    }

    fn total(&self) -> Option<u64> {
        self.files.iter().map(|f| f.size).sum()
    }

    /// вид, которым выйдет: архив можно выбрать для чего угодно
    fn out_kind(&self) -> Kind {
        if is_pack(&self.opts.fmt) { Kind::Pack } else { self.group }
    }

    /// выбранное здесь не выйдет — первое, что выйдет
    fn settle(&mut self) {
        if !self.can(&self.opts.fmt) {
            if let Some(f) = squeeze::formats(self.group).iter().chain(squeeze::PACK).find(|f| able(f)) {
                self.opts.fmt = (*f).into();
            }
        }
    }

    /// из многих выйдет один: файлы наполняются разом
    fn together(&self) -> bool {
        is_pack(&self.opts.fmt) || self.opts.fmt == "join"
    }

    /// и пишется здесь, и подходит этим файлам
    fn can(&self, f: &str) -> bool {
        able(f) && (!is_tool(f) || self.tools.contains(&f))
    }

    /// есть ли среди файлов видео со звуком: гифка не в счёт
    fn film(&self) -> bool {
        self.files.iter().any(|f| f.kind == Kind::Video && squeeze::ext(&f.path) != "gif")
    }

    /// переключатели для этого формата: подпись, пояснение, включён, действие
    fn flags(&self) -> Vec<(&'static str, &'static str, bool, &'static str)> {
        let (o, f) = (&self.opts, self.opts.fmt.as_str());
        let strip = ("без сведений", "место и камера", o.strip, "strip");
        let mute = ("без звука", "только картинка", o.mute, "mute");
        let anon = ("новое имя", "без даты и номера", o.anon, "anon");
        match f {
            "clean" if self.film() => vec![anon, mute],
            "clean" => vec![anon],
            "join" if self.group == Kind::Video => vec![mute],
            _ if is_pack(f) || is_tool(f) => vec![],
            "mp4" | "webm" => vec![strip, mute],
            _ => vec![strip],
        }
    }

    fn rows(&self) -> Vec<Row> {
        let mut r = vec![];
        if self.group != Kind::Pack {
            r.push(Row::Formats);
        }
        r.push(Row::Packs);
        if !self.tools.is_empty() {
            r.push(Row::Tools);
        }
        let f = self.opts.fmt.as_str();
        // без потерь и гифка: качества не выбирают
        if !matches!(f, "flac" | "wav" | "gif" | "clean" | "unpack") {
            r.push(Row::Quality);
        }
        match (self.out_kind(), f) {
            (_, "clean" | "unpack") | (Kind::Video, "mp3") => {}
            (Kind::Video, "gif") => r.push(Row::Gif),
            (Kind::Video | Kind::Image, _) => r.push(Row::Size),
            _ => {}
        }
        if !self.flags().is_empty() {
            r.push(Row::Flags);
        }
        r
    }

    /// что файлы расскажут о хозяине, если их отправить
    fn tells(&self) -> Found {
        self.files.iter().filter_map(|f| f.tells).fold(0, |a, x| a | x) & scour::TELLS
    }

    /// что лежит на полке: готовое, а пока его нет — исходное
    fn shown(&self) -> &[Bite] {
        if self.stage == Stage::Done && !self.outs.is_empty() { &self.outs } else { &self.files }
    }

    fn percent(&self) -> u64 {
        self.meter.as_ref().map_or(0, |m| m.permille.load(Ordering::Relaxed) / 10).min(100)
    }

    /// неудачи отдельными строками; у единственного файла причина — в самой строке
    fn notes(&self) -> usize {
        match &self.done {
            Some(d) if self.stage == Stage::Done && self.files.len() > 1 => d.failed.len().min(ROWS) + usize::from(d.kept > 0),
            _ => 0,
        }
    }

    /// строка о том, что происходит
    fn line(&self, over: bool) -> String {
        let n = self.files.len();
        match self.stage {
            Stage::Shelf | Stage::Detail if over => tr("отпускай — добавлю").into(),
            Stage::Shelf | Stage::Detail => {
                let size = self.total().map_or("…".into(), human);
                let line = if n == 1 { size } else { format!("{} · {size}", count(n)) };
                match self.tells() {
                    f if f != 0 && self.stage == Stage::Shelf => format!("{line} · {}", crate::tf!("внутри: {}", "inside: {}", "dentro: {}", scour::names(f))),
                    _ => line,
                }
            }
            Stage::Work => {
                let Some(m) = &self.meter else { return String::new() };
                let p = m.permille.load(Ordering::Relaxed).min(1000);
                let mut s = format!("{}%", p / 10);
                if n > 1 && !self.together() {
                    let i = (m.done.load(Ordering::Relaxed) + 1).min(n);
                    s = format!("{} · {s}", crate::tf!("{} из {}", "{} of {}", "{} de {}", i, n));
                }
                let took = self.age();
                if p >= 40 && took > 1.5 {
                    let left = secs((took * (1000 - p) as f32 / p as f32) as u64);
                    s = format!("{s} · {}", crate::tf!("ещё {}", "{} left", "faltam {}", left));
                }
                s
            }
            Stage::Done => {
                let Some(d) = &self.done else { return String::new() };
                let clean = self.opts.fmt == "clean";
                match d.failed.first() {
                    _ if !d.out.is_empty() && clean && d.found == 0 => tr("звук убран").into(),
                    _ if !d.out.is_empty() && clean => crate::tf!("убрано: {}", "removed: {}", "removido: {}", scour::names(d.found)),
                    _ if !d.out.is_empty() && self.opts.fmt == "unpack" => crate::tf!("распаковано: {}", "unpacked: {}", "extraído: {}", human(d.after)),
                    _ if !d.out.is_empty() && is_tool(&self.opts.fmt) => format!("{} → {}", count(d.from.len()), human(d.after)),
                    _ if !d.out.is_empty() => {
                        let pct = if d.before > 0 { d.after as f64 / d.before as f64 * 100.0 - 100.0 } else { 0.0 };
                        let big = if pct <= 0.0 { format!("−{:.0}%", -pct) } else { format!("+{pct:.0}%") };
                        format!("{big} · {} → {}", human(d.before), human(d.after))
                    }
                    _ if d.cancelled => tr("остановлено, исходные файлы целы").into(),
                    Some((_, why)) if n == 1 && !why.is_empty() => why.clone(),
                    None if d.kept > 0 && clean => tr("лишнего внутри нет, файл не тронут").into(),
                    None if d.kept > 0 => tr("меньше не стало, оставил как было").into(),
                    _ => tr("не вышло, исходные файлы целы").into(),
                }
            }
        }
    }
}

fn count(n: usize) -> String {
    crate::tf!("файлов: {}", "{} files", "{} arquivos", n)
}

fn secs(s: u64) -> String {
    if s < 90 { crate::tf!("{} с", "{} s", "{} s", s) } else { crate::tf!("{} мин", "{} min", "{} min", s.div_ceil(60)) }
}

// ── размеры и капли ─────────────────────────────────────────────────────────

fn view(e: Option<&Shelf>, l: &Liquid) -> View {
    match e {
        Some(e) if !(l.over && e.stage == Stage::Done) => View::At(e.stage),
        None if l.empty => View::Empty,
        _ => View::Over,
    }
}

/// размер плашки под то, что на ней лежит
fn size(f: &mut Fonts, e: Option<&Shelf>, v: View, over: bool) -> (i32, i32) {
    let (View::At(stage), Some(e)) = (v, e) else {
        return if v == View::Over { (f.width(PX, tr("отпускай")) + 2 * PAD + 34, 72) } else { (f.width(PX, tr("перетащи файл сюда")).max(150) + 2 * PAD + 24, 86) };
    };
    let line = f.width(PX, &e.line(over)) + 2 * PAD;
    let notes = e.notes() as i32 * 20;
    match (stage, e.shown().len()) {
        (Stage::Detail, _) => (CARD, 10 + HEAD + 10 + e.rows().iter().map(|r| r.h()).sum::<i32>() + 30 + PAD),
        (_, 1) => ((line + THUMB + 14).clamp(320, CARD + 60), THUMB + 2 * PAD),
        (_, n) => {
            let cols = n.min(MAX) + usize::from(n > MAX);
            let wide = if notes > 0 { 380 } else { 260 };
            ((cols as i32 * TILE + 2 * PAD).max(line + 2 * HEAD + 14).max(wide), 10 + HEAD + 6 + TILE + 2 + notes + 10)
        }
    }
}

/// капли под полкой: форматы, архив, подробности; у готового — что с ним сделать
fn wants(f: &mut Fonts, e: Option<&Shelf>, v: View, hover: Option<&Act>) -> Vec<Want> {
    let (View::At(stage), Some(e)) = (v, e) else { return vec![] };
    let mut l: Vec<(Act, String, &'static str, bool)> = vec![];
    match stage {
        Stage::Shelf => {
            let o = e.opts.fmt.as_str();
            let tool = |t: &&'static str| { let (text, icon) = face(t); (Act::ShelfFmt(t), text.to_string(), icon, *t == o) };
            // архив чаще распаковывают, чем пакуют ещё раз
            l.extend(e.tools.iter().filter(|t| **t == "unpack" && able(t)).map(tool));
            if e.group != Kind::Pack {
                l.extend(squeeze::formats(e.group).iter().filter(|f| able(f)).map(|f| (Act::ShelfFmt(f), f.to_string(), "", *f == o)));
                // из любых файлов можно и архив: обычный или тот, что выбран в подробностях
                let p = squeeze::PACK.iter().find(|p| **p == o).or(squeeze::PACK.iter().find(|p| **p == e.pack));
                l.extend(p.filter(|p| able(p)).map(|p| (Act::ShelfFmt(p), p.to_string(), icon_of(Kind::Pack), *p == o)));
            } else {
                l.extend(squeeze::PACK.iter().filter(|p| able(p)).map(|p| (Act::ShelfFmt(p), p.to_string(), "", *p == o)));
            }
            l.extend(e.tools.iter().filter(|t| **t != "unpack" && able(t)).map(tool));
            l.push((Act::Shelf("detail"), String::new(), "gear", false));
        }
        Stage::Done if !e.outs.is_empty() => {
            if e.outs.len() == 1 {
                l.push((Act::Shelf("open"), tr("открыть").into(), "", true));
            }
            l.push((Act::Shelf("folder"), tr("в папке").into(), "folder", e.outs.len() > 1));
            l.push((Act::Shelf("copy"), tr("копировать").into(), "copy", false));
            l.push((Act::Shelf("pick"), tr("ещё").into(), "plus", false));
        }
        Stage::Done => l.push((Act::Shelf("again"), tr("попробовать иначе").into(), "reload", true)),
        Stage::Detail | Stage::Work => {}
    }
    l.into_iter()
        .map(|(act, text, icon, hot)| {
            let t = if text.is_empty() { 0 } else { f.width(PX, &text) };
            let i = if icon.is_empty() { 0 } else { 14 + if t > 0 { 6 } else { 0 } };
            // под курсором капля набухает
            let fat = if hover == Some(&act) { 6 } else { 0 };
            Want { act, text, icon, hot, w: (t + i + 26).max(42), fat }
        })
        .collect()
}

// ── рисунок ─────────────────────────────────────────────────────────────────

pub fn draw(ui: &mut Ui, st: &State) {
    let Some(l) = &st.liquid else { return };
    ui.anim |= l.moving;
    l.draw(ui);
    let e = st.shelf.as_ref();
    let v = view(e, l);
    // убранная без файлов стекает пустой
    if !(l.closing && e.is_none()) {
        let (w, h) = l.now;
        let (b, clip) = (l.body(w, h), l.shown().inset(1));
        if !clip.empty() {
            ui.cv.push_clip(clip);
            match (v, e) {
                (View::At(Stage::Detail), Some(e)) => detail(ui, e, b),
                (View::At(_), Some(e)) => files(ui, st, l, e, b),
                (View::Empty, _) => {
                    ui.text_center(PX, R::new(b.x, b.y + 12, b.w, 20), "перетащи файл сюда", ui.t.text);
                    ui.button(R::new(b.x + (b.w - 150) / 2, b.y + 42, 150, 28), "выбрать…", "folder", Tone::Plain, false, true, Act::Shelf("pick"));
                }
                _ => {
                    let t = ui.t;
                    // верх закрыт самим грузом: он висит у курсора
                    let b = R::new(b.x, b.bottom() - 40, b.w, 28);
                    let w = ui.w(PX, "отпускай") + 22;
                    let x = b.x + (b.w - w) / 2;
                    ui.cv.icon("download", x, b.y + (b.h - 14) / 2, 2, t.red);
                    ui.text_in(PX, R::new(x + 22, b.y, w, b.h), "отпускай", t.text_hi);
                }
            }
            ui.cv.pop_clip();
        }
    }
    for d in l.beads.iter().filter(|d| d.ripe()) {
        let (t, r) = (ui.t, d.rect());
        let hov = ui.hover(r);
        let fg = if d.hot {
            let fill = if hov { t.red.lerp(t.ember, 0.45) } else { t.red };
            let q = r.inset(4);
            if ui.cv.style.smooth { ui.cv.rounded(q, q.h / 2, fill) } else { ui.cv.notched(q, 2, fill) }
            t.on_accent
        } else if hov {
            t.text_hi
        } else {
            t.text
        };
        let tw = if d.text.is_empty() { 0 } else { ui.w(PX, &d.text) };
        let iw = if d.icon.is_empty() { 0 } else { 14 + if tw > 0 { 6 } else { 0 } };
        let x = r.x + (r.w - tw - iw) / 2;
        if iw > 0 {
            ui.cv.icon(d.icon, x, r.y + (r.h - 14) / 2, 2, fg);
        }
        if tw > 0 {
            ui.text_in(PX, R::new(x + iw, r.y, tw + 2, r.h), &d.text, fg);
        }
        ui.zone(r, d.act.clone(), Cur::Pointer);
    }
}

/// картинка файла или значок его вида; share — докуда он уже наполнен, 0–1
fn thumb(ui: &mut Ui, st: &State, r: R, f: &Bite, share: Option<f32>, time: f32) {
    let t = ui.t;
    let (r, icon) = match &f.img {
        Some(m) => {
            let k = (r.w as f32 / m.w as f32).min(r.h as f32 / m.h as f32);
            let (w, h) = (((m.w as f32 * k) as i32).max(1), ((m.h as f32 * k) as i32).max(1));
            let q = R::new(r.x + (r.w - w) / 2, r.y + r.h - h, w, h);
            ui.cv.image_fast(m, q);
            (q, false)
        }
        None => {
            ui.cv.notched(r, 2, t.surface);
            ui.cv.outline(r, t.border, 1);
            (r, true)
        }
    };
    if icon {
        let c = 4;
        ui.cv.icon(f.icon, r.x + (r.w - 7 * c) / 2, r.y + (r.h - 7 * c) / 2, c, t.text_dim);
    }
    let Some(k) = share.filter(|k| *k < 1.0) else { return };
    // ещё не готовое приглушено, снизу поднимается та же жидкость
    let step = if ui.cv.style.smooth { 1 } else { CELL };
    let wave = if st.set.anim() && !st.set.lite && k > 0.0 { 2.6 } else { 0.0 };
    let level = r.h as f32 * (1.0 - k);
    let mut x = 0;
    while x < r.w {
        let w = step.min(r.w - x);
        let y = level + (time * 5.0 + x as f32 * 0.16).sin() * wave;
        let y = ((y / step as f32).round() as i32 * step).clamp(0, r.h);
        ui.cv.fill(R::new(r.x + x, r.y, w, y), t.bg.alpha(0.55));
        if k > 0.0 && y < r.h {
            ui.cv.fill(R::new(r.x + x, r.y + y, w, r.h - y), t.red.alpha(0.4));
            ui.cv.fill(R::new(r.x + x, r.y + y, w, step.min(2)), t.red);
        }
        x += step;
    }
}

/// полка с файлами: лежат, наполняются или уже готовы
fn files(ui: &mut Ui, st: &State, l: &Liquid, e: &Shelf, b: R) {
    let t = ui.t;
    let list = e.shown();
    let n = list.len();
    let work = e.stage == Stage::Work;
    let free = e.stage == Stage::Shelf;
    // доля каждого: архив наполняет всех разом
    let whole = e.meter.as_ref().filter(|_| work).map(|m| m.permille.load(Ordering::Relaxed).min(1000) as f32 / 1000.0);
    let pack = e.together();
    let share = |i: usize| whole.map(|p| if pack { p } else { (p * n as f32 - i as f32).clamp(0.0, 1.0) });
    let line = e.line(l.over);
    let won = e.stage == Stage::Done && !e.outs.is_empty();
    let tone = if won { t.ok } else if e.stage == Stage::Done { t.ember } else if l.over || work { t.text_hi } else { t.text_dim };
    let one = n == 1;
    let y = if one { b.y + PAD - 2 } else { b.y + 10 };
    // справа: убрать всё или остановить, рядом — добавить
    let mut x = b.right() - PAD + 4 - HEAD;
    ui.ghost(R::new(x, y, HEAD, HEAD), if work { "stop" } else { "close" }, Act::Shelf(if work { "stop" } else { "close" }));
    if free {
        x -= HEAD + 2;
        ui.ghost(R::new(x, y, HEAD, HEAD), "plus", Act::Shelf("pick"));
    }
    if one {
        let q = R::new(b.x + PAD, b.y + PAD, THUMB, THUMB);
        let left = q.right() + PAD;
        thumb(ui, st, q, &list[0], share(0), e.age());
        ui.text_in(PX, R::new(left, y, x - left - 6, HEAD), &list[0].name, t.text);
        ui.text_in(PX, R::new(left, y + 28, b.right() - PAD - left, 20), &line, tone);
        ui.zone(R::new(b.x + PAD, b.y + PAD, x - b.x - PAD - 6, THUMB), Act::ShelfTile(0), Cur::Pointer);
        return;
    }
    ui.text_in(PX, R::new(b.x + PAD, y, x - b.x - PAD - 6, HEAD), &line, tone);
    let y = y + HEAD + 6;
    let cols = n.min(MAX) + usize::from(n > MAX);
    let x0 = b.x + (b.w - cols as i32 * TILE) / 2;
    for (i, f) in list.iter().take(MAX).enumerate() {
        let r = R::new(x0 + i as i32 * TILE, y, TILE, TILE);
        let hov = ui.hover(r);
        let q = R::new(r.x + (TILE - THUMB) / 2, r.y, THUMB, THUMB);
        thumb(ui, st, q, f, share(i), e.age());
        let name = ui.f.elide(PX, &f.name, TILE - 6);
        ui.text_center(PX, R::new(r.x, r.y + THUMB, TILE, TILE - THUMB), &name, if hov { t.text_hi } else { t.text_dim });
        ui.zone(r, Act::ShelfTile(i), Cur::Pointer);
        if hov && free {
            let c = R::new(q.right() - 14, q.y - 4, 18, 18);
            ui.cv.notched(c, 2, t.surface.alpha(1.0));
            ui.ghost(c, "close", Act::ShelfDrop(i));
        }
    }
    if n > MAX {
        let r = R::new(x0 + MAX as i32 * TILE + (TILE - THUMB) / 2, y, THUMB, THUMB);
        ui.cv.notched(r, 2, t.surface);
        ui.text_center(PX, r, &format!("+{}", n - MAX), t.text);
        ui.zone(r, Act::ShelfTile(MANY), Cur::Pointer);
    }
    let mut y = y + TILE + 2;
    let Some(d) = e.done.as_ref().filter(|_| e.notes() > 0) else { return };
    let w = b.w - 2 * PAD;
    if d.kept > 0 {
        let s = if e.opts.fmt == "clean" { crate::tf!("и так чистые: {}", "already clean: {}", "já limpos: {}", d.kept) } else { crate::tf!("и так сжаты: {}", "already compact: {}", "já compactos: {}", d.kept) };
        ui.text_in(PX, R::new(b.x + PAD, y, w, 20), &s, t.text_dim);
        y += 20;
    }
    for (name, why) in d.failed.iter().take(ROWS) {
        let c = ui.text_right(PX, R::new(b.x + PAD + w * 2 / 5, y, w * 3 / 5, 20), if why.is_empty() { "не вышло" } else { why }, t.ember);
        ui.text_in(PX, R::new(b.x + PAD, y, w - c.min(w * 3 / 5) - 10, 20), name, t.text);
        y += 20;
    }
}

/// ряд равных кнопок
fn segs(ui: &mut Ui, r: R, l: &[(&str, bool, bool, Act)]) {
    let n = l.len().max(1) as i32;
    let w = (r.w - (n - 1) * 6) / n;
    for (i, (name, on, ok, act)) in l.iter().enumerate() {
        ui.button(R::new(r.x + i as i32 * (w + 6), r.y, w, r.h), name, "", Tone::Plain, *on, *ok, act.clone());
    }
}

fn px_text(v: i32) -> String {
    if v == 0 { tr("как есть").into() } else { format!("{v} px") }
}

fn high_text(v: i32) -> String {
    if v == 0 { tr("как есть").into() } else { format!("{v}p") }
}

fn fit_text(v: i32) -> String {
    if v == 0 { tr("не важно").into() } else { crate::tf!("{} МБ", "{} MB", "{} MB", v) }
}

/// подробности: всё, что можно выбрать для этого формата
fn detail(ui: &mut Ui, e: &Shelf, b: R) {
    let t = ui.t;
    let b = R::new(b.x + PAD, b.y + 10, b.w - 2 * PAD, b.h - 10 - PAD);
    ui.cv.icon(icon_of(e.group), b.x, b.y + 4, 2, t.red);
    let x = b.right() + 4 - HEAD;
    ui.ghost(R::new(x, b.y, HEAD, HEAD), "close", Act::Shelf("back"));
    ui.ghost(R::new(x - HEAD - 2, b.y, HEAD, HEAD), "gear", Act::OpenTab("shelf"));
    let line = if e.files.len() == 1 { format!("{} · {}", e.line(false), e.files[0].name) } else { e.line(false) };
    ui.text_in(PX, R::new(b.x + 22, b.y, b.w - 22 - 2 * HEAD - 8, HEAD), &line, t.text);
    let mut y = b.y + HEAD + 10;
    let o = &e.opts;
    let half = (b.w - 8) / 2;
    for row in e.rows() {
        let r = R::new(b.x, y, b.w, 28);
        let (left, right) = (R::new(b.x, y, half, 28), R::new(b.x + half + 8, y, half, 28));
        match row {
            Row::Formats | Row::Packs => {
                let l = if row == Row::Packs { squeeze::PACK } else { squeeze::formats(e.group) };
                segs(ui, r, &l.iter().map(|f| (*f, o.fmt == *f, able(f), Act::ShelfFmt(f))).collect::<Vec<_>>());
            }
            Row::Tools => segs(ui, r, &e.tools.iter().map(|t| (face(t).0, o.fmt == *t, able(t), Act::ShelfFmt(t))).collect::<Vec<_>>()),
            Row::Quality => {
                let on = |q: &str| o.quality == q;
                segs(ui, r, &[("меньше", on("small"), true, Act::Shelf("small")), ("обычно", on("normal"), true, Act::Shelf("normal")), ("лучше", on("high"), true, Act::Shelf("high"))]);
            }
            Row::Size if e.group == Kind::Image => opt_btn(ui, r, "длинная сторона до", &px_text(o.side), Act::Shelf("side")),
            Row::Size if o.fmt == "mp4" => {
                opt_btn(ui, left, "высота до", &high_text(o.side), Act::Shelf("side"));
                opt_btn(ui, right, "уложить в", &fit_text(o.fit), Act::Shelf("fit"));
            }
            Row::Size => opt_btn(ui, r, "высота до", &high_text(o.side), Act::Shelf("side")),
            Row::Gif => {
                opt_btn(ui, left, "ширина до", &px_text(o.gif_w), Act::Shelf("gif_w"));
                opt_btn(ui, right, "кадров", &crate::tf!("{} к/с", "{} fps", "{} qps", o.gif_fps), Act::Shelf("gif_fps"));
            }
            Row::Flags => {
                let l = e.flags();
                for (i, (name, sub, on, act)) in l.iter().enumerate() {
                    let r = if l.len() == 1 { R::new(b.x, y, b.w, 40) } else { R::new([left.x, right.x][i % 2], y, half, 40) };
                    ui.toggle(r, name, sub, *on, Act::Shelf(act));
                }
            }
        }
        y += row.h();
    }
    ui.button(R::new(b.x, b.bottom() - 30, b.w, 30), "сделать", "check", Tone::Primary, false, e.can(&o.fmt), Act::Shelf("go"));
}

// ── бар ─────────────────────────────────────────────────────────────────────

/// полка убрана, а файлы на ней есть: бар держит её значок
pub fn in_bar(st: &State) -> bool {
    st.shelf.is_some() && st.liquid.as_ref().is_none_or(|l| l.closing)
}

/// значок, подпись и их цвета для бара
fn badge(e: &Shelf) -> (&'static str, String, bool) {
    match e.stage {
        Stage::Work => (icon_of(e.out_kind()), format!("{}%", e.percent()), true),
        Stage::Done if !e.outs.is_empty() => ("check", e.outs.len().to_string(), true),
        Stage::Done => ("close", e.files.len().to_string(), true),
        _ => (icon_of(e.group), e.files.len().to_string(), false),
    }
}

pub fn bar(ui: &mut Ui, st: &State, x: i32, h: i32, measure: bool) -> i32 {
    let Some(e) = &st.shelf else { return 0 };
    let (icon, text, live) = badge(e);
    // проценты не двигают соседей
    let tw = ui.w(PX, if e.stage == Stage::Work { "88%" } else { &text });
    let w = 14 + 6 + tw;
    if !measure {
        let r = R::new(x - 2, 0, w + 4, h - 1);
        let hov = ui.hover(r);
        let t = ui.t;
        ui.cv.icon(icon, x, h / 2 - 7, 2, if live { t.red } else if hov { t.text_hi } else { t.text_dim });
        ui.text_in(PX, R::new(x + 20, 0, tw + 12, h - 1), &text, if hov { t.text_hi } else { t.text });
        ui.zone(r, Act::Shelf("show"), Cur::Pointer);
    }
    w
}

pub fn vbar(ui: &mut Ui, st: &State, x: i32, w: i32, y: i32, measure: bool) -> i32 {
    let Some(e) = &st.shelf else { return 0 };
    if !measure {
        let (icon, text, live) = badge(e);
        let r = R::new(x, y - 2, w, 34);
        let hov = ui.hover(r);
        let t = ui.t;
        ui.cv.icon(icon, x + w / 2 - 7, y, 2, if live { t.red } else if hov { t.text_hi } else { t.text_dim });
        ui.text_center(PX, R::new(x, y + 16, w, 14), &text, if hov { t.text_hi } else { t.text });
        ui.zone(r, Act::Shelf("show"), Cur::Pointer);
    }
    30
}

/// где жидкость стекает с бара, каймы и тени под ней нет: бар и плашка — одно целое
pub fn gap(ui: &mut Ui, st: &State, out: &str, w: i32, h: i32) {
    let Some(l) = st.liquid.as_ref().filter(|l| l.out == out && l.joined) else { return };
    let (a, n) = (l.gap.0 - l.bar, l.gap.1 - l.gap.0);
    if n <= 0 {
        return;
    }
    let (fill, s) = (ui.t.glass_panel(), crate::bar::SHADE);
    let shade = !crate::bar::strip(&st.set);
    let (w, h) = if shade { (w - s, h - s) } else { (w, h) };
    let (line, under) = match l.edge {
        Edge::Top => (R::new(a, h - 1, n, 1), R::new(a, h, n, s)),
        Edge::Bottom => (R::new(a, 0, n, 1), R::default()),
        Edge::Left => (R::new(w - 1, a, 1, n), R::new(w, a, s, n)),
        Edge::Right => (R::new(0, a, 1, n), R::default()),
    };
    ui.cv.set(line, fill);
    if shade && !under.empty() {
        ui.cv.erase(under);
    }
}

fn icon_of(k: Kind) -> &'static str {
    match k {
        Kind::Image => "image",
        Kind::Video => "rec",
        Kind::Audio => "music",
        Kind::Pack => "layers",
    }
}

/// откуда жидкость потечёт: край, место на мониторе и сам бар, а без него — край экрана
fn pour(set: &crate::config::Settings, out: &str, bar: Option<R>, (ow, oh): (i32, i32), at: Option<i32>) -> Liquid {
    let edge = match set.bar_pos.as_str() {
        "bottom" => Edge::Bottom,
        "left" => Edge::Left,
        "right" => Edge::Right,
        _ => Edge::Top,
    };
    let b = bar.unwrap_or(match edge {
        Edge::Top => R::new(0, 0, ow, 0),
        Edge::Bottom => R::new(0, oh, ow, 0),
        Edge::Left => R::new(0, 0, 0, oh),
        Edge::Right => R::new(ow, 0, 0, oh),
    });
    // места по толщине: от бара до другого края экрана
    let deep = match edge {
        Edge::Top => oh - b.bottom(),
        Edge::Bottom => b.y,
        Edge::Left => ow - b.right(),
        Edge::Right => b.x,
    };
    let vert = edge.vert();
    let (len, full) = if vert { ((b.y, b.bottom()), oh) } else { ((b.x, b.right()), ow) };
    let size = if vert { (520.min(deep), 440.min(oh)) } else { (620.min(ow), 400.min(deep)) };
    let size = (size.0 / CELL * CELL, size.1 / CELL * CELL);
    // короткому бару и островкам плашка не продолжение, а соседка
    let joined = !set.bar_islands && !set.bar_split && len.1 - len.0 >= if vert { 412 } else { 548 };
    let trim = if joined && bar.is_some() && !crate::bar::strip(set) { 18 } else { 0 };
    let range = if joined { (len.0 + trim, len.1 - trim) } else { (0, full) };
    let aim = at.unwrap_or((len.0 + len.1) / 2);
    let along = (aim - if vert { size.1 } else { size.0 } / 2).clamp(0, (full - if vert { size.1 } else { size.0 }).max(0));
    let corner = match edge {
        Edge::Top => (along, b.bottom()),
        Edge::Bottom => (along, b.y - size.1),
        Edge::Left => (b.right(), along),
        Edge::Right => (b.x - size.0, along),
    };
    let mut l = Liquid::new(out, edge, joined, size, corner, range, aim);
    l.bar = len.0;
    l
}

/// жидкость под то, что сейчас на полке: размер плашки, место, капли
fn plan(f: &mut Fonts, e: Option<&Shelf>, l: &mut Liquid, hover: Option<&Act>) {
    let v = view(e, l);
    let mut beads = vec![];
    if !l.closing {
        let (w, h) = size(f, e, v, l.over);
        l.now = (w.min(l.size.0 - 16), h.min(l.size.1 - 8));
        beads = wants(f, e, v, hover);
    }
    let (w, h) = l.now;
    // сбоку капли висят под плашкой, им тоже нужно место вдоль бара
    let below = if l.edge.vert() && !beads.is_empty() { 14 + 36 * l.rows(&beads) } else { 0 };
    l.aim(w, h, below);
    l.set_beads(beads, w, h);
}

// ── действия ────────────────────────────────────────────────────────────────


/// `shelf file:///a file:///b`: пути со всеми знаками идут адресами
pub fn parse(cmd: &str) -> Vec<PathBuf> {
    cmd.split_whitespace().skip(1).filter_map(yami_px::icons::uri_path).filter(|p| p.is_absolute()).collect()
}

/// команды для сокета: у него строка не длиннее 4 КБ, поэтому много файлов едет частями
pub fn wire(files: &[PathBuf]) -> Vec<String> {
    let mut l = vec!["shelf".to_string()];
    for f in files {
        let u = yami_px::icons::file_uri(f);
        if let Some(s) = l.last_mut().filter(|s| s.len() == 5 || s.len() + u.len() < 3800) {
            s.push(' ');
            s.push_str(&u);
        } else {
            l.push(format!("shelf {u}"));
        }
    }
    l
}

impl App {
    fn shelf_dirty(&mut self) {
        self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Shelf));
    }

    fn shelf_after(&mut self, d: Duration, f: impl FnOnce(&mut App) + 'static) {
        let mut f = Some(f);
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(d), move |_, _, app: &mut App| {
            if let Some(f) = f.take() {
                f(app);
            }
            calloop::timer::TimeoutAction::Drop
        });
    }

    // ── жидкость ────────────────────────────────────────────────────────────

    /// налить на этот монитор: at — к какой точке бара течь, без неё — к середине
    fn liquid_open(&mut self, out: &str, at: Option<i32>, empty: bool) {
        if self.st.liquid.as_ref().is_some_and(|l| l.wipe) {
            self.st.shelf = None;
        }
        let bare = self.st.shelf.as_ref().is_none_or(|e| e.stage == Stage::Done);
        if let Some(l) = self.st.liquid.as_mut().filter(|l| l.out == out) {
            let back = l.closing;
            (l.closing, l.wipe, l.empty, l.quiet) = (false, false, empty, 0);
            if let Some(v) = at.filter(|_| bare || back) {
                l.want = v as f32;
            }
            return self.shelf_dirty();
        }
        self.liquid_gone();
        if ABLE.get().is_none() {
            // спросить ffmpeg один раз, пока файл ещё несут
            std::thread::spawn(|| ABLE.get_or_init(squeeze::able));
        }
        let mut l = pour(&self.st.set, out, self.bar_rect(out), self.output_size(out), at);
        self.shelf_run += 1;
        (l.id, l.empty) = (self.shelf_run, empty);
        let (id, at) = (l.id, l.at);
        // пока файл несут, клавиатуру не просим: umbriel отдаёт её новой поверхности сразу и этим обрывает груз
        let kb = if self.dnd.offer.is_some() { KeyboardInteractivity::None } else { KeyboardInteractivity::OnDemand };
        let sid = self.mk(SKind::Shelf, out, Layer::Top, "yami-shelf", Anchor::TOP | Anchor::LEFT, l.size, (at.1, 0, 0, at.0), -1, kb);
        if let Some(s) = self.surfs.get_mut(&sid) {
            (s.margin, s.applied) = (at, at);
        }
        self.st.liquid = Some(l);
        self.shelf_dirty();
        self.shelf_after(Duration::from_secs(1), move |app| app.shelf_watch(id));
    }

    /// поверхности больше нет: ушёл монитор, всё втянулось, льётся на другом
    pub fn liquid_gone(&mut self) {
        let Some(l) = self.st.liquid.take() else { return };
        if l.wipe {
            self.st.shelf = None;
        }
        for id in self.find(&SKind::Shelf) {
            self.destroy(id);
        }
        self.dirty(&SKind::Bar);
    }

    /// полка на виду, а не втягивается
    fn shelf_shown(&self) -> bool {
        self.st.liquid.as_ref().is_some_and(|l| !l.closing)
    }

    /// втянуть в бар: файлы остаются там значком, wipe — убрать и их
    fn shelf_tuck(&mut self, wipe: bool) {
        match self.st.liquid.as_mut() {
            Some(l) => (l.closing, l.over, l.wipe, l.quiet) = (true, false, wipe, 0),
            None if wipe => self.st.shelf = None,
            None => {}
        }
        self.shelf_rest();
        self.shelf_dirty();
    }

    /// убранное лежит не вечно, если так настроено
    fn shelf_rest(&mut self) {
        let hold = self.st.set.shelf_hold;
        let Some(e) = self.st.shelf.as_mut() else { return };
        e.tucked = Instant::now();
        let mark = e.tucked;
        if hold > 0 && e.stage != Stage::Work {
            self.shelf_after(Duration::from_secs(hold as u64), move |app| {
                if !app.shelf_shown() && app.st.shelf.as_ref().is_some_and(|e| e.tucked == mark && e.stage != Stage::Work) {
                    app.shelf_tuck(true);
                }
            });
        }
    }

    /// раз в секунду, пока налито: мышь ушла надолго — полка убирается сама
    fn shelf_watch(&mut self, id: u64) {
        let near = self.dnd.shelf || self.dnd.offer.is_some() || self.ptr.is_some_and(|p| self.surf_kind(p.0) == Some(SKind::Shelf));
        let wait = match self.st.shelf.as_ref().map(|e| e.stage) {
            Some(Stage::Work) => 3,
            Some(Stage::Done) => 20,
            Some(_) => 6,
            None => 8,
        };
        let Some(l) = self.st.liquid.as_mut().filter(|l| l.id == id) else { return };
        l.quiet = if near && !l.closing { 0 } else { l.quiet + 1 };
        if l.closing && l.quiet > 2 {
            // кадров нет (экран погас, поверх полный экран): втягиваться не на чем
            return self.liquid_gone();
        }
        if !l.closing && l.quiet >= wait {
            self.shelf_tuck(false);
        }
        self.shelf_after(Duration::from_secs(1), move |app| app.shelf_watch(id));
    }

    /// перед кадром полки: цели, шаг движения, место поверхности. false — всё втянулось, рисовать нечего
    pub fn shelf_step(&mut self, id: u32, s: &mut Surf) -> bool {
        let anim = self.st.set.anim();
        let ptr = self.ptr.filter(|p| p.0 == id);
        let hover = ptr.and_then(|(_, x, y)| s.zones.iter().rev().find(|z| z.r.contains(x, y)).map(|z| z.act.clone()));
        let Some(l) = self.st.liquid.as_mut() else { return false };
        plan(&mut self.res.fonts, self.st.shelf.as_ref(), l, hover.as_ref());
        if std::mem::take(&mut l.fresh) {
            l.start_here();
        }
        let was = l.gap;
        l.step(anim);
        if l.dry() {
            return false;
        }
        let (at, cut) = (l.at, l.gap != was);
        if at != s.margin {
            // новое место уйдёт композитору вместе с этим же кадром
            s.layer.set_margin(at.1, 0, 0, at.0);
            (s.margin, s.applied) = (at, at);
        }
        if cut {
            self.dirty(&SKind::Bar);
        }
        true
    }

    // ── груз ────────────────────────────────────────────────────────────────

    /// новый заход; прежний закрыт или его не было
    fn shelf_new(&mut self) -> &mut Shelf {
        self.shelf_run += 1;
        let mut e = Shelf::new(self.shelf_run);
        e.pack = self.st.set.shelf_pack.clone();
        self.st.shelf.insert(e)
    }

    /// груз над баром или над полкой; true — отпускай
    pub fn shelf_over(&mut self, sid: u32, x: f64, y: f64) -> bool {
        // своё с полки на неё же не кладут
        if !self.st.set.shelf_on || self.dnd.shelf || self.st.shelf.as_ref().is_some_and(|e| e.stage == Stage::Work) {
            return false;
        }
        if self.surf_kind(sid) == Some(SKind::Bar) {
            let (out, ax, ay) = self.anchor(sid, R::new(x as i32, y as i32, 1, 1));
            let at = if crate::bar::vert(&self.st.set) { ay } else { ax };
            self.liquid_open(&out, Some(at), false);
        }
        let Some(l) = self.st.liquid.as_mut().filter(|l| !l.closing) else { return false };
        if !l.over {
            l.over = true;
            self.dirty(&SKind::Shelf);
        }
        true
    }

    /// груз ушёл: полка ждёт чуть-чуть — вдруг он идёт с бара к ней
    pub fn shelf_left(&mut self) {
        let Some(l) = self.st.liquid.as_mut().filter(|l| l.over) else { return };
        // пустая остаётся на вид той же, пока ждёт
        l.over = false;
        let id = l.id;
        self.dirty(&SKind::Shelf);
        self.shelf_after(GRACE, move |app| {
            if app.st.shelf.is_none() && app.st.liquid.as_ref().is_some_and(|l| l.id == id && !l.over && !l.empty) {
                app.shelf_tuck(false);
            }
        });
    }

    /// файлы на полку: брошены, выбраны или пришли командой
    pub fn shelf_take(&mut self, files: Vec<PathBuf>) {
        if self.st.shelf.as_ref().is_some_and(|e| e.stage == Stage::Work) {
            return self.toast_note("полка занята", "дождись, пока закончу с прошлыми файлами");
        }
        let files: Vec<PathBuf> = files.into_iter().filter(|p| p.is_absolute() && std::fs::symlink_metadata(p).is_ok()).take(MANY).collect();
        if files.is_empty() {
            return self.shelf_left();
        }
        if !self.shelf_shown() {
            let out = self.focus_out();
            self.liquid_open(&out, None, false);
        }
        if let Some(l) = self.st.liquid.as_mut() {
            (l.over, l.quiet) = (false, 0);
        }
        // груз на месте: теперь полке нужны клавиши
        for s in self.surfs.values().filter(|s| s.kind == SKind::Shelf && !s.closing) {
            s.layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            s.layer.commit();
        }
        if self.st.shelf.as_ref().is_none_or(|e| e.stage == Stage::Done) {
            self.shelf_new();
        }
        let Some(e) = self.st.shelf.as_mut() else { return };
        let had: std::collections::HashSet<PathBuf> = e.files.iter().map(|f| f.path.clone()).collect();
        e.files.extend(files.into_iter().filter(|p| !had.contains(p)).map(Bite::new));
        e.files.truncate(MANY);
        self.shelf_regroup();
        self.shelf_look();
        self.shelf_dirty();
    }

    /// набор сменился: чем он теперь сжимается
    fn shelf_regroup(&mut self) {
        let Some(e) = self.st.shelf.as_mut() else { return };
        let group = squeeze::kind_all(e.files.iter().map(|f| f.kind));
        let tools = craft::tools(e.files.iter().map(|f| (f.path.as_path(), f.kind)));
        let arc = tools.contains(&"unpack");
        let new = e.opts.fmt.is_empty() || group != e.group || arc != e.tools.contains(&"unpack");
        (e.group, e.tools) = (group, tools);
        if new {
            e.opts = opts(&self.st.set, group);
            if arc {
                e.opts.fmt = "unpack".into();
            }
            e.go(Stage::Shelf);
        }
        e.settle();
    }

    /// в стороне: вес (папку надо обойти) и картинки тех, кого видно, не больше раза на файл
    fn shelf_look(&mut self) {
        let Some(e) = &self.st.shelf else { return };
        let run = e.run;
        let heavy: Vec<PathBuf> = e.files.iter().filter(|f| f.size.is_none()).map(|f| f.path.clone()).collect();
        let faces: Vec<PathBuf> = e.files.iter().take(MAX).filter(|f| f.img.is_none() && f.kind == Kind::Image).map(|f| f.path.clone()).collect();
        let ask: Vec<(PathBuf, Kind)> = e.files.iter().take(PEEK).filter(|f| f.tells.is_none() && f.kind != Kind::Pack).map(|f| (f.path.clone(), f.kind)).collect();
        let (tx, pixel) = (self.tx.clone(), self.st.set.icon_pixel);
        std::thread::spawn(move || {
            ABLE.get_or_init(squeeze::able);
            let l = heavy.into_iter().map(|p| { let n = squeeze::total(std::slice::from_ref(&p)); (p, n) }).collect();
            let _ = tx.send(Msg::ShelfWeighed(run, l));
            for p in faces {
                use std::os::unix::fs::MetadataExt;
                let Some(m) = std::fs::metadata(&p).ok().and_then(|m| yami_px::icons::thumb(&p, m.mtime(), 2 * THUMB)) else { continue };
                let m = yami_px::icons::fit_in(m, 2 * THUMB, 2 * THUMB);
                let _ = tx.send(Msg::ShelfThumb(run, p, if pixel { crate::desktop::blocks(&m, 4) } else { m }));
            }
            for (p, k) in ask {
                let f = craft::peek(&p, k);
                if tx.send(Msg::ShelfTells(run, p, f)).is_err() {
                    break;
                }
            }
        });
    }

    pub fn shelf_weighed(&mut self, run: u64, l: Vec<(PathBuf, u64)>) {
        let now = self.st.set.shelf_now;
        let Some(e) = self.st.shelf.as_mut().filter(|e| e.run == run) else { return };
        let l: std::collections::HashMap<PathBuf, u64> = l.into_iter().collect();
        for f in &mut e.files {
            f.size = f.size.or_else(|| l.get(&f.path).copied());
        }
        if matches!(e.stage, Stage::Shelf | Stage::Detail) {
            e.settle();
            if now && e.stage == Stage::Shelf {
                self.shelf_go();
            }
        }
        self.dirty(&SKind::Shelf);
    }

    pub fn shelf_tells(&mut self, run: u64, p: PathBuf, f: Found) {
        let Some(e) = self.st.shelf.as_mut().filter(|e| e.run == run) else { return };
        if let Some(b) = e.files.iter_mut().find(|b| b.path == p) {
            b.tells = Some(f);
        }
        if f != 0 {
            self.dirty(&SKind::Shelf);
        }
    }

    pub fn shelf_thumb(&mut self, run: u64, p: PathBuf, m: Img) {
        let Some(e) = self.st.shelf.as_mut().filter(|e| e.run == run) else { return };
        let i = e.files.iter().position(|f| f.path == p);
        let o = e.done.as_ref().and_then(|d| d.from.iter().position(|f| *f == p));
        if let Some(b) = o.and_then(|i| e.outs.get_mut(i)).filter(|b| b.kind == Kind::Image) {
            b.img = Some(m.clone());
        }
        if let Some(b) = i.and_then(|i| e.files.get_mut(i)) {
            b.img = Some(m);
        }
        self.dirty(&SKind::Shelf);
    }

    // ── дело ────────────────────────────────────────────────────────────────

    fn shelf_go(&mut self) {
        let Some(e) = self.st.shelf.as_mut().filter(|e| matches!(e.stage, Stage::Shelf | Stage::Detail) && !e.files.is_empty()) else { return };
        if !e.can(&e.opts.fmt) {
            return;
        }
        let (run, tx, o) = (e.run, self.tx.clone(), e.opts.clone());
        let files = e.files.iter().map(|f| f.path.clone()).collect();
        e.go(Stage::Work);
        e.meter = Some(squeeze::start(files, o.clone(), move |d, t| {
            let _ = tx.send(Msg::ShelfDone(run, Box::new(d), t));
        }));
        let group = e.group;
        if self.st.set.shelf_keep {
            keep(&mut self.st.set, group, &o);
            self.settings_changed();
        }
        self.shelf_dirty();
        self.shelf_tick(run, 0);
    }

    /// ход дела: открытой полке — десять раз в секунду, бару — когда сменился процент
    fn shelf_tick(&mut self, run: u64, was: u64) {
        let shown = self.shelf_shown();
        let Some(e) = self.st.shelf.as_ref().filter(|e| e.run == run && e.stage == Stage::Work) else { return };
        let p = e.percent();
        if shown {
            self.dirty(&SKind::Shelf);
        } else if p != was {
            self.dirty(&SKind::Bar);
        }
        self.shelf_after(Duration::from_millis(if shown { 100 } else { 500 }), move |app| app.shelf_tick(run, p));
    }

    pub fn shelf_done(&mut self, run: u64, d: Done, took: Duration) {
        let Some(e) = self.st.shelf.as_mut().filter(|e| e.run == run && e.stage == Stage::Work) else { return };
        e.meter = None;
        log_info!("shelf: {} ok, {} kept, {} failed in {} ms", d.out.len(), d.kept, d.failed.len(), took.as_millis());
        for (_, why) in &d.failed {
            log_debug!("shelf failed: {} chars of reason", why.len());
        }
        let (out, from) = (d.out.clone(), d.from.clone());
        let bad = d.out.is_empty() && (d.kept == 0 || !d.failed.is_empty());
        let cancelled = d.cancelled;
        // картинка готового та же, что у исходного: второй раз её не читаем
        e.outs = out.iter().enumerate().map(|(i, p)| {
            let img = from.get(i).filter(|_| squeeze::kind_of(p) == Kind::Image).and_then(|f| e.files.iter().find(|b| b.path == *f)).and_then(|b| b.img.clone());
            Bite { img, ..Bite::new(p.clone()) }
        }).collect();
        e.done = Some(d);
        e.go(Stage::Done);
        let line = e.line(false);
        if self.st.set.shelf_trash && !cancelled {
            // итог уже на диске под своим именем; исходное — в корзину, откуда его можно вернуть
            self.desk_trash(from.into_iter().filter(|f| !out.contains(f)).collect());
        }
        if self.st.set.shelf_copy && !out.is_empty() {
            self.clip_files(out, false);
        }
        if self.shelf_shown() {
            if let Some(l) = self.st.liquid.as_mut() {
                l.quiet = 0;
            }
        } else {
            self.shelf_rest();
            if self.st.set.shelf_notify && !cancelled {
                if bad {
                    self.toast_note("с файлами не вышло", "исходные файлы целы");
                } else {
                    self.toast_note("файлы готовы", &line);
                }
            }
        }
        self.shelf_dirty();
        yami_px::trim_heap();
    }

    /// команда `shelf`: с файлами — на полку, без них — показать её или убрать
    pub fn shelf_cmd(&mut self, cmd: &str) {
        let files = parse(cmd);
        if !files.is_empty() {
            return self.shelf_take(files);
        }
        if self.shelf_shown() {
            return self.shelf_tuck(false);
        }
        let out = self.focus_out();
        self.liquid_open(&out, None, true);
    }

    /// капля с форматом: на полке — сразу за дело, в подробностях — только выбор
    pub fn shelf_fmt(&mut self, f: &'static str) {
        let Some(e) = self.st.shelf.as_mut().filter(|e| matches!(e.stage, Stage::Shelf | Stage::Detail) && e.can(f)) else { return };
        e.opts.fmt = f.into();
        if e.stage == Stage::Shelf {
            // эта капля влетит в файл, остальные просто втянутся
            for b in self.st.liquid.iter_mut().flat_map(|l| l.beads.iter_mut()) {
                b.hot = matches!(b.act, Act::ShelfFmt(x) if x == f);
            }
            self.shelf_go();
        }
        self.dirty(&SKind::Shelf);
    }

    pub fn shelf_op(&mut self, k: &str) {
        let stage = self.st.shelf.as_ref().map(|e| e.stage);
        match k {
            "close" => return self.shelf_tuck(true),
            "go" => return self.shelf_go(),
            "pick" => return self.shelf_pick(),
            "try" => return self.shelf_cmd("shelf"),
            "show" => {
                if self.shelf_shown() {
                    return self.shelf_tuck(false);
                }
                // течёт оттуда, где щёлкнули
                let (out, at) = match self.ptr {
                    Some((sid, x, y)) => {
                        let (out, ax, ay) = self.anchor(sid, R::new(x as i32, y as i32, 1, 1));
                        (out, Some(if crate::bar::vert(&self.st.set) { ay } else { ax }))
                    }
                    None => (self.focus_out(), None),
                };
                return self.liquid_open(&out, at, true);
            }
            "esc" if stage != Some(Stage::Detail) => return self.shelf_tuck(false),
            "enter" => {
                return match stage {
                    None => self.shelf_pick(),
                    Some(Stage::Shelf | Stage::Detail) => self.shelf_go(),
                    Some(Stage::Done) => self.shelf_op("open"),
                    Some(Stage::Work) => {}
                };
            }
            _ => {}
        }
        let Some(e) = self.st.shelf.as_mut() else { return };
        let o = &mut e.opts;
        match k {
            "small" | "normal" | "high" => o.quality = k.into(),
            "strip" => o.strip = !o.strip,
            "mute" => o.mute = !o.mute,
            "anon" => o.anon = !o.anon,
            "side" => next(if e.group == Kind::Image { SIDES } else { HEIGHTS }, &mut o.side),
            "fit" => next(FITS, &mut o.fit),
            "gif_w" => next(GIF_W, &mut o.gif_w),
            "gif_fps" => next(GIF_FPS, &mut o.gif_fps),
            "stop" => {
                if let Some(m) = &e.meter {
                    m.stop.store(true, Ordering::Relaxed);
                }
            }
            "detail" if e.stage == Stage::Shelf => e.go(Stage::Detail),
            "back" | "esc" if e.stage == Stage::Detail => e.go(Stage::Shelf),
            "again" if e.stage == Stage::Done => {
                e.done = None;
                e.outs.clear();
                e.go(Stage::Detail);
            }
            "open" | "folder" | "copy" => {
                let out = e.done.as_ref().map(|d| d.out.clone()).unwrap_or_default();
                let Some(p) = out.first() else { return };
                match k {
                    "open" if out.len() == 1 => App::spawn(&["xdg-open".into(), p.to_string_lossy().into_owned()]),
                    "copy" => self.clip_files(out, false),
                    _ => App::open_dir(p.parent().unwrap_or(p).to_string_lossy().into_owned()),
                }
                return self.shelf_tuck(false);
            }
            _ => return,
        }
        self.dirty(&SKind::Shelf);
    }

    /// щелчок по файлу — открыть
    pub fn shelf_open(&mut self, i: usize) {
        if let Some(f) = self.st.shelf.as_ref().and_then(|e| e.shown().get(i)) {
            App::spawn(&["xdg-open".into(), f.path.to_string_lossy().into_owned()]);
        }
    }

    /// убрать один файл с полки; последний уносит и её
    pub fn shelf_remove(&mut self, i: usize) {
        let Some(e) = self.st.shelf.as_mut().filter(|e| e.stage == Stage::Shelf && i < e.files.len()) else { return };
        e.files.remove(i);
        if e.files.is_empty() {
            return self.shelf_tuck(true);
        }
        self.shelf_regroup();
        self.shelf_look();
        self.shelf_dirty();
    }

    /// утащить файл с полки в любое окно; под «ещё N» — все сразу
    pub fn shelf_drag(&mut self, i: usize) {
        let Some(e) = &self.st.shelf else { return };
        let l = e.shown();
        let paths: Vec<PathBuf> = match l.get(i) {
            Some(f) => vec![f.path.clone()],
            None => l.iter().map(|f| f.path.clone()).collect(),
        };
        let origin = self.surfs.values().find(|s| s.kind == SKind::Shelf).map(|s| s.layer.wl_surface().clone());
        let (Some(origin), Some(first)) = (origin, l.get(i).or(l.first()).cloned()) else { return };
        let (n, side) = (paths.len(), THUMB + 8);
        let icon = self.dnd_paint(side, side, |ui, st| {
            thumb(ui, st, R::new(4, 4, THUMB, THUMB), &first, None, 0.0);
            if n > 1 {
                let (t, s) = (ui.t, n.to_string());
                let r = R::new(0, 0, ui.f.width(PX, &s) + 12, 20);
                ui.cv.notched(r, 2, t.red);
                ui.text_center(PX, r, &s, t.on_accent);
            }
        });
        // чужой программе — только копия: файл с полки никуда не девается
        if self.dnd_send(&origin, paths, icon, (-side / 2, -side / 2), DndAction::Copy) {
            self.dnd.shelf = true;
        }
    }

    /// выбрать файлы окном yami-files
    fn shelf_pick(&mut self) {
        if !crate::proc::have("yami-files") {
            return self.toast_note("нет yami-files", "перетащи файл на бар из любой программы");
        }
        let tx = self.tx.clone();
        let dir = yami_px::paths::xdg_dir("DOWNLOAD").unwrap_or_else(yami_px::paths::home);
        std::thread::spawn(move || {
            let mut c = std::process::Command::new("yami-files");
            c.args(["--pick", "open", "--multiple", "--title", tr("что сжать")]).arg("--folder").arg(dir);
            let Ok(o) = crate::proc::owned(&mut c).output() else { return };
            let l: Vec<PathBuf> = String::from_utf8_lossy(&o.stdout).lines().map(PathBuf::from).filter(|p| p.is_absolute()).collect();
            if o.status.success() && !l.is_empty() {
                let _ = tx.send(Msg::ShelfFiles(l));
            }
        });
    }

    /// выбор по кругу на вкладке настроек; false — ключ не отсюда
    pub fn shelf_cycle(&mut self, k: &str) -> bool {
        let s = &mut self.st.set;
        let list = |l: &[&str], v: &mut String| *v = l[l.iter().position(|x| x == v).map_or(0, |i| (i + 1) % l.len())].into();
        match k {
            "shelf_image" => list(&first(squeeze::IMAGE), &mut s.shelf_image),
            "shelf_video" => list(&first(squeeze::VIDEO), &mut s.shelf_video),
            "shelf_audio" => list(&first(squeeze::AUDIO), &mut s.shelf_audio),
            "shelf_pack" => list(squeeze::PACK, &mut s.shelf_pack),
            "shelf_quality" => list(&["small", "normal", "high"], &mut s.shelf_quality),
            "shelf_power" => list(&["quiet", "normal", "full"], &mut s.shelf_power),
            "shelf_side" => next(SIDES, &mut s.shelf_side),
            "shelf_height" => next(HEIGHTS, &mut s.shelf_height),
            "shelf_fit" => next(FITS, &mut s.shelf_fit),
            "shelf_gif_w" => next(GIF_W, &mut s.shelf_gif_w),
            "shelf_gif_fps" => next(GIF_FPS, &mut s.shelf_gif_fps),
            "shelf_hold" => next(HOLD, &mut s.shelf_hold),
            "shelf_dir_apply" => {
                s.shelf_dir = self.st.shelf_field.text.trim().to_string();
                s.sanitize();
                self.st.field_focus = None;
            }
            _ => return false,
        }
        self.settings_changed();
        true
    }
}

/// что можно предлагать первым: форматы и чистка
fn first(l: &[&'static str]) -> Vec<&'static str> {
    [l, &["clean"]].concat()
}

/// формат на вкладке настроек
fn fmt_text(v: &str) -> &str {
    if v == "clean" { "только почистить" } else { v }
}

fn hold_text(v: i32) -> String {
    if v == 0 { tr("пока не уберу").into() } else { secs(v as u64) }
}

fn next(l: &[i32], v: &mut i32) {
    *v = l[l.iter().position(|x| x == v).map_or(0, |i| (i + 1) % l.len())];
}

/// выбор карточки из настроек
fn opts(s: &crate::config::Settings, k: Kind) -> Opts {
    let fmt = match k {
        Kind::Image => &s.shelf_image,
        Kind::Video => &s.shelf_video,
        Kind::Audio => &s.shelf_audio,
        Kind::Pack => &s.shelf_pack,
    };
    Opts {
        fmt: fmt.clone(),
        quality: s.shelf_quality.clone(),
        side: if k == Kind::Image { s.shelf_side } else { s.shelf_height },
        fit: s.shelf_fit,
        mute: s.shelf_mute,
        strip: s.shelf_strip,
        anon: s.shelf_anon,
        gif_w: s.shelf_gif_w,
        gif_fps: s.shelf_gif_fps,
        power: s.shelf_power.clone(),
        dir: folder(&s.shelf_dir),
    }
}

/// «~/Готовое» → путь; пусто — рядом с исходным
fn folder(d: &str) -> Option<PathBuf> {
    let d = d.trim();
    let p = match d.strip_prefix('~') {
        Some(r) => crate::config::home().join(r.trim_start_matches('/')),
        None => PathBuf::from(d),
    };
    p.is_absolute().then_some(p)
}

/// выбранное на карточке становится обычным
fn keep(s: &mut crate::config::Settings, k: Kind, o: &Opts) {
    match k {
        // чистка запоминается как формат, остальные приёмы — дело одного раза
        _ if is_tool(&o.fmt) => {
            s.shelf_anon = o.anon;
            match k {
                _ if o.fmt != "clean" => {}
                Kind::Image => s.shelf_image = o.fmt.clone(),
                Kind::Video => (s.shelf_video, s.shelf_mute) = (o.fmt.clone(), o.mute),
                Kind::Audio => s.shelf_audio = o.fmt.clone(),
                Kind::Pack => {}
            }
        }
        _ if is_pack(&o.fmt) => s.shelf_pack = o.fmt.clone(),
        Kind::Image => (s.shelf_image, s.shelf_side) = (o.fmt.clone(), o.side),
        Kind::Video => {
            (s.shelf_video, s.shelf_height, s.shelf_fit, s.shelf_mute) = (o.fmt.clone(), o.side, o.fit, o.mute);
            (s.shelf_gif_w, s.shelf_gif_fps) = (o.gif_w, o.gif_fps);
        }
        Kind::Audio => s.shelf_audio = o.fmt.clone(),
        Kind::Pack => {}
    }
    s.shelf_quality = o.quality.clone();
    if !is_pack(&o.fmt) && !is_tool(&o.fmt) {
        s.shelf_strip = o.strip;
    }
}

// ── настройки ───────────────────────────────────────────────────────────────

/// значения из файла настроек — только те, что умеет squeeze.rs; папка — путь от корня или от дома
pub fn sanitize(s: &mut crate::config::Settings) {
    let d = crate::config::Settings::default();
    let fix = |v: &mut String, l: &[&str], or: String| {
        if !l.contains(&v.as_str()) {
            *v = or;
        }
    };
    fix(&mut s.shelf_image, &first(squeeze::IMAGE), d.shelf_image);
    fix(&mut s.shelf_video, &first(squeeze::VIDEO), d.shelf_video);
    fix(&mut s.shelf_audio, &first(squeeze::AUDIO), d.shelf_audio);
    fix(&mut s.shelf_pack, squeeze::PACK, d.shelf_pack);
    fix(&mut s.shelf_quality, &["small", "normal", "high"], "normal".into());
    fix(&mut s.shelf_power, &["quiet", "normal", "full"], "normal".into());
    s.shelf_side = if s.shelf_side <= 0 { 0 } else { s.shelf_side.clamp(64, 16384) };
    s.shelf_height = if s.shelf_height <= 0 { 0 } else { s.shelf_height.clamp(64, 8192) };
    s.shelf_gif_w = if s.shelf_gif_w <= 0 { 0 } else { s.shelf_gif_w.clamp(64, 4096) };
    s.shelf_gif_fps = s.shelf_gif_fps.clamp(1, 50);
    s.shelf_fit = if s.shelf_fit <= 0 { 0 } else { s.shelf_fit.clamp(1, 4096) };
    s.shelf_hold = if s.shelf_hold <= 0 { 0 } else { s.shelf_hold.clamp(5, 86_400) };
    s.shelf_dir.retain(|c| !c.is_control());
    if s.shelf_dir.len() > 1024 || folder(&s.shelf_dir).is_none() {
        s.shelf_dir.clear();
    }
}

fn label<'a>(l: &'a [(&str, &'a str)], v: &str) -> &'a str {
    l.iter().find(|x| x.0 == v).map_or(l[0].1, |x| x.1)
}

/// вкладка «полка»
pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let (l, r) = (b.x, b.x + half + 20);
    let mut y = b.y;
    ui.toggle(R::new(l, y, half, 40), "полка для файлов", "перетащи файл на бар", s.shelf_on, Act::SBool("shelf_on"));
    ui.toggle(R::new(r, y, half, 40), "без вопросов", "бросил — сразу за дело", s.shelf_now, Act::SBool("shelf_now"));
    y += 52;
    y = title(ui, b.x, y, b.w, "во что сжимать");
    opt_btn(ui, R::new(l, y, half, 26), "картинки", fmt_text(&s.shelf_image), Act::SCycle("shelf_image"));
    opt_btn(ui, R::new(r, y, half, 26), "видео", fmt_text(&s.shelf_video), Act::SCycle("shelf_video"));
    y += 32;
    opt_btn(ui, R::new(l, y, half, 26), "звук", fmt_text(&s.shelf_audio), Act::SCycle("shelf_audio"));
    opt_btn(ui, R::new(r, y, half, 26), "прочее", &s.shelf_pack, Act::SCycle("shelf_pack"));
    y += 40;
    y = title(ui, b.x, y, b.w, "как сжимать");
    opt_btn(ui, R::new(l, y, half, 26), "качество", label(QUALITY, &s.shelf_quality), Act::SCycle("shelf_quality"));
    opt_btn(ui, R::new(r, y, half, 26), "занимает", label(POWER, &s.shelf_power), Act::SCycle("shelf_power"));
    y += 32;
    opt_btn(ui, R::new(l, y, half, 26), "картинка до", &px_text(s.shelf_side), Act::SCycle("shelf_side"));
    opt_btn(ui, R::new(r, y, half, 26), "видео до", &high_text(s.shelf_height), Act::SCycle("shelf_height"));
    y += 32;
    opt_btn(ui, R::new(l, y, half, 26), "гифка до", &px_text(s.shelf_gif_w), Act::SCycle("shelf_gif_w"));
    opt_btn(ui, R::new(r, y, half, 26), "кадров", &crate::tf!("{} к/с", "{} fps", "{} qps", s.shelf_gif_fps), Act::SCycle("shelf_gif_fps"));
    y += 32;
    opt_btn(ui, R::new(l, y, b.w, 26), "видео mp4 уложить в", &fit_text(s.shelf_fit), Act::SCycle("shelf_fit"));
    y += 36;
    ui.toggle(R::new(l, y, half, 40), "без сведений", "место и камера", s.shelf_strip, Act::SBool("shelf_strip"));
    ui.toggle(R::new(r, y, half, 40), "видео без звука", "только картинка", s.shelf_mute, Act::SBool("shelf_mute"));
    y += 52;
    ui.toggle(R::new(l, y, b.w, 40), "почищенным файлам — новое имя", "без даты и номера кадра", s.shelf_anon, Act::SBool("shelf_anon"));
    y += 52;
    y = title(ui, b.x, y, b.w, "куда");
    let shown = if s.shelf_dir.is_empty() { "рядом с исходным файлом" } else { s.shelf_dir.as_str() };
    ui.field(R::new(b.x, y, b.w - 130, 30), &st.shelf_field, shown, st.field_focus == Some("shelf_dir"), false, Act::SField("shelf_dir"));
    ui.button(R::new(b.right() - 120, y + 2, 120, 26), "применить", "check", Tone::Primary, false, true, Act::SCycle("shelf_dir_apply"));
    y += 40;
    ui.toggle(R::new(l, y, half, 40), "исходное — в корзину", "когда новый файл готов", s.shelf_trash, Act::SBool("shelf_trash"));
    ui.toggle(R::new(r, y, half, 40), "сразу в буфер", "готовый файл — вставить в чат", s.shelf_copy, Act::SBool("shelf_copy"));
    y += 52;
    y = title(ui, b.x, y, b.w, "поведение");
    ui.toggle(R::new(l, y, half, 40), "помнить выбор", "с полки — в настройки", s.shelf_keep, Act::SBool("shelf_keep"));
    ui.toggle(R::new(r, y, half, 40), "сказать, что готово", "если полка убрана", s.shelf_notify, Act::SBool("shelf_notify"));
    y += 46;
    opt_btn(ui, R::new(l, y, half, 26), "файлы ждут в баре", &hold_text(s.shelf_hold), Act::SCycle("shelf_hold"));
    ui.button(R::new(r, y - 2, half, 30), "попробовать", "download", Tone::Primary, false, true, Act::Shelf("try"));
}

// ── снимки ──────────────────────────────────────────────────────────────────

/// `shot shelf[-over|-empty|-one|-video|-gif|-pack|-unpack|-detail|-clean|-pdf|-join|-work|-done|-cleaned|-many|-fail]`: полка целиком вытекла из бара
pub fn mock(st: &mut State, f: &mut Fonts, what: &str, bar: Option<R>, screen: (i32, i32)) {
    let mut e = Shelf::new(1);
    let back = |ms: u64| Instant::now().checked_sub(Duration::from_millis(ms)).unwrap_or_else(Instant::now);
    let t = st.t;
    // картинка из цветов темы: горы под солнцем, у каждой свой сдвиг
    let face = |n: i32| {
        let (w, h) = (64, if n % 2 == 0 { 64 } else { 48 });
        let px = (0..w * h).map(|i| {
            let (x, y) = (i % w / 4, i / w / 4);
            let hill = 8 + ((x + n * 5) % 9 - 4).abs();
            let c = if y > hill { t.red.lerp(t.bg, 0.25) } else if (x - 11).pow(2) + (y - 4).pow(2) < 6 { t.ember } else { t.surface.lerp(t.blood, y as f32 / 14.0) };
            c.alpha(1.0).premul()
        });
        Img { w, h, px: px.collect() }
    };
    let bites = |l: &[(&str, u64)]| {
        let one = |(i, (n, s)): (usize, &(&str, u64))| {
            let kind = squeeze::by_name(Path::new(n));
            Bite { size: Some(*s), kind, icon: if n.contains('.') { icon_of(kind) } else { "folder" }, img: (kind == Kind::Image).then(|| face(i as i32)), ..Bite::new(PathBuf::from("/tmp").join(n)) }
        };
        l.iter().enumerate().map(one).collect::<Vec<_>>()
    };
    let photos = [("IMG_2041.png", 8_912_400), ("IMG_2042.png", 7_120_000), ("poster.png", 3_406_000)];
    let more = [("cover.png", 1_200_000), ("map.png", 640_000), ("IMG_2043.png", 5_100_000), ("IMG_2044.png", 4_300_000)];
    e.files = bites(&photos);
    match what {
        "one" | "fail" | "cleaned" => {
            e.files.truncate(1);
            e.files[0].tells = Some(scour::PLACE | scour::CAMERA);
        }
        "video" | "gif" => e.files = bites(&[("yami-rec 2026-12-28.mp4", 148_000_000)]),
        "join" => e.files = bites(&[("IMG_2050.mp4", 48_000_000), ("IMG_2051.mp4", 31_000_000), ("IMG_2052.mp4", 12_400_000)]),
        "unpack" => e.files = bites(&[("photos.zip", 91_000_000)]),
        "pack" => e.files = bites(&[("project", 91_000_000), ("notes.txt", 12_000)]),
        "many" => e.files.extend(bites(&more)),
        _ => {}
    }
    e.group = squeeze::kind_all(e.files.iter().map(|f| f.kind));
    e.opts = opts(&st.set, e.group);
    e.pack = st.set.shelf_pack.clone();
    e.tools = craft::tools(e.files.iter().map(|f| (f.path.as_path(), f.kind)));
    match what {
        "gif" | "clean" | "pdf" | "join" | "unpack" => e.opts.fmt = what.into(),
        "cleaned" => e.opts.fmt = "clean".into(),
        _ => {}
    }
    (e.stage, e.born) = match what {
        "work" => (Stage::Work, back(9_000)),
        "done" | "many" | "fail" | "cleaned" => (Stage::Done, back(2_000)),
        "detail" | "gif" | "video" | "clean" | "pdf" | "join" => (Stage::Detail, back(2_000)),
        _ => (Stage::Shelf, back(2_000)),
    };
    let m = Meter::default();
    m.permille.store(610, Ordering::Relaxed);
    m.done.store(1, Ordering::Relaxed);
    e.meter = Some(Arc::new(m));
    e.done = Some(match what {
        "fail" => Done { failed: vec![("IMG_2041.png".into(), tr("слишком большая картинка").into())], ..Default::default() },
        "many" => Done { before: 25_578_400, after: 3_204_000, kept: 1, failed: vec![("map.png".into(), tr("слишком большая картинка").into())], ..Default::default() },
        "cleaned" => Done { before: 8_912_400, after: 8_871_000, found: scour::PLACE | scour::CAMERA | scour::DATE, ..Default::default() },
        _ => Done { before: 19_438_400, after: 2_604_000, ..Default::default() },
    });
    if matches!(what, "done" | "many" | "cleaned") {
        e.outs = e.files.iter().map(|b| Bite { img: b.img.clone(), kind: b.kind, ..Bite::new(if what == "cleaned" { b.path.with_file_name("IMG_2041-clean.png") } else { b.path.with_extension("webp") }) }).collect();
        if let Some(d) = &mut e.done {
            d.out = e.outs.iter().map(|b| b.path.clone()).collect();
        }
    }
    let mut l = pour(&st.set, "", bar, screen, None);
    (l.over, l.empty) = (what == "over", what == "empty");
    st.shelf = (!matches!(what, "over" | "empty")).then_some(e);
    // места капель зависят от места поверхности, а оно — от плашки
    for _ in 0..2 {
        plan(f, st.shelf.as_ref(), &mut l, None);
        l.rest();
    }
    st.liquid = Some(l);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_files_travel_in_pieces() {
        let l: Vec<PathBuf> = (0..300).map(|i| PathBuf::from(format!("/tmp/папка с пробелом/файл {i}.png"))).collect(); // i18n-ok
        let w = wire(&l);
        assert!(w.len() > 1 && w.iter().all(|s| s.len() < 4000));
        assert_eq!(w.iter().flat_map(|s| parse(s)).collect::<Vec<_>>(), l);
        assert_eq!(wire(&[]), ["shelf"]);
        assert!(parse("shelf http://x/y relative.png").is_empty());
    }

    #[test]
    fn card_shows_only_what_matters() {
        let s = crate::config::Settings::default();
        let mut e = Shelf::new(1);
        e.group = Kind::Video;
        e.opts = opts(&s, Kind::Video);
        assert_eq!(e.rows(), [Row::Formats, Row::Packs, Row::Quality, Row::Size, Row::Flags]);
        e.opts.fmt = "gif".into();
        assert_eq!(e.rows(), [Row::Formats, Row::Packs, Row::Gif, Row::Flags]);
        e.opts.fmt = "zip".into();
        assert_eq!(e.rows(), [Row::Formats, Row::Packs, Row::Quality]);
        e.group = Kind::Pack;
        assert_eq!(e.rows(), [Row::Packs, Row::Quality]);
        // приёмы: чистка ничего не пережимает, склейке нужны размер и звук
        let l = |n: &[&str]| n.iter().map(|n| Bite { kind: squeeze::by_name(Path::new(n)), ..Bite::new(PathBuf::from("/tmp").join(n)) }).collect::<Vec<_>>();
        let look = |e: &mut Shelf, f: &str| {
            e.group = squeeze::kind_all(e.files.iter().map(|f| f.kind));
            e.tools = craft::tools(e.files.iter().map(|f| (f.path.as_path(), f.kind)));
            e.opts = Opts { fmt: f.into(), ..opts(&s, e.group) };
            (e.rows(), e.flags().iter().map(|f| f.3).collect::<Vec<_>>())
        };
        e.files = l(&["a.mp4", "b.mov"]);
        assert_eq!(look(&mut e, "clean"), (vec![Row::Formats, Row::Packs, Row::Tools, Row::Flags], vec!["anon", "mute"]));
        assert_eq!(look(&mut e, "join"), (vec![Row::Formats, Row::Packs, Row::Tools, Row::Quality, Row::Size, Row::Flags], vec!["mute"]));
        e.files = l(&["a.jpg"]);
        assert_eq!(look(&mut e, "pdf"), (vec![Row::Formats, Row::Packs, Row::Tools, Row::Quality, Row::Size], vec![]));
        assert_eq!((e.can("clean"), e.can("join"), e.tools.clone()), (true, false, vec!["clean", "pdf"]));
        e.files = l(&["a.tar.gz"]);
        assert_eq!(look(&mut e, "unpack"), (vec![Row::Packs, Row::Tools], vec![]));
        // вид, который чистить не умеем: выбор сам уходит на формат
        e.files = l(&["a.tiff"]);
        look(&mut e, "clean");
        e.settle();
        assert_eq!(e.opts.fmt, "webp");
    }

    #[test]
    fn remembered_choice_comes_back() {
        let mut s = crate::config::Settings::default();
        let mut o = opts(&s, Kind::Image);
        (o.fmt, o.side, o.strip) = ("avif".into(), 1920, false);
        keep(&mut s, Kind::Image, &o);
        assert_eq!(opts(&s, Kind::Image), o);
        // архив картинок не меняет формат картинок
        o.fmt = "7z".into();
        keep(&mut s, Kind::Image, &o);
        assert_eq!((s.shelf_image.as_str(), s.shelf_pack.as_str()), ("avif", "7z"));
        // склейка и pdf — на один раз, чистка остаётся
        (o.fmt, o.anon) = ("pdf".into(), true);
        keep(&mut s, Kind::Image, &o);
        assert_eq!((s.shelf_image.as_str(), s.shelf_anon), ("avif", true));
        o.fmt = "clean".into();
        keep(&mut s, Kind::Image, &o);
        sanitize(&mut s);
        assert_eq!(s.shelf_image, "clean");
    }

    #[test]
    fn folder_must_be_a_place() {
        assert_eq!(folder(""), None);
        assert_eq!(folder("здесь"), None); // i18n-ok
        assert_eq!(folder("~/a b"), Some(crate::config::home().join("a b")));
        assert_eq!(folder("/srv/x"), Some(PathBuf::from("/srv/x")));
    }
}
