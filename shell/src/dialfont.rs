// Шрифт циферблата: любой установленный — виджету часов (свой у каждого) и экрану блокировки.
// Список собирает нить одним fc-list: только шрифты, где есть все цифры, без цветных эмодзи. Образцы
// «12:34» рисуются самим шрифтом (yami_px::digits) и открываются по мере прокрутки: за кадр — сколько
// успеется, а уехавшие далеко закрываются. Закрыли список — в памяти остаётся один выбранный шрифт.

use crate::app::{App, Msg, SKind, State};
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::{opt_btn, title};
use crate::ui::{Act, Cur, Tone, Ui};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use yami_px::digits::Digits;

/// цель выбора: экран блокировки (виджеты — своим номером, он всегда больше нуля)
pub const LOCK: u32 = 0;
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

fn scan() -> Vec<Family> {
    let out = std::process::Command::new("fc-list")
        .args(["-f", "%{family[0]}\x1f%{style[0]}\x1f%{file}\x1f%{index}\x1f%{color}\x1f%{variable}\n", ":charset=30 31 32 33 34 35 36 37 38 39"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    parse(&out)
}

fn parse(out: &str) -> Vec<Family> {
    let mut by: std::collections::BTreeMap<String, Family> = Default::default();
    for l in out.lines() {
        let c: Vec<&str> = l.split('\x1f').collect();
        // переменный шрифт целиком — без начертания; его именованные варианты идут своими строками
        if c.len() < 6 || c[4] == "True" || c[5] == "True" {
            continue;
        }
        let (family, style) = (c[0].trim(), c[1].trim());
        // то, что настройки не сохранят (кавычки, запятые), в список не попадает
        if family.is_empty() || family.starts_with('.') || family.chars().count() > 40 || family.contains(['"', '\'', '\\', '`', '$', ';', ',', '{', '}', '<', '>', '|', '&', '#', '=', ':']) {
            continue;
        }
        let f = by.entry(family.to_lowercase()).or_insert_with(|| Family { name: family.into(), styles: vec![] });
        if !f.styles.iter().any(|s| s.name.eq_ignore_ascii_case(style)) {
            f.styles.push(Style { name: style.into(), file: c[2].into(), index: c[3].trim().parse().unwrap_or(0) });
        }
    }
    let mut v: Vec<Family> = by.into_values().collect();
    for f in &mut v {
        f.styles.sort_by_key(|s| (weight(&s.name), s.name.clone()));
    }
    // пиксельные — первыми: к шеллу они подходят сами; дальше по алфавиту
    v.sort_by_key(|f| (!yami_px::font::is_pixel_family(&f.name) || f.name.contains("Zen Hei"), f.name.to_lowercase()));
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
    p.list.iter().flatten().filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q)).collect()
}

/// имя для настроек: у обычного начертания хвоста нет
fn full(f: &Family, s: &Style) -> String {
    if f.styles.first() == Some(s) { f.name.clone() } else { format!("{}:style={}", f.name, s.name) }
}

/// что сейчас стоит у цели
fn current(st: &State, target: u32) -> &str {
    match target {
        LOCK => &st.set.font_lock,
        id => st.set.widgets.iter().find(|w| w.id == id).map(|w| w.clock_font.as_str()).unwrap_or(""),
    }
}

/// список вместо вкладки: сверху крупный образец и начертание, ниже — карточки шрифтов
pub fn draw(ui: &mut Ui, st: &State, p: &Pick, b: R) {
    let t = ui.t;
    let cur = current(st, p.target);
    let (family, style) = split(cur);
    let what = if p.target == LOCK { "шрифт часов на блокировке" } else { "шрифт циферблата" };
    let mut y = title(ui, b.x, b.y, b.w, what);
    ui.button(R::new(b.x, y, 110, 26), "назад", "left", Tone::Plain, false, true, Act::FClose);
    ui.field(R::new(b.x + 120, y, b.w - 120, 26), &p.q, "название шрифта", st.field_focus == Some("dial"), false, Act::SField("dial"));
    y += 36;
    // образец: нынешние часы тем шрифтом, что стоит
    let r = R::new(b.x, y, b.w, 104);
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, t.border));
    let tm = yami_px::time::local_now();
    let now = format!("{:02}:{:02}", tm.hour, tm.min);
    let d = dial(st, cur);
    let broken = !cur.is_empty() && d.is_none();
    let mut d = d.as_ref().map(|d| d.borrow_mut());
    let mut big = 96u16;
    while big > 32 && ui.num_w(d.as_deref_mut(), big, &now) > r.w - 260 {
        big -= 8;
    }
    // цифры высотой CAP кегля — по середине рамки
    let base = r.cy() + big as i32 * 5 / 16;
    let ty = base - ui.f.ascent(crate::font::px(big));
    let w = ui.num(d.as_deref_mut(), big, (r.x + 18, ty), &now, t.text_hi);
    let pixel = d.as_ref().is_some_and(|d| d.is_pixel()) || {
        // свой у шелла — Tiny5, пока не выбран обычный
        let own = st.set.font_family();
        cur.is_empty() && (own.is_empty() || yami_px::font::is_pixel_family(&own))
    };
    drop(d);
    let x = r.x + 18 + w + 26;
    let iw = r.right() - x - 12;
    ui.text_in(PX, R::new(x, r.y + 10, iw, 20), &shown(family), t.text);
    let note = if broken { "не открылся: часы рисует шрифт шелла" } else if pixel { "пиксельный: рисуется целыми клетками" } else { "сглаженный" };
    ui.wrap(PX, R::new(x, r.y + 30, iw, 32), note, if broken { t.warn } else { t.text_faint }, 2);
    let mine = p.list.iter().flatten().find(|f| f.name == family);
    if let Some(f) = mine.filter(|f| f.styles.len() > 1) {
        let now = if style.is_empty() { &f.styles[0].name } else { style };
        opt_btn(ui, R::new(x, r.bottom() - 36, iw, 26), "начертание", now, Act::FStyle);
    }
    y = r.bottom() + 14;
    let Some(all) = &p.list else {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "собираю список…", t.text_faint);
        return;
    };
    let shown_f = found(p);
    y = title(ui, b.x, y, b.w, &crate::tf!("шрифты: {}", "fonts: {}", "fontes: {}", if shown_f.len() == all.len() { all.len().to_string() } else { format!("{} / {}", shown_f.len(), all.len()) }));
    if shown_f.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "ничего не нашлось", t.text_faint);
        return;
    }
    let cols = 3;
    let (cw, ch, gap) = ((b.w - 2 * 10) / cols, 66, 10);
    let shell = p.q.text.trim().is_empty();
    let clip = ui.cv.clip_rect();
    let mut seen: Vec<String> = vec![];
    let start = Instant::now();
    let mut samples = p.samples.borrow_mut();
    let n = shown_f.len() + usize::from(shell);
    for i in 0..n {
        let c = R::new(b.x + (i as i32 % cols) * (cw + gap), y + (i as i32 / cols) * (ch + gap), cw, ch);
        if c.bottom() < clip.y || c.y > clip.bottom() {
            continue;
        }
        let f = if shell { i.checked_sub(1).map(|i| shown_f[i]) } else { Some(shown_f[i]) };
        let name = f.map_or("", |f| f.name.as_str());
        let on = name == family;
        let hov = ui.hover(c);
        ui.cv.pxbox(c, &BoxStyle::new(if on { t.selection } else if hov { t.surface_hi } else { t.surface }, if on || hov { t.red } else { t.border }).bevel(true));
        // имена шрифтов бывают любой длины: длинное — с многоточием
        let label = if name.is_empty() { crate::i18n::tr("как у шелла").to_string() } else { ui.f.elide(PX, name, c.w - 20) };
        ui.text_in(PX, R::new(c.x + 10, c.bottom() - 23, c.w - 20, 18), &label, if on || hov { t.text_hi } else { t.text_dim });
        ui.zone(c, Act::FSet(name.to_string()), Cur::Pointer);
        let mut open = None;
        if let Some(f) = f {
            seen.push(f.name.clone());
            if !samples.contains_key(&f.name) {
                // не успели — образец появится в следующем кадре
                if start.elapsed() > BUDGET && !st.still {
                    ui.anim = true;
                    continue;
                }
                samples.insert(f.name.clone(), f.styles.first().and_then(|s| Digits::open(&s.file, s.index)));
            }
            open = samples.get_mut(&f.name).and_then(|d| d.as_mut());
            if open.is_none() {
                ui.text_in(PX, R::new(c.x + 10, c.y + 12, c.w - 20, 20), "—", t.text_faint);
                continue;
            }
        }
        let mut big = 40u16;
        while big > 16 && ui.num_w(open.as_deref_mut(), big, "12:34") > c.w - 20 {
            big -= 4;
        }
        let ty = c.y + 36 - ui.f.ascent(crate::font::px(big));
        ui.cv.push_clip(R::new(c.x + 2, c.y + 2, c.w - 4, c.h - 26).inter(&clip));
        ui.num(open, big, (c.x + 10, ty), "12:34", if on { t.text_hi } else { t.text });
        ui.cv.pop_clip();
    }
    if samples.len() > KEEP {
        samples.retain(|k, _| seen.contains(k));
    }
    // длина списка — и по карточкам, которые не рисовались
    ui.cv.reach = ui.cv.reach.max(y + (n as i32 + cols - 1) / cols * (ch + gap));
}

impl App {
    /// открыть список для виджета часов или блокировки
    pub fn dial_pick(&mut self, target: u32) {
        self.st.dial_pick = Some(Pick { target, q: Default::default(), list: None, samples: Default::default() });
        self.st.field_focus = None;
        self.st.sscroll = (0, self.st.stab);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Dials(scan()));
        });
    }

    pub fn dial_list(&mut self, list: Vec<Family>) {
        if let Some(p) = &mut self.st.dial_pick {
            p.list = Some(list);
            self.dirty(&SKind::Modal);
        }
    }

    pub fn dial_close(&mut self) {
        self.st.dial_pick = None;
        self.st.sscroll = (0, self.st.stab);
        if self.st.field_focus == Some("dial") {
            self.st.field_focus = None;
        }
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
        match target {
            LOCK => self.st.set.font_lock = name,
            id => match self.st.set.widget_mut(id) {
                Some(w) => w.clock_font = name,
                None => return self.dial_close(),
            },
        }
        self.settings_changed();
    }

    /// следующее начертание того же семейства
    pub fn dial_style(&mut self) {
        let next = self.st.dial_pick.as_ref().and_then(|p| {
            let (family, style) = split(current(&self.st, p.target));
            let f = p.list.iter().flatten().find(|f| f.name == family)?;
            let i = f.styles.iter().position(|s| s.name == style).unwrap_or(0);
            Some(full(f, &f.styles[(i + 1) % f.styles.len()]))
        });
        if let Some(n) = next {
            self.dial_set(n);
        }
    }

    /// забыть шрифты, которыми больше никто не рисует
    pub fn dials_prune(&mut self) {
        let s = &self.st.set;
        self.st.dials.borrow_mut().retain(|k, _| *k == s.font_lock || s.widgets.iter().any(|w| w.clock_font == *k));
    }
}

/// образец для `shot settings:clock-font`: настоящий список этой машины
pub fn mock(st: &mut State, target: u32) {
    st.dial_pick = Some(Pick { target, q: Default::default(), list: Some(scan()), samples: Default::default() });
    st.still = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_keeps_usable_fonts_and_puts_regular_first() {
        let l = parse("Inter\x1fBold\x1f/a.ttf\x1f0\x1fFalse\x1fFalse\nInter\x1fRegular\x1f/b.ttf\x1f0\x1fFalse\x1fFalse\nInter\x1fRegular\x1f/c.ttf\x1f0\x1fFalse\x1fFalse\nEmo\x1fRegular\x1f/e.ttf\x1f0\x1fTrue\x1fFalse\nVar\x1f\x1f/v.ttf\x1f0\x1fFalse\x1fTrue\nBad'Name\x1fRegular\x1f/q.ttf\x1f0\x1fFalse\x1fFalse\nTiny5\x1fRegular\x1f/t.ttf\x1f0\x1fFalse\x1fFalse\n");
        assert_eq!(l.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Tiny5", "Inter"]);
        assert_eq!(l[1].styles.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Regular", "Bold"]);
        assert_eq!((full(&l[1], &l[1].styles[0]), full(&l[1], &l[1].styles[1])), ("Inter".into(), "Inter:style=Bold".into()));
    }

    #[test]
    fn names_from_the_settings() {
        assert_eq!(shown("Inter:style=Bold"), "Inter Bold");
        assert_eq!(split("Press Start 2P"), ("Press Start 2P", ""));
    }
}
