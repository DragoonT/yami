// Запись экрана: пишет её yami-shot отдельной программой, а шелл показывает огонёк в баре, останавливает
// и правит настройки. Состояние — файл $XDG_RUNTIME_DIR/yami-shot-rec: о смене говорит строка `recording`
// в сокет, опроса нет. Умерший без прощания процесс виден по /proc раз в секунду, и только пока идёт запись.

use crate::app::{App, SKind, State};
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::title;
use crate::shotcfg::ShotCfg;
use crate::ui::{Act, Cur, Tone, Ui};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rec {
    pub pid: u32,
    /// mp4, webm, gif
    pub kind: String,
    /// начало, мс от 1970, уже сдвинуто на паузы
    pub start: u64,
    /// на паузе: сколько записано, мс
    pub paused: Option<u64>,
}

/// имя модуля бара: в список модулей не входит, бар ставит его сам на время записи
pub const MODULE: &str = "rec";

const FORMATS: &[(&str, &str)] = &[("mp4", "mp4 · открывается везде"), ("webm", "webm · меньше файл"), ("gif", "gif · сразу в чат")];
const QUALITY: &[(&str, &str)] = &[("small", "меньше файл"), ("normal", "обычное"), ("high", "без видимых потерь")];
const SOUND: &[(&str, &str)] = &[("off", "без звука"), ("system", "звук системы"), ("mic", "микрофон"), ("both", "система и микрофон")];
const ENCODER: &[(&str, &str)] = &[("auto", "видеокарта, если умеет"), ("gpu", "только видеокарта"), ("cpu", "только процессор")];
const DITHER: &[(&str, &str)] = &[("pixel", "пиксельная сетка"), ("soft", "мягкие точки"), ("off", "нет")];
const FPS: &[(&str, &str)] = &[("15", "15"), ("24", "24"), ("30", "30"), ("60", "60")];
const GIF_FPS: &[(&str, &str)] = &[("10", "10"), ("15", "15"), ("20", "20"), ("25", "25")];
const COUNT: &[(&str, &str)] = &[("0", "сразу"), ("3", "3"), ("5", "5"), ("10", "10")];
const LIMIT: &[(&str, &str)] = &[("0", "нет"), ("1", "1"), ("5", "5"), ("10", "10"), ("30", "30"), ("60", "60")];
const GIF_W: &[(&str, &str)] = &[("480", "480"), ("640", "640"), ("800", "800"), ("1080", "1080"), ("0", "как есть")];
/// звук значками: что слышно в записи
const EARS: &[(&str, &str)] = &[("off", "mute"), ("system", "speaker"), ("mic", "mic"), ("both", "music")];

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn parse(b: &[u8]) -> Option<Rec> {
    let v: serde_json::Value = serde_json::from_slice(b).ok()?;
    let kind = v["kind"].as_str().filter(|k| matches!(*k, "mp4" | "webm" | "gif"))?;
    let pid = v["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).filter(|p| *p > 1)?;
    Some(Rec { pid, kind: kind.into(), start: v["start"].as_u64()?, paused: v["paused"].as_u64() })
}

/// процесс записи жив: номер мог достаться другой программе, поэтому сверяется имя
fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "yami-shot")
}

/// что сейчас пишется
pub fn now() -> Option<Rec> {
    let p = yami_px::paths::runtime_dir()?.join("yami-shot-rec");
    parse(&yami_px::paths::read_capped_nofollow(&p, 4096)?).filter(|r| alive(r.pid))
}

/// запись для снимков (`shot bar:rec`)
pub fn mock(paused: bool) -> Rec {
    Rec { pid: 0, kind: "mp4".into(), start: unix_ms().saturating_sub(42_000), paused: paused.then_some(754_000) }
}

impl Rec {
    fn secs(&self) -> u64 {
        self.paused.unwrap_or_else(|| unix_ms().saturating_sub(self.start)) / 1000
    }

    fn time(&self) -> String {
        clock(self.secs())
    }
}

/// 0:07, 12:40, 1:02:03
fn clock(s: u64) -> String {
    let s = s.min(359_999);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// место под время: по самым широким цифрам, чтобы бар не дышал каждую секунду
fn widest(t: &str) -> String {
    t.chars().map(|c| if c.is_ascii_digit() { '8' } else { c }).collect()
}

/// огонёк: на паузе — значок паузы, под мышью — «стоп», иначе мигает раз в секунду
fn mark(ui: &Ui, r: &Rec, hov: bool) -> (&'static str, crate::gfx::C) {
    let t = ui.t;
    if hov {
        ("stop", t.on_accent)
    } else if r.paused.is_some() {
        ("pause", t.text_dim)
    } else {
        ("rec", if r.secs().is_multiple_of(2) { t.ember } else { t.ember.fade(0.55) })
    }
}

/// капсула записи в баре: в бегущем ряду видно, что идёт запись и куда жать; на паузе бледнеет
fn capsule(ui: &mut Ui, r: R, rec: &Rec, hov: bool) {
    let t = ui.t;
    let (fill, line) = match (hov, rec.paused.is_some()) {
        (true, _) => (t.red, t.ember),
        (_, true) => (t.surface, t.border),
        _ => (t.red.alpha(0.22), t.red),
    };
    let st = BoxStyle::new(fill, line);
    if ui.cv.style.smooth { ui.cv.pxbox(r, &st) } else { ui.cv.stepped(r, 2, 4, &st) }
}

/// модуль бара: огонёк и время. Щелчок — стоп, правой — пауза
pub fn bar(ui: &mut Ui, st: &State, x: i32, h: i32, measure: bool) -> i32 {
    let Some(rec) = &st.rec else { return 0 };
    let time = rec.time();
    let tw = ui.w(PX, &widest(&time));
    let w = 8 + 14 + 6 + tw + 8;
    if !measure {
        let r = R::new(x - 2, 0, w + 4, h - 1);
        let hov = ui.hover(r);
        let ch = (h - 8).clamp(16, 20);
        capsule(ui, R::new(x, h / 2 - ch / 2, w, ch), rec, hov);
        let (icon, c) = mark(ui, rec, hov);
        ui.cv.icon(icon, x + 8, h / 2 - 7, 2, c);
        let t = ui.t;
        ui.text_in(PX, R::new(x + 28, 0, tw + 4, h - 1), &time, if hov { t.on_accent } else if rec.paused.is_some() { t.text_dim } else { t.text_hi });
        ui.zone(r, Act::Rec("stop"), Cur::Pointer);
    }
    w
}

/// то же в боковом баре: значок и под ним время (длиннее часа — часы и минуты)
pub fn vbar(ui: &mut Ui, st: &State, x: i32, w: i32, y: i32, measure: bool) -> i32 {
    let Some(rec) = &st.rec else { return 0 };
    if !measure {
        let r = R::new(x, y - 2, w, 40);
        let hov = ui.hover(r);
        capsule(ui, R::new(x + 1, y - 1, w - 2, 38), rec, hov);
        let (icon, c) = mark(ui, rec, hov);
        ui.cv.icon(icon, x + w / 2 - 7, y + 3, 2, c);
        let s = rec.secs();
        let time = if s >= 600 { clock(s / 60) } else { rec.time() };
        let t = ui.t;
        ui.text_center(PX, R::new(x, y + 20, w, 14), &time, if hov { t.on_accent } else if rec.paused.is_some() { t.text_dim } else { t.text_hi });
        ui.zone(r, Act::Rec("stop"), Cur::Pointer);
    }
    38
}

/// `record [area|window|screen] [mp4|webm|gif]` или `record stop|pause|cancel` → команда yami-shot
pub fn argv(cmd: &str) -> Option<Vec<String>> {
    let mut w = cmd.split_whitespace().skip(1).peekable();
    let mut a = vec!["yami-shot".to_string(), "record".to_string()];
    match w.peek().copied() {
        Some(c @ ("stop" | "pause" | "cancel")) => {
            a.push(c.into());
            w.next();
            return w.next().is_none().then_some(a);
        }
        Some(m @ ("area" | "window" | "screen")) => {
            a.push(m.into());
            w.next();
        }
        _ => a.push("area".into()),
    }
    if let Some(f) = w.next() {
        a.push(match f {
            "mp4" => "--mp4",
            "webm" => "--webm",
            "gif" => "--gif",
            _ => return None,
        }.into());
    }
    w.next().is_none().then_some(a)
}

impl App {
    /// yami-shot сказал, что запись началась, встала или кончилась
    pub fn rec_changed(&mut self) {
        let r = now();
        if r != self.st.rec {
            self.st.rec = r;
            self.rec_redraw();
        }
    }

    /// раз в секунду, пока идёт запись: время в баре
    pub fn rec_tick(&mut self) {
        let Some(r) = &self.st.rec else { return };
        if !alive(r.pid) {
            self.st.rec = None;
            self.rec_redraw();
        } else if r.paused.is_none() && self.st.set.rec_bar {
            self.dirty(&SKind::Bar);
        }
    }

    fn rec_redraw(&mut self) {
        self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Popup | SKind::Modal));
    }

    /// начать, остановить, поставить на паузу
    pub fn rec_cmd(&mut self, cmd: &str) {
        let Some(a) = argv(cmd) else { return };
        if !crate::proc::have("yami-shot") {
            self.toast_note("запись экрана не установлена", "модуль yami-shot ставится из первой настройки: yami setup");
            return;
        }
        // выделяют по чистому экрану; стоп и пауза открытого не трогают
        if self.st.rec.is_none() && !matches!(a[2].as_str(), "stop" | "pause" | "cancel") {
            self.close_all();
        }
        App::spawn(&a);
    }

    /// переключатели записи: файл yami-shot, а не настройки шелла
    pub fn rec_bool(&mut self, k: &str) {
        self.st.shot_cfg.fresh();
        let c = &mut self.st.shot_cfg;
        match k {
            "rec_cursor" => c.rec_cursor = !c.rec_cursor,
            "rec_now" => c.rec_now = !c.rec_now,
            "rec_frame" => c.rec_frame = !c.rec_frame,
            _ => return,
        }
        c.save();
        self.dirty(&SKind::Modal);
    }

    /// папка из поля ввода
    pub fn rec_dir_apply(&mut self) {
        self.st.shot_cfg.fresh();
        self.st.shot_cfg.rec_dir = self.st.rec_field.text.trim().to_string();
        self.st.field_focus = None;
        self.st.shot_cfg.save();
        self.dirty(&SKind::Modal);
    }

    /// выбрали значение; false — ключ не отсюда
    pub fn rec_pick(&mut self, k: &str, v: &str) -> bool {
        self.st.shot_cfg.fresh();
        if !put(&mut self.st.shot_cfg, k, v) {
            return false;
        }
        self.st.shot_cfg.save();
        self.dirty(&SKind::Modal);
        true
    }
}

fn put(c: &mut ShotCfg, k: &str, v: &str) -> bool {
    let (text, all) = match k {
        "rec_format" => (&mut c.rec_format, FORMATS),
        "rec_quality" => (&mut c.rec_quality, QUALITY),
        "rec_sound" => (&mut c.rec_sound, SOUND),
        "rec_encoder" => (&mut c.rec_encoder, ENCODER),
        "gif_dither" => (&mut c.gif_dither, DITHER),
        _ => {
            let (n, all) = match k {
                "rec_fps" => (&mut c.rec_fps, FPS),
                "gif_fps" => (&mut c.gif_fps, GIF_FPS),
                "rec_count" => (&mut c.rec_count, COUNT),
                "rec_limit" => (&mut c.rec_limit, LIMIT),
                "gif_width" => (&mut c.gif_width, GIF_W),
                _ => return false,
            };
            return match v.parse() {
                Ok(v) if all.iter().any(|x| x.0.parse() == Ok(v)) => {
                    *n = v;
                    true
                }
                _ => false,
            };
        }
    };
    let ok = all.iter().any(|x| x.0 == v);
    if ok {
        *text = v.into();
    }
    ok
}

/// карточки форматов: значок, имя и чем хорош
fn formats(ui: &mut Ui, b: R, cur: &str) {
    let t = ui.t;
    let n = FORMATS.len() as i32;
    let w = (b.w - (n - 1) * 10) / n;
    for (i, (id, about)) in FORMATS.iter().enumerate() {
        let r = R::new(b.x + i as i32 * (w + 10), b.y, w, b.h);
        let (on, hov) = (*id == cur, ui.hover(r));
        let fill = if on { t.red } else if hov { t.surface_hi } else { t.surface };
        let line = if on { t.ember } else if hov { t.red } else { t.border };
        let st = BoxStyle::new(fill, line).shadow(if on { 3 } else { 0 });
        if ui.cv.style.smooth { ui.cv.pxbox(r, &st) } else { ui.cv.stepped(r, 4, 8, &st) }
        // «mp4 · открывается везде»: имя крупно, остальное под ним
        let about = crate::i18n::tr(about).to_string();
        let (name, why) = about.split_once(" · ").unwrap_or((&about, ""));
        let (big, small) = if on { (t.on_accent, t.on_accent) } else { (t.text_hi, t.text_dim) };
        ui.cv.icon(["play", "net", "image"][i % 3], r.x + 14, r.y + (r.h - 21) / 2, 3, if on { t.on_accent } else { t.red });
        let x = r.x + 48;
        ui.cv.text_in(ui.f, crate::font::px(20), R::new(x, r.y + 7, r.right() - x - 8, 26), &name.to_uppercase(), big);
        let why = ui.f.elide(PX, why, r.right() - x - 8);
        ui.cv.text_in(ui.f, PX, R::new(x, r.y + 33, r.right() - x - 8, 20), &why, small);
        ui.note(&about, "", r);
        ui.zone(r, Act::SPick("rec_format", id), Cur::Pointer);
    }
}

/// ряд выбора: подпись слева, справа все значения сразу, выбранное — капсулой
fn row(ui: &mut Ui, b: R, y: i32, label: &str, key: &'static str, all: &'static [(&'static str, &'static str)], cur: &str) -> i32 {
    let t = ui.t;
    let lw = 150;
    ui.text_in(PX, R::new(b.x, y, lw - 8, 30), label, t.text_dim);
    let r = R::new(b.x + lw, y, b.w - lw, 30);
    ui.note(label, "", R::new(b.x, y, b.w, 30));
    ui.cv.pxbox(r, &BoxStyle::new(t.surface, t.border));
    // кнопка не уже своей подписи: лишнее место делится поровну, короткие отдают его длинным
    let n = all.len() as i32;
    let need: Vec<i32> = all.iter().map(|(_, name)| ui.f.width(PX, crate::i18n::tr(name)) + 12).collect();
    let spare = r.w - 6 - need.iter().sum::<i32>();
    let even = (r.w - 6) / n;
    let fits = need.iter().all(|w| *w <= even);
    let mut x1 = r.x + 3;
    for (i, (v, name)) in all.iter().enumerate() {
        let x0 = x1;
        x1 = if i as i32 == n - 1 {
            r.right() - 3
        } else if fits || spare < 0 {
            r.x + 3 + (r.w - 6) * (i as i32 + 1) / n
        } else {
            x0 + need[i] + spare / n
        };
        let q = R::new(x0, r.y + 3, x1 - x0, r.h - 6);
        let (on, hov) = (*v == cur, ui.hover(q));
        if on || hov {
            let st = BoxStyle::new(if on { t.red } else { t.surface_hi }, crate::gfx::C(0));
            if ui.cv.style.smooth { ui.cv.pxbox(q, &st) } else { ui.cv.stepped(q, 2, 4, &st) }
        }
        let c = if on { t.on_accent } else if hov { t.text_hi } else { t.text_dim };
        let icon = if key == "rec_sound" { EARS.iter().find(|e| e.0 == *v).map_or("", |e| e.1) } else { "" };
        let name = crate::i18n::tr(name).to_string();
        // значок — если с ним подпись не режется
        let iw = if icon.is_empty() || ui.f.width(PX, &name) + 30 > q.w { 0 } else { 22 };
        let name = ui.f.elide(PX, &name, q.w - iw - 6);
        let x = q.x + (q.w - iw - ui.f.width(PX, &name)) / 2;
        if iw > 0 {
            ui.cv.icon(icon, x, q.y + (q.h - 14) / 2, 2, c);
        }
        ui.cv.text_in(ui.f, PX, R::new(x + iw, q.y, q.right() - x - iw, q.h), &name, c);
        ui.zone(q, Act::SPick(key, v), Cur::Pointer);
    }
    y + 36
}

/// вкладка «запись»
pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let c = &st.shot_cfg;
    let half = (b.w - 20) / 2;
    let (l, r) = (b.x, b.x + half + 20);
    let mut y = title(ui, b.x, b.y, b.w, "что получится");
    formats(ui, R::new(b.x, y, b.w, 60), &c.rec_format);
    y += 72;
    if c.rec_format == "gif" {
        y = row(ui, b, y, "кадров", "gif_fps", GIF_FPS, &c.gif_fps.to_string());
        y = row(ui, b, y, "ширина до", "gif_width", GIF_W, &c.gif_width.to_string());
        y = row(ui, b, y, "полутона", "gif_dither", DITHER, &c.gif_dither);
    } else {
        y = row(ui, b, y, "кадров", "rec_fps", FPS, &c.rec_fps.to_string());
        y = row(ui, b, y, "качество", "rec_quality", QUALITY, &c.rec_quality);
        y = row(ui, b, y, "звук", "rec_sound", SOUND, &c.rec_sound);
        y = row(ui, b, y, "сжимает", "rec_encoder", ENCODER, &c.rec_encoder);
    }
    y += 8;
    y = title(ui, b.x, y, b.w, "как записывать");
    y = row(ui, b, y, "отсчёт, секунд", "rec_count", COUNT, &c.rec_count.to_string());
    y = row(ui, b, y, "стоп через, минут", "rec_limit", LIMIT, &c.rec_limit.to_string());
    y += 4;
    ui.toggle(R::new(l, y, half, 40), "без панели", "выделил — запись пошла", c.rec_now, Act::SBool("rec_now"));
    ui.toggle(R::new(r, y, half, 40), "курсор", "виден в записи", c.rec_cursor, Act::SBool("rec_cursor"));
    y += 46;
    ui.toggle(R::new(l, y, half, 40), "рамка", "вокруг того, что пишется", c.rec_frame, Act::SBool("rec_frame"));
    ui.toggle(R::new(r, y, half, 40), "время в баре", "щелчок — стоп, правой — пауза", st.set.rec_bar, Act::SBool("rec_bar"));
    y += 52;
    y = title(ui, b.x, y, b.w, "куда");
    let shown = c.rec_folder().display().to_string().replace(&crate::config::home().to_string_lossy().to_string(), "~");
    ui.field(R::new(b.x, y, b.w - 130, 30), &st.rec_field, &shown, st.field_focus == Some("rec_dir"), false, Act::SField("rec_dir"));
    ui.button(R::new(b.right() - 120, y + 2, 120, 26), "применить", "check", Tone::Primary, false, true, Act::RecDir);
    y += 46;
    let on = st.rec.is_some();
    ui.button(R::new(l, y, b.w, 30), if on { "остановить запись" } else { "записать область" }, if on { "stop" } else { "rec" }, Tone::Primary, false, true, Act::Rec(if on { "stop" } else { "go" }));
    y += 44;
    y = title(ui, b.x, y, b.w, "клавиши");
    let t = ui.t;
    for (k, v) in [("shift+print", "запись области, ещё раз — стоп"), ("в оверлее", "r — снимок или запись · enter — весь экран")] {
        ui.text_in(PX, R::new(b.x, y, 130, 20), k, t.red);
        ui.text_in(PX, R::new(b.x + 140, y, b.w - 140, 20), v, t.text_dim);
        y += 22;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_take_only_known_words() {
        let j = |s: &str| argv(s).map(|a| a.join(" "));
        assert_eq!(j("record").as_deref(), Some("yami-shot record area"));
        assert_eq!(j("record gif").as_deref(), Some("yami-shot record area --gif"));
        assert_eq!(j("record window webm").as_deref(), Some("yami-shot record window --webm"));
        assert_eq!(j("record stop").as_deref(), Some("yami-shot record stop"));
        for bad in ["record --at", "record area --gif", "record stop now", "record screen gif x"] {
            assert_eq!(j(bad), None, "{bad}");
        }
    }

    #[test]
    fn state_file_is_not_trusted() {
        assert_eq!(parse(br#"{"kind":"mp4","paused":null,"pid":77,"start":5}"#), Some(Rec { pid: 77, kind: "mp4".into(), start: 5, paused: None }));
        assert_eq!(parse(br#"{"kind":"mp4","paused":900,"pid":77,"start":5}"#).and_then(|r| r.paused), Some(900));
        for bad in [&b"{"[..], br#"{"kind":"sh","pid":77,"start":5}"#, br#"{"kind":"gif","pid":1,"start":5}"#, br#"{"kind":"gif","pid":77}"#] {
            assert_eq!(parse(bad), None);
        }
        assert!(!alive(std::process::id()), "чужой процесс"); // i18n-ok
    }

    #[test]
    fn every_choice_on_the_tab_is_taken() {
        let mut c = ShotCfg::default();
        for (k, l) in [("rec_format", FORMATS), ("rec_quality", QUALITY), ("rec_sound", SOUND), ("rec_encoder", ENCODER), ("gif_dither", DITHER), ("rec_fps", FPS), ("gif_fps", GIF_FPS), ("rec_count", COUNT), ("rec_limit", LIMIT), ("gif_width", GIF_W)] {
            for (v, _) in l {
                assert!(put(&mut c, k, v), "{k} {v}");
            }
            assert!(!put(&mut c, k, "7777"), "{k}");
        }
        assert_eq!((c.rec_format.as_str(), c.rec_fps, c.rec_limit, c.gif_width), ("gif", 60, 60, 0));
        assert!(!put(&mut c, "dock_look", "dock"));
    }

    #[test]
    fn time_is_short() {
        assert_eq!((clock(7).as_str(), clock(760).as_str(), clock(3723).as_str()), ("0:07", "12:40", "1:02:03"));
        assert_eq!(widest("12:40"), "88:88");
    }
}
