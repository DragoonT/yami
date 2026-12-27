// Автоматизация (настройки → автоматизация): правила «когда → что». Пока условие верно, действие
// держится, потом всё возвращается, как было; запуск команды и уведомление — один раз на входе.
// Что сейчас держится, лежит в XDG_RUNTIME_DIR: перезапуск шелла не выполняет правила второй раз.

use crate::app::{App, SKind, State};
use crate::font::PX;
use crate::gfx::R;
use crate::settings::{opt_btn, title};
use crate::ui::{Act, Tone, Ui};
use serde::{Deserialize, Serialize};
use yami_px::time::Tm;

pub const MAX: usize = 24;
const ROW: i32 = 68;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flow {
    pub on: bool,
    /// all, work (пн–пт), weekend
    pub days: String,
    pub when: String,
    /// «22:00-07:00», app-id через запятую, процент батареи
    pub arg: String,
    #[serde(rename = "do")]
    pub act: String,
    pub val: String,
}

impl Default for Flow {
    fn default() -> Flow {
        Flow { on: true, days: "all".into(), when: "time".into(), arg: "22:00-07:00".into(), act: "dnd".into(), val: String::new() }
    }
}

/// (ключ, название, подсказка поля; пусто — поля нет)
pub const WHEN: &[(&str, &str, &str)] = &[
    ("time", "время", "22:00-07:00"),
    ("app", "открыта программа", "app-id через запятую, obs*"),
    ("game", "идёт игра", ""),
    ("cast", "экран показан другим", ""),
    ("battery", "батарея ниже, %", "30"),
    ("unplugged", "работа от батареи", ""),
    ("power", "работа от сети", ""),
    ("login", "вход в сеанс", ""),
];
pub const DO: &[(&str, &str, &str)] = &[
    ("dnd", "не беспокоить", ""),
    ("night", "ночной свет", ""),
    ("caffeine", "не засыпать", ""),
    ("light", "светлая тема", ""),
    ("dark", "тёмная тема", ""),
    ("saver", "профиль «экономия»", ""),
    ("performance", "профиль «производительность»", ""),
    ("wallpaper", "обои", "~/Pictures/night.png"),
    ("notify", "уведомление", "пора спать"),
    ("run", "команда", "например: easyeffects --gapplication-service"),
];
const DAYS: &[(&str, &str)] = &[("all", "каждый день"), ("work", "будни"), ("weekend", "выходные")];

fn row(l: &'static [(&'static str, &'static str, &'static str)], id: &str) -> &'static (&'static str, &'static str, &'static str) {
    l.iter().find(|x| x.0 == id).unwrap_or(&l[0])
}

/// границы промежутка «ЧЧ:ММ-ЧЧ:ММ» в минутах
fn span(s: &str) -> Option<(u32, u32)> {
    let one = |s: &str| {
        let (h, m) = s.trim().split_once(':')?;
        let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    let (a, b) = s.split_once('-')?;
    Some((one(a)?, one(b)?))
}

fn pct(s: &str) -> Option<u8> {
    s.trim().trim_end_matches('%').trim().parse().ok().filter(|p| (1..=100).contains(p))
}

/// понятно ли написанное в поле условия
fn arg_ok(f: &Flow) -> bool {
    match f.when.as_str() {
        "time" => span(&f.arg).is_some_and(|(a, b)| a != b),
        "battery" => pct(&f.arg).is_some(),
        "app" => f.arg.split(',').any(|a| !a.trim().is_empty()),
        _ => true,
    }
}

fn day_ok(days: &str, wday: u32) -> bool {
    match days {
        "work" => (1..=5).contains(&wday),
        "weekend" => matches!(wday, 0 | 6),
        _ => true,
    }
}

/// время: ночной промежуток после полуночи относится к дню, когда начался
fn time_ok(f: &Flow, d: &Tm) -> bool {
    let Some((a, b)) = span(&f.arg) else { return false };
    let m = d.hour * 60 + d.min;
    if a < b {
        return (a..b).contains(&m) && day_ok(&f.days, d.wday);
    }
    (m >= a && day_ok(&f.days, d.wday)) || (m < b && day_ok(&f.days, (d.wday + 6) % 7))
}

fn app_ok(list: &str, id: &str) -> bool {
    let id = id.to_lowercase();
    list.split(',').map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()).any(|a| match a.strip_suffix('*') {
        Some(p) => id.starts_with(p),
        None => id == a,
    })
}

fn holds(st: &State, f: &Flow, d: &Tm) -> bool {
    if !f.on || !arg_ok(f) {
        return false;
    }
    if f.when == "time" {
        return time_ok(f, d);
    }
    let bat = st.sys.bat.map(|b| (b.pct, b.charging || b.plugged));
    day_ok(&f.days, d.wday)
        && match f.when.as_str() {
            "app" => st.niri.wins.iter().any(|w| app_ok(&f.arg, &w.app_id)),
            "game" => st.game.game,
            "cast" => !st.niri.casts.is_empty(),
            "battery" => bat.is_some_and(|(p, ac)| !ac && pct(&f.arg).is_some_and(|m| p < m)),
            "unplugged" => bat.is_some_and(|b| !b.1),
            "power" => bat.is_some_and(|b| b.1),
            "login" => true,
            _ => false,
        }
}

pub fn sanitize(l: &mut Vec<Flow>) {
    l.truncate(MAX);
    for f in l {
        for (s, n) in [(&mut f.arg, 256), (&mut f.val, 512)] {
            if s.chars().any(char::is_control) || s.chars().count() > n {
                *s = s.chars().filter(|c| !c.is_control()).take(n).collect();
            }
        }
        if !WHEN.iter().any(|x| x.0 == f.when) {
            (f.when, f.on) = ("time".into(), false);
        }
        if !DO.iter().any(|x| x.0 == f.act) {
            (f.act, f.on) = ("dnd".into(), false);
        }
        if !DAYS.iter().any(|x| x.0 == f.days) {
            f.days = "all".into();
        }
    }
}

/// правило, которое сейчас держится, и что было до него (None — возвращать нечего)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    flow: Flow,
    prev: Option<String>,
}

fn state_file() -> Option<std::path::PathBuf> {
    yami_px::paths::runtime_dir().map(|d| d.join("yami-flow.json"))
}

impl App {
    /// раз в секунду: какие условия начались и какие кончились
    pub fn flow_tick(&mut self) {
        // первые секунды окна, батарея и трансляции ещё не известны
        if self.st.started.elapsed().as_secs() < 4 {
            return;
        }
        if !self.flow_loaded {
            self.flow_loaded = true;
            if let Some(v) = state_file().and_then(|p| yami_px::paths::read_capped_nofollow(&p, 1 << 16)).and_then(|b| serde_json::from_slice::<Vec<Held>>(&b).ok()) {
                self.flow_held = v;
            }
        }
        if self.st.set.flows.is_empty() && self.flow_held.is_empty() {
            return;
        }
        let d = yami_px::time::local_now();
        let now: Vec<Flow> = self.st.set.flows.iter().filter(|f| holds(&self.st, f, &d)).cloned().collect();
        let (keep, gone): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.flow_held).into_iter().partition(|h| now.contains(&h.flow));
        let fresh: Vec<Flow> = now.into_iter().filter(|f| !keep.iter().any(|h| h.flow == *f)).collect();
        self.flow_held = keep;
        if gone.is_empty() && fresh.is_empty() {
            return;
        }
        // сначала вернуть прежнее, потом начать новое: «ночь» сменяет «вечер» без потерь
        for h in gone.into_iter().rev() {
            // то же самое ещё держит другое правило: вернуть прежнее — теперь его дело
            match self.flow_held.iter_mut().find(|x| x.flow.act == h.flow.act && x.flow.val == h.flow.val) {
                Some(x) => x.prev = x.prev.take().or(h.prev),
                None => self.flow_undo(h),
            }
        }
        for f in fresh {
            let prev = self.flow_do(&f);
            self.flow_held.push(Held { flow: f, prev });
        }
        if let (Some(p), Ok(t)) = (state_file(), serde_json::to_string(&self.flow_held)) {
            let _ = yami_px::paths::write_atomic(&p, &t);
        }
        self.dirty(&SKind::Modal);
        self.dirty(&SKind::Bar);
    }

    /// начать; возвращает прежнее состояние, если действие его сменило
    fn flow_do(&mut self, f: &Flow) -> Option<String> {
        let flag = |b: bool| Some(b.to_string());
        match f.act.as_str() {
            "dnd" if !self.st.set.dnd => {
                self.st.set.dnd = true;
                self.settings_changed();
                flag(false)
            }
            "night" if !self.st.set.night && crate::doctor::which("wlsunset") => {
                self.st.set.night = true;
                self.settings_changed();
                flag(false)
            }
            "caffeine" if !self.st.caffeine => {
                self.caffeine_set(true, None);
                flag(false)
            }
            "light" | "dark" if self.st.set.light != (f.act == "light") => {
                let was = self.st.set.light;
                self.st.set.light = !was;
                self.settings_changed();
                flag(was)
            }
            "saver" | "performance" => {
                let want = if f.act == "saver" { "power-saver" } else { "performance" };
                let was = self.st.prof.active.clone();
                if was == want || !self.st.prof.list.iter().any(|p| p == want) {
                    return None;
                }
                self.prof_set(want.into());
                Some(was)
            }
            "wallpaper" if !f.val.trim().is_empty() => {
                let was = self.st.set.wallpaper.clone();
                self.set_wall(&f.val);
                (self.st.set.wallpaper != was).then_some(was)
            }
            "notify" if !f.val.trim().is_empty() => {
                self.toast_note("автоматизация", &f.val);
                None
            }
            "run" if !f.val.trim().is_empty() => {
                let cmd = f.val.clone();
                std::thread::spawn(move || crate::comp::spawn_sh(&cmd));
                None
            }
            _ => None,
        }
    }

    /// вернуть, как было; сменённое за это время руками не трогается
    fn flow_undo(&mut self, h: Held) {
        let Some(prev) = h.prev else { return };
        match h.flow.act.as_str() {
            "dnd" if self.st.set.dnd => {
                self.st.set.dnd = false;
                self.settings_changed();
            }
            "night" if self.st.set.night => {
                self.st.set.night = false;
                self.settings_changed();
            }
            "caffeine" if self.st.caffeine => self.caffeine_set(false, None),
            "light" | "dark" if self.st.set.light == (h.flow.act == "light") => {
                self.st.set.light = prev == "true";
                self.settings_changed();
            }
            "saver" if self.st.prof.active == "power-saver" => self.prof_set(prev),
            "performance" if self.st.prof.active == "performance" => self.prof_set(prev),
            "wallpaper" if yami_px::paths::expand(&self.st.set.wallpaper) == yami_px::paths::expand(&h.flow.val) => self.set_wall(&prev),
            _ => {}
        }
    }

    pub fn flow_click(&mut self, op: &str, i: usize) {
        self.flow_commit();
        let next = |l: &[&'static str], cur: &str| l[(l.iter().position(|x| *x == cur).unwrap_or(0) + 1) % l.len()].to_string();
        let l = &mut self.st.set.flows;
        if op == "add" && l.len() < MAX {
            l.push(Flow::default());
        } else if op == "del" && i < l.len() {
            l.remove(i);
        }
        match (op, l.get_mut(i)) {
            ("add" | "del", _) => {}
            ("on", Some(f)) => f.on = !f.on,
            ("days", Some(f)) => f.days = next(&DAYS.iter().map(|x| x.0).collect::<Vec<_>>(), &f.days),
            ("when", Some(f)) => {
                f.when = next(&WHEN.iter().map(|x| x.0).collect::<Vec<_>>(), &f.when);
                // у времени и батареи есть разумное начало, список программ пишут сами
                f.arg = if matches!(f.when.as_str(), "time" | "battery") { row(WHEN, &f.when).2.into() } else { String::new() };
            }
            ("do", Some(f)) => {
                f.act = next(&DO.iter().map(|x| x.0).collect::<Vec<_>>(), &f.act);
                f.val.clear();
            }
            ("arg" | "val", Some(f)) => {
                let side = op == "val";
                let cur = if side { f.val.clone() } else { f.arg.clone() };
                self.st.flow_field.set(&cur);
                self.st.flow_at = Some((i, side));
                self.st.field_focus = Some("flow");
                self.dirty(&SKind::Modal);
                return;
            }
            _ => return,
        }
        self.settings_changed();
    }

    /// набранное в поле — в правило (Enter, щелчок по другому полю или кнопке)
    pub fn flow_commit(&mut self) {
        let Some((i, side)) = self.st.flow_at.take() else { return };
        let text = std::mem::take(&mut self.st.flow_field.text).trim().to_string();
        self.st.flow_field.clear();
        if self.st.field_focus == Some("flow") {
            self.st.field_focus = None;
        }
        let Some(f) = self.st.set.flows.get_mut(i) else { return };
        let to = if side { &mut f.val } else { &mut f.arg };
        if *to != text {
            *to = text;
            self.settings_changed();
        }
        self.dirty(&SKind::Modal);
    }
}

/// поле правила: набирается — настоящее поле ввода, иначе — текст, щелчок начинает правку
fn cell(ui: &mut Ui, st: &State, r: R, (i, side): (usize, bool), (val, hint): (&str, &str), ok: bool) {
    let t = ui.t;
    let act = Act::Flow(if side { "val" } else { "arg" }, i);
    if st.flow_at == Some((i, side)) && st.field_focus == Some("flow") {
        ui.field(r, &st.flow_field, hint, true, false, Act::SField("flow"));
        return;
    }
    let hov = ui.hover(r);
    ui.cv.pxbox(r, &crate::gfx::BoxStyle::new(t.code_bg, if !ok { t.warn } else if hov { t.red } else { t.border }));
    let q = R::new(r.x + 10, r.y, r.w - 20, r.h);
    if val.is_empty() {
        ui.text_in(PX, q, hint, t.text_faint);
    } else {
        // своё — как есть, без перевода
        let s = ui.f.elide(PX, val, q.w);
        ui.cv.text_in(ui.f, PX, q, &s, t.text);
    }
    ui.zone(r, act, crate::ui::Cur::Text);
}

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let l = &st.set.flows;
    let mut y = title(ui, b.x, b.y, b.w, "правила: когда → что");
    y += ui.wrap(PX, R::new(b.x, y, b.w, 40), "пока условие верно, действие держится, потом всё возвращается, как было", t.text_faint, 2) + 8;
    let (cw, dw) = (190, 156);
    for (i, f) in l.iter().enumerate() {
        let r = R::new(b.x, y, b.w, ROW - 6);
        let live = st.set.flows.get(i).is_some_and(|f| holds(st, f, &yami_px::time::local_now()));
        ui.cv.pxbox(r, &crate::gfx::BoxStyle::new(t.surface, if live { t.red } else { t.border }));
        ui.toggle(R::new(r.x + 8, r.y + 4, 24, 24), "", "", f.on, Act::Flow("on", i));
        let (w, d) = (row(WHEN, &f.when), row(DO, &f.act));
        // гладкий выключатель шире клетки: место под него
        let x = r.x + if ui.cv.style.smooth { 48 } else { 36 };
        opt_btn(ui, R::new(x, r.y + 4, cw, 25), "", w.1, Act::Flow("when", i));
        let right = r.right() - 32;
        let ax = x + cw + 6;
        opt_btn(ui, R::new(right - dw, r.y + 4, dw, 25), "", DAYS.iter().find(|x| x.0 == f.days).map_or("", |x| x.1), Act::Flow("days", i));
        if !w.2.is_empty() {
            cell(ui, st, R::new(ax, r.y + 4, right - dw - 6 - ax, 25), (i, false), (&f.arg, w.2), arg_ok(f));
        }
        ui.ghost(R::new(r.right() - 27, r.y + 5, 22, 22), "close", Act::Flow("del", i));
        ui.cv.icon("right", r.x + 11, r.y + 37, 2, if live { t.red } else { t.text_faint });
        opt_btn(ui, R::new(x, r.y + 33, cw + if d.2.is_empty() { 60 } else { 0 }, 25), "", d.1, Act::Flow("do", i));
        if !d.2.is_empty() {
            cell(ui, st, R::new(ax, r.y + 33, r.right() - 8 - ax, 25), (i, true), (&f.val, d.2), !f.val.trim().is_empty());
        }
        y += ROW;
    }
    if l.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 24), "правил пока нет: например, ночью — не беспокоить", t.text_faint);
        y += 30;
    }
    ui.button(R::new(b.x, y + 4, 200, 28), "новое правило", "plus", Tone::Plain, false, l.len() < MAX, Act::Flow("add", 0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(wday: u32, hour: u32, min: u32) -> Tm {
        Tm { year: 2026, mon: 12, day: 26, hour, min, sec: 0, wday }
    }

    #[test]
    fn night_belongs_to_the_day_it_began() {
        let f = Flow { days: "work".into(), ..Flow::default() };
        assert!(time_ok(&f, &at(5, 23, 0)) && time_ok(&f, &at(6, 6, 59)));
        assert!(!time_ok(&f, &at(6, 23, 0)) && !time_ok(&f, &at(1, 3, 0)) && !time_ok(&f, &at(2, 7, 0)));
        let f = Flow { arg: "9:00-18:00".into(), ..Flow::default() };
        assert!(time_ok(&f, &at(0, 9, 0)) && !time_ok(&f, &at(0, 18, 0)));
        assert!(["", "25:00-1:00", "9-18", "9:00", "a:b-c:d"].iter().all(|s| span(s).is_none()));
    }

    #[test]
    fn apps_and_percent() {
        assert!(app_ok("obs*, Steam", "com.obs") || app_ok("obs*, Steam", "obs-studio"));
        assert!(app_ok("obs*, Steam", "steam") && !app_ok(" , ", "steam"));
        assert_eq!((pct("30%"), pct("0"), pct("x")), (Some(30), None, None));
    }

    #[test]
    fn bad_rules_are_switched_off() {
        let mut l = vec![Flow { act: "format-disk".into(), val: "a\nb".into(), ..Flow::default() }; MAX + 5];
        sanitize(&mut l);
        assert_eq!(l.len(), MAX);
        assert!(!l[0].on && l[0].act == "dnd" && l[0].val == "ab");
        let j = serde_json::to_string(&Flow::default()).unwrap();
        assert!(j.contains("\"do\":\"dnd\"") && serde_json::from_str::<Flow>(&j).unwrap() == Flow::default());
    }
}
