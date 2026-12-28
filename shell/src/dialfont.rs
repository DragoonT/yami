// Выбор шрифта из всех установленных — один список на все места: шелл, файлы, просмотр, программы,
// терминал, экран блокировки и каждый виджет часов. Список собирает нить через fc-list: только шрифты, где
// есть все цифры, без цветных эмодзи; терминалу — моноширинные. Образцы рисуются самим шрифтом
// (yami_px::digits) и открываются по мере прокрутки: за кадр — сколько успеется, а уехавшие далеко
// закрываются. Закрыли список — в памяти остаются только шрифты часов.

use crate::app::{App, Msg, SKind, State};
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::{num_text, title};
use crate::ui::{Act, Cur, Tone, Ui};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use yami_px::digits::Digits;

/// кому выбираем: виджеты часов — своим номером (он всегда больше нуля и невелик), остальные — здесь
pub const LOCK: u32 = 0;
pub const SHELL: u32 = u32::MAX;
pub const FILES: u32 = u32::MAX - 1;
pub const VIEW: u32 = u32::MAX - 2;
pub const UI: u32 = u32::MAX - 3;
pub const MONO: u32 = u32::MAX - 4;
pub const LYRICS: u32 = u32::MAX - 5;

/// не виджет часов
pub fn special(target: u32) -> bool {
    matches!(target, LOCK | SHELL | FILES | VIEW | UI | MONO | LYRICS)
}

/// шрифт для текста, а не для цифр часов
fn words(target: u32) -> bool {
    special(target) && target != LOCK
}

/// шрифт рисует сам yami: пиксельный подгоняется под его вёрстку
fn inside(target: u32) -> bool {
    matches!(target, SHELL | FILES | VIEW | LYRICS)
}

/// обычные шрифты, лучшие для интерфейса на 13–14 px (проверены в шелле с хинтингом yami-px ft.rs), и
/// хорошие моноширинные: в списке они первыми
const SANS: &[&str] = &[
    "Inter", "Adwaita Sans", "Noto Sans", "Open Sans", "Roboto", "IBM Plex Sans", "Cantarell", "Fira Sans", "Ubuntu", "PT Sans", "Source Sans 3", "Rubik",
    "Manrope", "Golos Text", "Lato", "Liberation Sans", "DejaVu Sans",
];
const CODE: &[&str] = &[
    "Monocraft", "Terminess Nerd Font Mono", "Cozette", "JetBrains Mono", "JetBrainsMono Nerd Font", "Fira Code", "Iosevka", "Hack", "Cascadia Code", "Source Code Pro", "Noto Sans Mono",
    "DejaVu Sans Mono", "Liberation Mono",
];
/// образцов в памяти, не считая видимых
const KEEP: usize = 48;
/// сколько открывать шрифты за один кадр
const BUDGET: Duration = Duration::from_millis(8);

pub type Dial = Option<Rc<RefCell<Digits>>>;
/// открытые шрифты часов по имени из настроек; None — не открылся, часы рисует шелл
pub type Dials = RefCell<HashMap<String, Dial>>;

/// шрифт по имени из настроек; "" — как у шелла
pub fn dial(st: &State, name: &str) -> Dial {
    if name.is_empty() {
        return None;
    }
    if let Some(d) = st.dials.borrow().get(name) {
        return d.clone();
    }
    let d = Digits::load(name).map(|d| Rc::new(RefCell::new(d)));
    st.dials.borrow_mut().insert(name.to_string(), d.clone());
    d
}

#[derive(Clone, PartialEq, Debug)]
pub struct Style {
    pub name: String,
    file: String,
    index: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Family {
    pub name: String,
    pub styles: Vec<Style>,
    /// моноширинный: по отметке в файле, а у кого её нет (Noto Sans Mono) — по имени
    mono: bool,
    /// есть буквы языка интерфейса
    letters: bool,
    /// из своей папки (fontfiles.rs): его можно убрать
    own: bool,
}

/// открытый список
pub struct Pick {
    pub target: u32,
    pub q: crate::ui::Field,
    /// None — нить ещё собирает
    list: Option<Vec<Family>>,
    samples: RefCell<HashMap<String, Option<Digits>>>,
}

/// имя в настройках: «Inter» или «Inter:style=Bold»
fn split(name: &str) -> (&str, &str) {
    name.split_once(":style=").unwrap_or((name, ""))
}

/// подпись значения: «Inter Bold»
pub fn shown(name: &str) -> String {
    match split(name) {
        ("", _) => crate::i18n::tr("как у шелла").to_string(),
        (f, "") => f.to_string(),
        (f, s) => format!("{f} {s}"),
    }
}

/// имя, которое настройки сохранят как есть (config::sanitize): без кавычек и разделителей
pub fn good_name(f: &str) -> bool {
    !f.is_empty() && !f.starts_with('.') && f.chars().count() <= 40 && !f.contains(['"', '\'', '\\', '`', '$', ';', ',', '{', '}', '<', '>', '|', '&', '#', '=', ':'])
}

fn list(args: &[&str]) -> String {
    let c = std::process::Command::new("fc-list").args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    c.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// язык fontconfig для букв интерфейса
fn ui_lang() -> &'static str {
    match yami_px::i18n::code() {
        "ru" => "ru",
        "uk" => "uk",
        "pl" => "pl",
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        "pt-BR" => "pt",
        _ => "en",
    }
}

fn scan(target: u32) -> Vec<Family> {
    let out = list(&["-f", "%{family[0]}\x1f%{style[0]}\x1f%{file}\x1f%{index}\x1f%{color}\x1f%{variable}\x1f%{spacing}\n", ":charset=30 31 32 33 34 35 36 37 38 39"]);
    let with = if words(target) { list(&["-f", "%{family[0]}\n", &format!(":lang={}", ui_lang())]) } else { String::new() };
    let mut v = parse(&out, &crate::fontfiles::dir().to_string_lossy());
    for f in &mut v {
        f.letters = !words(target) || with.lines().any(|l| l == f.name);
    }
    order(v, target)
}

/// что показывать этому месту и в каком порядке: свои, дальше проверенные, дальше по алфавиту
fn order(mut v: Vec<Family>, target: u32) -> Vec<Family> {
    match target {
        MONO => v.retain(|f| f.mono),
        // первая карточка и есть Tiny5
        SHELL | UI => v.retain(|f| f.name != "Tiny5"),
        _ => {}
    }
    v.sort_by_key(|f| {
        let pixel = yami_px::font::is_pixel_family(&f.name) && !f.name.contains("Zen Hei");
        let best = |l: &[&str]| l.iter().position(|x| *x == f.name).unwrap_or(l.len());
        let rank = match target {
            MONO => best(CODE),
            // в вёрстку yami пиксельные, кроме Tiny5, встают с подгонкой — в конец
            _ if words(target) => best(SANS) + if inside(target) && pixel { 100 } else { 0 },
            // часам пиксельные подходят сами
            _ => usize::from(!pixel),
        };
        (!f.own, !f.letters, rank, f.name.to_lowercase())
    });
    v
}

fn parse(out: &str, own: &str) -> Vec<Family> {
    let mut by: std::collections::BTreeMap<String, Family> = Default::default();
    for l in out.lines() {
        let c: Vec<&str> = l.split('\x1f').collect();
        // переменный шрифт целиком — без начертания; его именованные варианты идут своими строками
        if c.len() < 7 || c[4] == "True" || c[5] == "True" {
            continue;
        }
        let (family, style) = (c[0].trim(), c[1].trim());
        if !good_name(family) {
            continue;
        }
        let f = by.entry(family.to_lowercase()).or_insert_with(|| {
            let low = family.to_lowercase();
            // 90 — двойная ширина у иероглифов, 100 — моно, 110 — растровая клетка
            let mono = c[6].trim().parse::<i32>().is_ok_and(|s| s >= 90) || low.split(' ').any(|w| matches!(w, "mono" | "monospace" | "code" | "console"));
            Family { name: family.into(), styles: vec![], mono, letters: true, own: false }
        });
        f.own |= std::path::Path::new(c[2]).starts_with(own);
        if !f.styles.iter().any(|s| s.name.eq_ignore_ascii_case(style)) {
            f.styles.push(Style { name: style.into(), file: c[2].into(), index: c[3].trim().parse().unwrap_or(0) });
        }
    }
    let mut v: Vec<Family> = by.into_values().collect();
    for f in &mut v {
        f.styles.sort_by_key(|s| (weight(&s.name), s.name.clone()));
    }
    v
}

/// порядок начертаний: обычное первым, дальше от тонкого к жирному, курсив после прямых
fn weight(s: &str) -> u32 {
    let l = s.to_lowercase();
    let i = if l.contains("italic") || l.contains("oblique") { 100 } else { 0 };
    let base = l.replace("italic", "").replace("oblique", "");
    i + match base.trim() {
        "regular" | "normal" | "book" | "roman" | "" => 0,
        "thin" | "hairline" => 1,
        "extralight" | "ultralight" => 2,
        "light" => 3,
        "medium" => 4,
        "semibold" | "demibold" => 5,
        "bold" => 6,
        "extrabold" | "ultrabold" => 7,
        "black" | "heavy" => 8,
        _ => 20,
    }
}

fn found(p: &Pick) -> Vec<&Family> {
    let q = p.q.text.trim().to_lowercase();
    // без букв языка — только если искали по имени или шрифт свой
    p.list.iter().flatten().filter(|f| if q.is_empty() { f.letters || f.own } else { f.name.to_lowercase().contains(&q) }).collect()
}

/// имя для настроек: у обычного начертания хвоста нет
fn full(f: &Family, s: &Style) -> String {
    if f.styles.first() == Some(s) { f.name.clone() } else { format!("{}:style={}", f.name, s.name) }
}

/// что сейчас стоит у цели
fn current(st: &State, target: u32) -> &str {
    let s = &st.set;
    match target {
        LOCK => &s.font_lock,
        SHELL => &s.font_shell,
        FILES => &s.font_files,
        VIEW => &s.font_view,
        UI => &s.font_ui,
        MONO => &s.font_mono,
        LYRICS => &s.music.lyr_font,
        id => s.widgets.iter().find(|w| w.id == id).map(|w| w.clock_font.as_str()).unwrap_or(""),
    }
}

fn slot(s: &mut crate::config::Settings, target: u32) -> Option<&mut String> {
    Some(match target {
        LOCK => &mut s.font_lock,
        SHELL => &mut s.font_shell,
        FILES => &mut s.font_files,
        VIEW => &mut s.font_view,
        UI => &mut s.font_ui,
        MONO => &mut s.font_mono,
        LYRICS => &mut s.music.lyr_font,
        id => &mut s.widget_mut(id)?.clock_font,
    })
}

/// шрифт убрали: где он стоял, там снова обычный; true — где-то стоял
pub fn leave(s: &mut crate::config::Settings, family: &str) -> bool {
    let ids: Vec<u32> = s.widgets.iter().map(|w| w.id).chain([LOCK, SHELL, FILES, VIEW, UI, MONO, LYRICS]).collect();
    let mut hit = false;
    for id in ids {
        if let Some(f) = slot(s, id).filter(|f| split(f).0 == family) {
            f.clear();
            hit = true;
        }
    }
    hit
}

/// первые карточки: значения, которых нет в списке шрифтов
fn presets(target: u32, plain: bool) -> &'static [&'static str] {
    match target {
        // у гладкого вида свой шрифт шелла и так системный: одной карточки хватает
        SHELL if plain => &[""],
        SHELL | FILES | VIEW | UI => &["", "sans"],
        _ => &[""],
    }
}

/// подпись значения у места: пустое у каждого значит своё
pub fn label(target: u32, name: &str, plain: bool) -> String {
    match (target, name) {
        (SHELL, "") if plain => crate::i18n::tr("системный").to_string(),
        (UI | SHELL, "") => crate::i18n::tr("Tiny5 (пиксельный)").to_string(),
        (MONO, "") => crate::i18n::tr(if crate::fonttab::has("Monocraft") { "Monocraft (пиксельный)" } else { "Terminess (пиксельный)" }).to_string(),
        (UI | SHELL | FILES | VIEW, "sans") => crate::i18n::tr("системный").to_string(),
        _ => shown(name),
    }
}

/// чем рисовать образец: пустое и «sans» — тем, что за ними стоит; "" — шрифтом шелла
fn real(st: &State, target: u32, name: &str) -> String {
    match (target, name) {
        (SHELL, "") if st.set.preset == "plain" => "sans".into(),
        (SHELL | UI, "") => "Tiny5".into(),
        (MONO, "") => if crate::fonttab::has("Monocraft") { "Monocraft" } else { "Terminess Nerd Font Mono" }.into(),
        _ => match name {
            "" if words(target) && !st.set.font_shell.is_empty() => st.set.font_shell.clone(),
            "" if words(target) => if st.set.preset == "plain" { "sans" } else { "Tiny5" }.into(),
            n => n.into(),
        },
    }
}

/// образец в карточке: часам — цифры, терминалу — код, остальным — слова на языке интерфейса
fn sample(target: u32, letters: bool) -> &'static str {
    match target {
        MONO => "0O 1lI {=>}",
        _ if words(target) => if letters { crate::i18n::tr("Привет, мир") } else { "Hello, 123" },
        _ => "12:34",
    }
}

/// кегль, при котором строка влезает
fn fit(ui: &mut Ui, mut d: Option<&mut Digits>, s: &str, w: i32, from: u16, to: u16) -> u16 {
    let mut big = from;
    while big > to && ui.num_w(d.as_deref_mut(), big, s) > w {
        big -= 2;
    }
    big
}

/// список вместо вкладки: сверху крупный образец и начертание, ниже — карточки шрифтов
pub fn draw(ui: &mut Ui, st: &State, p: &Pick, b: R) {
    let t = ui.t;
    let cur = current(st, p.target);
    let family = split(cur).0;
    let what = match p.target {
        LOCK => "шрифт часов на блокировке",
        SHELL => "шрифт шелла",
        FILES => "шрифт файлов",
        VIEW => "шрифт просмотра картинок",
        UI => "шрифт программ",
        MONO => "шрифт терминала",
        LYRICS => "шрифт текста песен",
        _ => "шрифт циферблата",
    };
    let mut y = title(ui, b.x, b.y, b.w, what);
    let aw = 190;
    ui.button(R::new(b.x, y, 100, 26), "назад", "left", Tone::Plain, false, true, Act::FClose);
    ui.field(R::new(b.x + 108, y, b.w - 116 - aw, 26), &p.q, "название шрифта", st.field_focus == Some("dial"), false, Act::SField("dial"));
    ui.button(R::new(b.right() - aw, y, aw, 26), "добавить файл…", "plus", Tone::Plain, false, !st.font_busy, Act::FAdd);
    y += 34;
    if !st.font_note.is_empty() {
        ui.text_in(PX, R::new(b.x, y - 4, b.w, 20), &st.font_note, t.text_dim);
        y += 22;
    }
    // образец тем шрифтом, что стоит
    let r = R::new(b.x, y, b.w, 104);
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, t.border));
    let d = dial(st, &real(st, p.target, cur));
    let broken = !cur.is_empty() && d.is_none();
    let mut d = d.as_ref().map(|d| d.borrow_mut());
    let pixel = d.as_ref().is_some_and(|d| d.is_pixel()) || {
        // свой у шелла — Tiny5, пока не выбран обычный
        let own = st.set.font_family();
        cur.is_empty() && d.is_none() && (own.is_empty() || yami_px::font::is_pixel_family(&own))
    };
    let iw = 230;
    let x = r.right() - iw - 12;
    let room = x - r.x - 34;
    if words(p.target) {
        let (a, c) = if p.target == MONO {
            ("if (a != 0) { ok(); }", "~/yami $ git log --stat")
        } else {
            (crate::i18n::tr("Съешь ещё этих мягких булок"), "AaBbCc 0123456789 @#%&?!")
        };
        let mut line = |ui: &mut Ui, s: &str, base: i32, from: u16, c: crate::gfx::C| {
            let big = fit(ui, d.as_deref_mut(), s, room, from, 14);
            let ty = base - ui.f.ascent(crate::font::px(big));
            ui.cv.push_clip(R::new(r.x + 2, r.y + 2, room + 16, r.h - 4).inter(&ui.cv.clip_rect()));
            ui.num(d.as_deref_mut(), big, (r.x + 18, ty), s, c);
            ui.cv.pop_clip();
        };
        line(ui, a, r.y + 48, 32, t.text_hi);
        line(ui, c, r.y + 82, 22, t.text_dim);
    } else {
        let tm = yami_px::time::local_now();
        let now = format!("{:02}:{:02}", tm.hour, tm.min);
        let big = fit(ui, d.as_deref_mut(), &now, room, 96, 32);
        // цифры высотой CAP кегля — по середине рамки
        let base = r.cy() + big as i32 * 5 / 16;
        let ty = base - ui.f.ascent(crate::font::px(big));
        ui.num(d.as_deref_mut(), big, (r.x + 18, ty), &now, t.text_hi);
    }
    drop(d);
    let mine = p.list.iter().flatten().find(|f| f.name == family);
    let name = ui.f.elide(PX, &label(p.target, family, st.set.preset == "plain"), iw);
    ui.text_in(PX, R::new(x, r.y + 8, iw, 20), &name, t.text);
    let (note, c) = if broken {
        (if words(p.target) { "не открылся" } else { "не открылся: часы рисует шрифт шелла" }, t.warn)
    } else if mine.is_some_and(|f| !f.letters) {
        ("букв твоего языка в нём нет: их возьмут из другого шрифта", t.warn)
    } else if pixel && inside(p.target) && !matches!(cur, "" | "Tiny5") {
        ("пиксельный: yami подгонит его под свою сетку", t.text_faint)
    } else if matches!(p.target, UI | MONO) {
        // рисует его не yami: сгладит или нет, решает сама программа
        ("", t.text_faint)
    } else if pixel {
        ("пиксельный: рисуется целыми клетками", t.text_faint)
    } else {
        ("сглаженный", t.text_faint)
    };
    ui.wrap(PX, R::new(x, r.y + 28, iw, 36), note, c, 2);
    let mut sy = r.bottom() - 34;
    if let Some(sz) = crate::fonttab::size_key(p.target) {
        num_text(ui, R::new(x, sy, iw, 26), "размер", &crate::fonttab::size_text(&st.set, p.target), Act::SNum(sz, -1), Act::SNum(sz, 1));
        sy -= 30;
    }
    if let Some(f) = mine.filter(|f| f.styles.len() > 1) {
        let style = split(cur).1;
        let now = if style.is_empty() { &f.styles[0].name } else { style };
        let now = ui.f.elide(PX, now, 110);
        // с размером строк на одну больше: пояснение уступает место начертанию
        if sy < r.y + 62 {
            ui.cv.fill(R::new(x, r.y + 28, iw, 36), t.code_bg);
        }
        num_text(ui, R::new(x, sy, iw, 26), "начертание", &now, Act::FStyle(-1), Act::FStyle(1));
    }
    y = r.bottom() + 14;
    let Some(all) = &p.list else {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "собираю список…", t.text_faint);
        return;
    };
    let shown_f = found(p);
    y = title(ui, b.x, y, b.w, &crate::tf!("шрифты: {}", "fonts: {}", "fontes: {}", if shown_f.len() == all.len() { all.len().to_string() } else { format!("{} / {}", shown_f.len(), all.len()) }));
    let q = p.q.text.trim().to_lowercase();
    // Monocraft предлагается там, где он к месту, пока его нет
    let offer = !inside(p.target) && !all.iter().any(|f| f.name == "Monocraft") && (q.is_empty() || "monocraft minecraft".contains(&q));
    if shown_f.is_empty() && !offer {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "ничего не нашлось", t.text_faint);
        return;
    }
    let cols = 3;
    let (cw, ch, gap) = ((b.w - 2 * 10) / cols, 66, 10);
    let first: &[&str] = if q.is_empty() { presets(p.target, st.set.preset == "plain") } else { &[] };
    let clip = ui.cv.clip_rect();
    let mut seen: Vec<String> = vec![];
    let start = Instant::now();
    let mut samples = p.samples.borrow_mut();
    let lead = first.len() + usize::from(offer);
    let n = shown_f.len() + lead;
    for i in 0..n {
        let c = R::new(b.x + (i as i32 % cols) * (cw + gap), y + (i as i32 / cols) * (ch + gap), cw, ch);
        if c.bottom() < clip.y || c.y > clip.bottom() {
            continue;
        }
        if offer && i == first.len() {
            get_card(ui, st, c);
            continue;
        }
        let f = i.checked_sub(lead).map(|i| shown_f[i]);
        let name = f.map_or_else(|| first[i], |f| f.name.as_str());
        if f.is_some_and(|f| f.own) && st.font_ask == name {
            ask_card(ui, c, name);
            continue;
        }
        let on = name == family;
        let hov = ui.hover(c);
        ui.cv.pxbox(c, &BoxStyle::new(if on { t.selection } else if hov { t.surface_hi } else { t.surface }, if on || hov { t.red } else { t.border }).bevel(true));
        // имена шрифтов бывают любой длины: длинное — с многоточием
        let text = if f.is_none() { label(p.target, name, st.set.preset == "plain") } else { name.to_string() };
        let text = ui.f.elide(PX, &text, c.w - 20);
        ui.text_in(PX, R::new(c.x + 10, c.bottom() - 23, c.w - 20, 18), &text, if on || hov { t.text_hi } else { t.text_dim });
        ui.zone(c, Act::FSet(name.to_string()), Cur::Pointer);
        let letters = f.is_none_or(|f| f.letters);
        let mut open = None;
        // пустое у часов — шрифт шелла, остальное рисуется своим
        let key = if f.is_some() { name.to_string() } else { real(st, p.target, name) };
        if !key.is_empty() {
            seen.push(key.clone());
            if !samples.contains_key(&key) {
                // не успели — образец появится в следующем кадре
                if start.elapsed() > BUDGET && !st.still {
                    ui.anim = true;
                    continue;
                }
                let d = match f {
                    Some(f) => f.styles.first().and_then(|s| Digits::open(&s.file, s.index)),
                    None => Digits::load(&key),
                };
                samples.insert(key.clone(), d);
            }
            open = samples.get_mut(&key).and_then(|d| d.as_mut());
            if open.is_none() {
                ui.text_in(PX, R::new(c.x + 10, c.y + 12, c.w - 20, 20), "—", t.text_faint);
            }
        }
        if key.is_empty() || open.is_some() {
            let s = sample(p.target, letters);
            let own = f.is_some_and(|f| f.own);
            let big = fit(ui, open.as_deref_mut(), s, c.w - 20 - if own { 18 } else { 0 }, if words(p.target) { 28 } else { 40 }, 14);
            let ty = c.y + 35 - ui.f.ascent(crate::font::px(big));
            ui.cv.push_clip(R::new(c.x + 2, c.y + 2, c.w - 4, c.h - 26).inter(&clip));
            ui.num(open, big, (c.x + 10, ty), s, if on { t.text_hi } else { t.text });
            ui.cv.pop_clip();
        }
        if f.is_some_and(|f| f.own) {
            ui.ghost(R::new(c.right() - 23, c.y + 3, 20, 20), "close", Act::FAsk(name.to_string()));
        }
    }
    if samples.len() > KEEP {
        samples.retain(|k, _| seen.contains(k));
    }
    // длина списка — и по карточкам, которые не рисовались
    ui.cv.reach = ui.cv.reach.max(y + (n as i32 + cols - 1) / cols * (ch + gap));
}

/// «скачать Monocraft»: морда крипера из клеток, щелчок — загрузка
fn get_card(ui: &mut Ui, st: &State, c: R) {
    let t = ui.t;
    let hov = ui.hover(c) && !st.font_busy;
    ui.cv.pxbox(c, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if hov { t.red } else { t.border }).bevel(true));
    const FACE: [&str; 8] = ["........", "........", ".##..##.", ".##..##.", "...##...", "..####..", "..####..", "..#..#.."];
    let k = 4;
    let (x, y) = (c.x + 10, c.y + 8);
    ui.cv.fill(R::new(x, y, 8 * k, 8 * k), t.ok);
    for (j, l) in FACE.iter().enumerate() {
        for (i, ch) in l.bytes().enumerate() {
            let q = R::new(x + i as i32 * k, y + j as i32 * k, k, k);
            if ch == b'#' {
                ui.cv.fill(q, t.bg);
            } else if (i * 5 + j * 3) % 7 < 2 {
                ui.cv.fill(q, t.ok.lerp(t.bg, 0.25));
            }
        }
    }
    let tx = x + 8 * k + 10;
    let w = c.right() - tx - 8;
    ui.text_in(PX, R::new(tx, c.y + 6, w, 18), "Monocraft", if hov { t.text_hi } else { t.text });
    let size = crate::tf!("скачать, {} МБ", "download, {} MB", "baixar, {} MB", crate::fontfiles::MONOCRAFT_MB);
    ui.text_in(PX, R::new(tx, c.y + 24, w, 18), if st.font_busy { "скачиваю…" } else { &size }, if st.font_busy { t.warn } else { t.text_dim });
    ui.text_in(PX, R::new(c.x + 10, c.bottom() - 23, c.w - 20, 18), "шрифт из Minecraft", t.text_faint);
    if !st.font_busy {
        ui.zone(c, Act::FGet, Cur::Pointer);
    }
}

/// «убрать?» на месте самой карточки: видно, о каком шрифте речь
fn ask_card(ui: &mut Ui, c: R, name: &str) {
    let t = ui.t;
    ui.cv.pxbox(c, &BoxStyle::new(t.surface, t.warn));
    ui.cv.icon("trash", c.x + 9, c.y + 7, 2, t.warn);
    let ask = crate::tf!("убрать {}?", "remove {}?", "remover {}?", name);
    let ask = ui.f.elide(PX, &ask, c.w - 36);
    ui.cv.text_in(ui.f, PX, R::new(c.x + 30, c.y + 3, c.w - 36, 22), &ask, t.text);
    let bw = (c.w - 22) / 2;
    ui.button(R::new(c.x + 8, c.y + 32, bw, 24), "в корзину", "", Tone::Danger, false, true, Act::FDel(name.to_string()));
    ui.button(R::new(c.x + 14 + bw, c.y + 32, bw, 24), "оставить", "", Tone::Plain, false, true, Act::FAsk(String::new()));
}

impl App {
    /// открыть список для этого места (или собрать его заново)
    pub fn dial_pick(&mut self, target: u32) {
        self.st.dial_pick = Some(Pick { target, q: Default::default(), list: None, samples: Default::default() });
        self.st.field_focus = None;
        self.st.font_ask.clear();
        self.st.font_note.clear();
        self.st.sscroll = (0, self.st.stab);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Dials(target, scan(target)));
        });
    }

    pub fn dial_list(&mut self, target: u32, list: Vec<Family>) {
        if let Some(p) = self.st.dial_pick.as_mut().filter(|p| p.target == target) {
            p.list = Some(list);
            self.dirty(&SKind::Modal);
        }
    }

    pub fn dial_close(&mut self) {
        if self.st.dial_pick.take().is_none() {
            return;
        }
        self.st.font_ask.clear();
        self.st.font_note.clear();
        self.st.sscroll = (0, self.st.stab);
        if self.st.field_focus == Some("dial") {
            self.st.field_focus = None;
        }
        // образцы закрыты: их память — обратно системе
        self.dials_prune();
        yami_px::trim_heap();
    }

    /// Enter в поиске: первый найденный
    pub fn dial_first(&mut self) {
        let name = self.st.dial_pick.as_ref().and_then(|p| found(p).first().map(|f| f.name.clone()));
        if let Some(n) = name {
            self.dial_set(n);
        }
    }

    pub fn dial_set(&mut self, name: String) {
        let Some(target) = self.st.dial_pick.as_ref().map(|p| p.target) else { return };
        let Some(f) = slot(&mut self.st.set, target) else { return self.dial_close() };
        *f = name;
        self.settings_changed();
        if matches!(target, UI | MONO) {
            self.fonts_soon();
        }
    }

    /// соседнее начертание того же семейства
    pub fn dial_style(&mut self, d: i32) {
        let next = self.st.dial_pick.as_ref().and_then(|p| {
            let (family, style) = split(current(&self.st, p.target));
            let f = p.list.iter().flatten().find(|f| f.name == family)?;
            let i = f.styles.iter().position(|s| s.name == style).unwrap_or(0) as i32;
            Some(full(f, &f.styles[(i + d).rem_euclid(f.styles.len() as i32) as usize]))
        });
        if let Some(n) = next {
            self.dial_set(n);
        }
    }

    /// забыть шрифты, которыми больше никто не рисует
    pub fn dials_prune(&mut self) {
        let shown = self.st.dial_pick.as_ref().map(|p| real(&self.st, p.target, current(&self.st, p.target)));
        let s = &self.st.set;
        self.st.dials.borrow_mut().retain(|k, _| *k == s.font_lock || Some(k) == shown.as_ref() || s.widgets.iter().any(|w| w.clock_font == *k));
    }
}

/// образец для `shot settings:clock-font`: настоящий список этой машины
pub fn mock(st: &mut State, target: u32) {
    st.dial_pick = Some(Pick { target, q: Default::default(), list: Some(scan(target)), samples: Default::default() });
    st.still = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "Inter\x1fBold\x1f/a.ttf\x1f0\x1fFalse\x1fFalse\x1f\nInter\x1fRegular\x1f/b.ttf\x1f0\x1fFalse\x1fFalse\x1f\nInter\x1fRegular\x1f/c.ttf\x1f0\x1fFalse\x1fFalse\x1f\nEmo\x1fRegular\x1f/e.ttf\x1f0\x1fTrue\x1fFalse\x1f\nVar\x1f\x1f/v.ttf\x1f0\x1fFalse\x1fTrue\x1f\nBad'Name\x1fRegular\x1f/q.ttf\x1f0\x1fFalse\x1fFalse\x1f\nTiny5\x1fRegular\x1f/t.ttf\x1f0\x1fFalse\x1fFalse\x1f\nHack\x1fRegular\x1f/h.ttf\x1f0\x1fFalse\x1fFalse\x1f100\nNoto Sans Mono\x1fRegular\x1f/n.ttf\x1f0\x1fFalse\x1fFalse\x1f\nZed\x1fRegular\x1f/own/z.ttf\x1f0\x1fFalse\x1fFalse\x1f\n";

    fn names(l: &[Family]) -> Vec<&str> {
        l.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn the_list_keeps_usable_fonts_and_puts_regular_first() {
        let l = order(parse(LIST, "/own"), LOCK);
        // свой — первым, часам дальше пиксельные
        assert_eq!(names(&l), ["Zed", "Tiny5", "Hack", "Inter", "Noto Sans Mono"]);
        assert!(l[0].own && !l[1].own);
        let inter = &l[3];
        assert_eq!(inter.styles.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Regular", "Bold"]);
        assert_eq!((full(inter, &inter.styles[0]), full(inter, &inter.styles[1])), ("Inter".into(), "Inter:style=Bold".into()));
    }

    #[test]
    fn every_place_gets_the_fonts_it_can_use() {
        assert_eq!(names(&order(parse(LIST, "/own"), MONO)), ["Hack", "Noto Sans Mono"]);
        assert_eq!(names(&order(parse(LIST, "/own"), SHELL)), ["Zed", "Inter", "Hack", "Noto Sans Mono"]);
        assert_eq!(names(&order(parse(LIST, "/own"), FILES)), ["Zed", "Inter", "Hack", "Noto Sans Mono", "Tiny5"]);
    }

    #[test]
    fn a_removed_font_leaves_every_setting() {
        let mut s = crate::config::Settings { font_shell: "Zed:style=Bold".into(), font_mono: "Hack".into(), font_lock: "Zed".into(), ..Default::default() };
        s.widgets = vec![crate::config::Widget { clock_font: "Zed".into(), ..crate::config::Widget::new(1, "clock") }];
        assert!(leave(&mut s, "Zed"));
        assert_eq!((s.font_shell.as_str(), s.font_mono.as_str(), s.font_lock.as_str(), s.widgets[0].clock_font.as_str()), ("", "Hack", "", ""));
        assert!(!leave(&mut s, "Zed"));
    }

    #[test]
    fn names_from_the_settings() {
        assert_eq!(shown("Inter:style=Bold"), "Inter Bold");
        assert_eq!(split("Press Start 2P"), ("Press Start 2P", ""));
    }
}
