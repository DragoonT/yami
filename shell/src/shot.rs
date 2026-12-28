// Снимки панелей без Wayland: рисует в память и пишет PNG. Чтобы проверить вид и перевод,
// не трогая экран пользователя (и не открывая ничего поверх его игры).
//
//   yami-shell shot [ЦЕЛЬ…] [--lang ru|en] [--theme dark|light] [--defaults] [--transparent] [-o ПАПКА]
//
// Без цели — все панели. При --lang en печатает надписи, оставшиеся русскими, и выходит с 1.
// Окна, программы и уведомление — мок-овые (снимок не зависит от машины), датчики — настоящие.

use yami_px::Dist;
use crate::app::{Modal, Popup, Res, State, BAR_H};
use crate::config::{Settings, Widget};
use crate::font::Fonts;
use crate::gfx::Canvas;
use crate::icons::Icons;
use crate::niri::{Niri, Win, Ws};
use crate::gfx::{C, R};
use crate::ui::Ui;
use std::path::{Path, PathBuf};
use std::time::Instant;

const TARGETS: &[&str] = &[
    "bar",
    "bar:pill",
    "bar:rec",
    "bar:rec-pause",
    "bar:rec-left",
    "bar:shelf",
    "bar:shelf-left",

    "bar:float",
    "bar:islands",
    "bar:compact",
    "bar:sys",
    "bar:sys-graph",
    "bar:sys-number",
    "bar:tasks-left",
    "bar:tasks-mid",
    "bar:tasks-right",
    "bar:tasks-crowd",
    "bar:privacy",
    "bar:music",
    "bar:music-lyrics",
    "bar:left",
    "bar:right",
    "bar:left-float",
    "bar:right-full",
    "settings:home",
    "settings:search",
    "settings:news",
    "settings:logs",
    "settings:icons",
    "settings:launcher",
    "settings:desk",
    "settings:color",
    "settings:bar",
    "settings:bar-look",
    "settings:bar-ws",
    "settings:bar-ws-fixed",
    "settings:color-themes",
    "settings:color-apps",
    "settings:color-apps-scroll",
    "settings:color-catalog",
    "settings:wall-skwd",
    "settings:widgets",
    "settings:clock-font",
    "settings:font-shell",
    "settings:font-mono",
    "settings:look",
    "settings:anim",
    "settings:look-sets",
    "settings:wall",
    "settings:system",
    "settings:sound",
    "settings:music",
    "settings:music-end",
    "settings:net",
    "settings:bt",
    "settings:about",
    "launcher",
    "launcher:calc",
    "launcher:find",
    "launcher:win",
    "launcher:cmd",
    "launcher:all",
    "launcher:strip",
    "launcher:large",
    "launcher:small",
    "launcher:grid",
    "launcher:none",
    "emoji",
    "reply",
    "clipboard",
    "power",
    "popup:cal",
    "popup:sound",
    "popup:media",
    "popup:media-flat",
    "popup:media-both",
    "popup:media-lyrics",
    "popup:media-plain",
    "popup:media-minimal",
    "popup:media-none",
    "popup:media-ring",
    "popup:media-city",
    "popup:peek",
    "popup:peek-cover",
    "popup:peek-viz",
    "popup:net",
    "popup:wifi",
    "popup:wifi-qr",
    "popup:bt",
    "popup:privacy",
    "popup:control",
    "popup:control-media",
    "popup:control-net",
    "popup:bright",
    "popup:bright-none",
    "popup:sys",
    "popup:profile",
    "popup:tray",
    "shelf",
    "shelf:over",
    "shelf:empty",
    "shelf:one",
    "shelf:pack",
    "shelf:unpack",
    "shelf:detail",
    "shelf:clean",
    "shelf:pdf",
    "shelf:join",
    "shelf:video",
    "shelf:gif",
    "shelf:work",
    "shelf:done",
    "shelf:cleaned",
    "shelf:many",
    "shelf:fail",
    "shelf:shelf-left",
    "shelf:video-right",
    "shelf:done-bottom",
    "shelf:shelf-strip",
    "shelf:shelf-islands",
    "popup:phone",
    "popup:phone-pair",
    "popup:phone-new",
    "popup:phone-off",
    "popup:phone-none",
    "popup:phone-buttons",
    "walls",
    "menu:widget",
    "widget:clock",
    "widget:graph",
    "widget:net",
    "widget:media",
    "widget:media-poster",
    "widget:media-strip",
    "widget:media-none",
    "widget:media-card+vinyl",
    "widget:media-card+disc",
    "widget:viz",
    "widget:scene",
    "widget:scene-vinyl",
    "widget:scene-lyrics",
    "widget:scene-city",
    "widget:scene-stage+cubes",
    "widget:scene-s",
    "widget:scene-l",
    "widget:scene-none",
    "widget:cal",
    "widget:weather",
    "widget:weather-s",
    "widget:weather-l",
    "widget:weather-none",
    "widget:bt",
    "widget:bt-l",
    "widget:phone",
    "widget:phone-s",
    "widget:phone-l",
    "widget:phone-buttons",
    "widget:script",
    "widget:script-none",
    "popup:weather",
    "popup:weather-none",
    "notif",
    "notif:shot",
    "grid",
    "osd",
    "lock",
    "lock:finger",
    "curtain",
    "curtain:badge",
    "osd:curtain",
    "osd:bright",
    "osd:layout",
    "settings:shots",
    "settings:record",
    "settings:shelf",
    "settings:windows",
    "settings:input",
    "settings:dock",
    "settings:dock-end",
    "settings:screens",
    "settings:bar-drag",
    "settings:keys",
    "settings:games",
    "settings:fx",
    "settings:flow",
    "fx:snow",
    "fx:rain",
    "fx:leaves",
    "fx:sakura",
    "fx:fireflies",
    "fx:fireworks",
    "fx:wave",
    "settings:fonts",
    "settings:terminal",
    "settings:keys-rec",
    "settings:keys-custom",
    "settings:keys-layout",
    "settings:agents",
    "settings:phone",
    "settings:backups",
    "settings:login",
    "settings:login-fail",
    "settings:login-none",
    "settings:finger",
    "settings:notif",
    "settings:system-scroll",
    "settings:updates",
    "settings:updates-new",
    "settings:updates-busy",
    "settings:updates-pick",
    "settings:updates-need",
    "welcome:hello",
    "welcome:hello-leave",
    "welcome:style",
    "welcome:style-more",
    "welcome:wall",
    "welcome:bar",
    "welcome:niri",
    "welcome:niri-others",
    "welcome:modules",
    "welcome:modules-pass",
    "welcome:modules-busy",
    "welcome:modules-failed",
    "welcome:done",
    "dock",
    "dock:hover",
    "dock:hover+round+line",
    "dock:notch+badge",
    "dock:none+badge",
    "dock:left+hover",
    "dock:none+hover+plain+dot",
    "dock:many",
    "dock:drag",
    "dock:fill+square",
    "desktop",
    "desktop:band",
    "desktop:drag",
    "desktop:rename",
    "titlebar",
    "maskedit",
    "icons",
    "pxicons",
];

/// снимки тесноты: обрезка многоточием там задумана (--fit её не считает)
const CROWD: &[&str] = &["bar:pill", "bar:tasks-crowd"];

/// надписи, которые и в английском интерфейсе пишутся по-русски
const NATIVE: &[&str] = &["Русский"]; // i18n-ok

/// --transparent: без подложки, с честной альфой (картинки для README кладутся на обои)
static CLEAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// --scale: масштаб экрана в 1/120, как его присылает композитор (120 — обычный экран)
static SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(120);
/// --dry: только проверка вёрстки и перевода в памяти, без записи PNG на диск (быстрее в разы)
static DRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn run(args: &[String]) -> i32 {
    let mut lang = String::new();
    let mut out = PathBuf::from("shots");
    let mut defaults = false;
    let mut fit = false;
    let mut mode: Option<bool> = None;
    let mut font = String::new();
    let mut plain = false;
    let mut targets: Vec<String> = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--lang" => lang = it.next().cloned().unwrap_or_default(),
            "-o" | "--out" => out = it.next().map(PathBuf::from).unwrap_or(out),
            "--defaults" => defaults = true,
            "--fit" => fit = true,
            "--theme" => mode = it.next().map(|m| m == "light"),
            "--font" => font = it.next().cloned().unwrap_or_default(),
            "--smooth" => plain = true,
            "--transparent" => CLEAR.store(true, std::sync::atomic::Ordering::Relaxed),
            "--scale" => SCALE.store((it.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0).clamp(0.5, 4.0) * 120.0).round() as u32, std::sync::atomic::Ordering::Relaxed),
            "--dry" => DRY.store(true, std::sync::atomic::Ordering::Relaxed),
            "-h" | "--help" | "list" => {
                println!("yami-shell shot [TARGET…] [--lang CODE] [--font FAMILY] [--smooth] [--defaults] [--fit] [--scale N] [--dry] [--transparent] [-o DIR]\ntargets: {} (and settings:TAB-end: a tab scrolled to its bottom)", TARGETS.join(" "));
                return 0;
            }
            t if TARGETS.contains(&t) => targets.push(t.to_string()),
            // icons:НАБОР — значки другого установленного набора
            t if t.strip_prefix("icons:").is_some_and(|n| !n.is_empty()) => targets.push(t.to_string()),
            // widget:clock-ВИД+ШРИФТ — циферблат любым шрифтом
            t if t.strip_prefix("widget:clock-").is_some_and(|n| n.contains('+')) => targets.push(t.to_string()),
            // любая вкладка, прокрученная до низа: settings:ВКЛАДКА-end
            t if t.strip_suffix("-end").and_then(|x| x.strip_prefix("settings:")).is_some_and(|x| crate::settings::find(x).is_some()) => targets.push(t.to_string()),
            t => {
                eprintln!("shot: unknown target {t}; `yami-shell shot list`");
                return 2;
            }
        }
    }
    if targets.is_empty() {
        targets = TARGETS.iter().map(|s| s.to_string()).collect();
        // и каждая вкладка, прокрученная до низа: то, что ниже первого экрана, тоже должно влезать
        targets.extend(crate::settings::tabs().filter(|t| !t.own_scroll).map(|t| format!("settings:{}-end", t.id)));
    }
    let mut set = if defaults { Settings::default() } else { Settings::load() };
    if !lang.is_empty() {
        set.lang = lang;
    }
    if plain {
        set.set_plain(true);
    }
    // вёрстка со своим шрифтом шелла (#85)
    if !font.is_empty() {
        set.font_shell = font;
    }
    if let Some(l) = mode {
        set.light = l;
    }
    crate::i18n::set(&set.lang);
    let mut res = Res { icons: Icons::new(&set.icon_theme), fonts: Fonts::with(&set.font_family()), font: set.font_family(), iset: crate::app::icon_set(&set.icon_theme) };
    let mut st = State::new(set, mock_niri());
    res.icons.set_pix(st.set.pix(&st.t), st.set.icon_pixel);
    st.apps = mock_apps();
    mock_tray(&mut st);
    st.sys.sample();
    let task = |name: &str, cpu: f32, mb: f32| crate::tasks::Task { name: name.into(), cpu, mb, pids: vec![] };
    st.tasks.top = vec![task("cargo", 0.41, 812.0), task("firefox", 0.06, 2380.0), task("Discord", 0.03, 640.0), task("niri", 0.02, 96.0), task("kitty", 0.0, 58.0)];
    st.timers = vec![crate::timer::Timer { end: crate::clock::unix_now() as u64 + 245, label: "tea".into() }];
    mock_sys(&mut st.sys);
    let dry = DRY.load(std::sync::atomic::Ordering::Relaxed);
    if !dry && std::fs::create_dir_all(&out).is_err() {
        eprintln!("shot: cannot create {}", out.display());
        return 2;
    }
    crate::i18n::audit(crate::i18n::translated());
    yami_px::gfx::watch_text(fit);
    let (mut bad, mut loose, mut io_err) = (0, 0, 0);
    for t in &targets {
        let path = out.join(format!("{}.png", t.replace(':', "-")));
        // снимок полки ставит свой бар: следующему — прежние настройки
        let set = (t.starts_with("shelf") || t.starts_with("launcher:")).then(|| st.set.clone());
        let shot = shoot(&mut st, &mut res, t, &path);
        if let Some(s) = set {
            st.set = s;
        }
        if !shot {
            io_err += 1;
        }
        if fit {
            // эти снимки и проверяют тесноту: там многоточие — задуманное
            let p: Vec<String> = yami_px::gfx::fit_report().into_iter().filter(|p| !(CROWD.contains(&t.as_str()) && p.starts_with("cut "))).collect();
            loose += p.len();
            for s in p {
                println!("{}  layout: {s}", path.display());
            }
        }
        let missed: Vec<String> = crate::i18n::take_missed().into_iter().filter(|s| !NATIVE.contains(&s.as_str())).collect();
        if missed.is_empty() {
            println!("{}", path.display());
        } else {
            bad += missed.len();
            println!("{}  untranslated: {}", path.display(), missed.iter().map(|s| format!("«{s}»")).collect::<Vec<_>>().join(" "));
        }
    }
    if io_err > 0 {
        eprintln!("shot: failed to write {io_err} PNG file(s)");
        return 1;
    }
    if bad > 0 {
        eprintln!("shot: {bad} untranslated string(s): add them to PAIRS in i18n.rs or use tf!/tr()");
        return 1;
    }
    if loose > 0 {
        eprintln!("shot: {loose} text(s) do not fit: cut, past the edge or over another text");
        return 1;
    }
    0
}

/// --fit: надписи, которым не хватило места (длинные языки): обрезаны многоточием или по
/// строкам, вылезли за свою обрезку, легли на другую надпись того же холста
fn shoot(st: &mut State, res: &mut Res, target: &str, path: &Path) -> bool {
    let (kind, arg) = target.split_once(':').unwrap_or((target, ""));
    // образцы формы бара: свои настройки — только на этот снимок
    if kind == "bar" && !arg.is_empty() {
        let (set, media, wins) = (st.set.clone(), st.media.clone(), st.niri.wins.clone());
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        st.set.bar_float = true;
        st.set.bar_center_align = "center".into();
        if arg == "pill" {
            // как в issue: плашка 60 %, столы и длинный трек слева, часы ровно по центру
            st.set.bar_width_pc = 60;
            st.set.bar_left = v(&["workspaces", "sep", "media"]);
            st.set.bar_center = v(&["clock"]);
            st.set.bar_right = v(&["settings", "net", "vol", "temp"]);
            st.media.title = "a very long track title that pushes the clock".into();
        } else if arg == "compact" {
            // #11: трей стрелкой и короткая температура
            st.set.bar_width_pc = 100;
            st.set.tray_mode = "arrow".into();
            st.set.temp_style = "compact".into();
            st.set.bar_right = v(&["tray", "sep", "net", "cpu", "temp", "sep", "vol", "sep", "clock", "sep", "settings", "power"]);
        } else if arg.starts_with("tasks") {
            // #28: окна стола в любой группе, своей ширины; в тесноте сжимаются только они
            st.set.bar_width_pc = 100;
            st.media.title = "Midnight City".into();
            let (l, c, r): (&[&str], &[&str], &[&str]) = match arg {
                "tasks-left" => (&["launcher", "sep", "workspaces", "sep", "tasks"], &["clock"], &["tray", "net", "vol", "sep", "settings", "power"]),
                "tasks-right" => (&["launcher", "sep", "workspaces"], &["clock"], &["tasks", "sep", "net", "vol", "sep", "settings", "power"]),
                _ => (&["launcher", "sep", "workspaces"], &["tasks", "sep", "clock", "media"], &["tray", "net", "vol", "sep", "settings", "power"]),
            };
            (st.set.bar_left, st.set.bar_center, st.set.bar_right) = (v(l), v(c), v(r));
            if arg == "tasks-crowd" {
                for i in 3..=14u64 {
                    st.niri.wins.push(Win { id: i, app_id: "kitty".into(), title: format!("~/src/project-{i}"), ws: Some(1), ..Default::default() });
                }
            }
        } else if arg.starts_with("left") || arg.starts_with("right") {
            // боковой бар: столбец модулей; -float — плашка 70 % высоты, -full — все узкие виды разом
            st.set.bar_pos = if arg.starts_with("left") { "left" } else { "right" }.into();
            st.set.bar_float = arg.ends_with("float");
            st.set.bar_width_pc = if arg.ends_with("float") { 70 } else { 100 };
            st.media.title = "Midnight City".into();
            if arg.ends_with("full") {
                st.set.clock_seconds = true;
                st.set.cpu_style = "graph".into();
                st.set.bar_left = v(&["launcher", "sep", "workspaces", "sep", "tasks"]);
                st.set.bar_center = v(&["clock", "sep", "media"]);
                st.set.bar_right = v(&["privacy", "tray", "sep", "kb", "cpu", "ram", "temp", "netspeed", "sep", "weather", "night", "notif", "vol", "net", "sep", "settings", "power"]);
                mock_privacy(st);
                mock_weather(st, true);
            } else if arg.ends_with("float") {
                st.set.bar_left = v(&["launcher", "sep", "workspaces"]);
                st.set.bar_center = v(&["tasks"]);
                st.set.bar_right = v(&["tray", "sep", "cpu", "vol", "net", "sep", "clock", "sep", "power"]);
            }
        } else if arg == "islands" {
            st.set.bar_islands = true;
            st.set.bar_width_pc = 100;
            st.set.bar_right = v(&["tray", "net", "vol", "caffeine", "drawer", "clock", "settings", "power"]);
            st.caffeine = true;
            st.media.title = "Midnight City".into();
        } else if arg.starts_with("rec") {
            // идёт запись экрана; -pause — на паузе, -left — боковой бар
            st.set.bar_width_pc = 100;
            if arg.ends_with("left") {
                st.set.bar_pos = "left".into();
            }
            st.rec = Some(crate::recmod::mock(arg.ends_with("pause")));
        } else if arg.starts_with("shelf") {
            // файлы на полке обрабатываются, а сама она убрана; -left — боковой бар
            st.set.bar_width_pc = 100;
            if arg.ends_with("left") {
                st.set.bar_pos = "left".into();
            }
            crate::shelf::mock(st, &mut res.fonts, "work", None, (1280, 720));
            st.liquid = None;
        } else if arg == "privacy" {
            // индикатор приватности: микрофон, камера и показ экрана заняты разом
            st.set.bar_width_pc = 100;
            st.set.bar_right = v(&["privacy", "sep", "net", "vol", "sep", "clock", "sep", "settings", "power"]);
            mock_privacy(st);
        } else if arg.starts_with("music") {
            // модуль музыки: обложка, визуализатор, название; -lyrics — строка песни
            st.set.bar_width_pc = 100;
            st.set.bar_center = v(&["media"]);
            mock_song(st);
            if arg.ends_with("lyrics") {
                st.set.music.bar_text = "lyrics".into();
                st.set.music.bar_width = 400;
                mock_lyrics(st);
                // строка, что влезает целиком: длинная едет за спетым, а снимок стоит
                let l = st.lyrics.lines.iter().find(|l| l.text.len() < 40).map_or(0.0, |l| l.at);
                st.media.pos = l + 2.0;
            }
        } else if arg.starts_with("sys") {
            // #8: видеокарта и диск рядом с цп, озу и температурой; sys-graph — стилем «график»
            st.set.bar_width_pc = 100;
            st.set.cpu_style = if arg == "sys-graph" { "graph" } else if arg == "sys-number" { "number" } else { "gauge" }.into();
            st.set.bar_right = v(&["cpu", "ram", "gpu", "temp", "disk", "sep", "weather", "sep", "clock"]);
            mock_weather(st, true);
            let sy = &mut st.sys;
            (sy.has_gpu, sy.gpu_sleep, sy.gpu_load, sy.gpu_temp, sy.disk) = (true, false, 0.42, 61.0, 0.73);
            for i in 0..40 {
                sy.h_gpu_load.push(((i * 5 % 13) as f32 / 13.0) * 0.9);
            }
        } else {
            st.set.bar_width_pc = 100;
        }
        let ok = shoot(st, res, "bar", path);
        st.set = set;
        st.media = media;
        st.niri.wins = wins;
        (st.mic, st.camera, st.niri.casts) = (vec![], vec![], vec![]);
        (st.scene, st.viz, st.lyrics) = Default::default();
        return ok;
    }
    st.modal = None;
    st.welcome = None;
    st.mods_here = crate::welcome::Here::all();
    st.popup = None;
    st.menu = None;
    st.osd = None;
    st.curtain = None;
    st.locked = false;
    if st.wall.is_none() && (matches!(kind, "bar" | "lock") || matches!(target, "settings:wall" | "settings:home")) {
        // обои — как у шелла, только без нити
        st.wall = crate::wall::prepare(&crate::wall::Job::new(&st.set, &st.t, 1920, 1080, crate::wall::source(st))).0.map(std::rc::Rc::new);
    }
    let (w, h) = match kind {
        // бар как на мониторе 1920: с отступом и тенью, если он плашкой
        "bar" if crate::bar::vert(&st.set) => {
            // боковой — столбец монитора 1080 в высоту и полоска стола рядом
            let (m, _, th) = crate::bar::geo(&st.set, 1080);
            (m + th + 6, 1080)
        }
        "bar" => {
            let (top, _, sh) = crate::bar::geo(&st.set, 1920);
            (1920, (top + sh + 6).max(BAR_H))
        }
        "settings" => {
            st.modal = Some(Modal::Settings);
            // ВКЛАДКА-end — та же вкладка, прокрученная до самого низа (проверка, что низ виден)
            st.stab = crate::settings::find(arg.trim_end_matches("-end")).map(|t| t.id).unwrap_or("color");
            if arg == "backups" {
                crate::backups::mock(st);
            }
            if arg == "phone" {
                crate::phone::mock(st, "pair");
                st.phone.s.devices.push(crate::phone::PDev { id: "c".repeat(32), name: "Galaxy Tab".into(), kind: "tablet".into(), paired: true, ..Default::default() });
                // свои кнопки в списке и на местах
                let pair = std::mem::take(&mut st.phone.s.devices);
                crate::phone::mock(st, "buttons");
                st.phone.s.devices = pair;
            }
            if arg == "sound" {
                mock_audio(st);
            }
            if arg == "net" {
                mock_net(st, false);
            }
            if arg == "bt" {
                // образец, а не адаптер этой машины: подключённые с зарядом, сопряжённое, новое рядом
                mock_bt(st);
                st.bt.discovering = true;
            }
            if st.sel_widget == 0 {
                st.sel_widget = st.set.widgets.first().map(|w| w.id).unwrap_or(0);
            }
            // #27: итог перекраски — свой fastfetch, своя палитра starship, шаблоны с разным итогом
            if st.stab == "color-apps" || matches!(arg, "color-apps-scroll" | "color-catalog") {
                let tpl = |file: &str, output: &str, state: &str, keys: &[&str]| crate::restyle::Tpl { file: file.into(), output: output.into(), state: state.into(), keys: keys.iter().map(|k| k.to_string()).collect() };
                st.set.templates_off = vec!["dunst".into()];
                st.restyle = crate::restyle::Status {
                    fetch: Some("~/.config/fastfetch/yami.jsonc".into()),
                    starship: Some("catppuccin_mocha".into()),
                    tpls: vec![
                        tpl("equibop.css", "~/.config/equibop/themes/yami.css", "ok", &[]),
                        tpl("waybar.css", "~/.config/waybar/colors.css", "hand", &[]),
                        tpl("rofi.rasi", "~/.config/rofi/yami.rasi", "unknown", &["acccent"]),
                        tpl("vesktop-a-very-long-template-name.css", "~/.config/vesktop/themes/a/very/deep/folder/with/a/long/name/yami.theme.css", "ok", &[]),
                        tpl("dunst", "~/.config/dunst/dunstrc.d/yami.conf", "off", &[]),
                        tpl("helix", "~/.config/helix/themes/yami.toml", "ok", &[]),
                    ],
                };
            }
            if st.stab == "color-themes" {
                let card = |name: &str, accent: u32, light: bool, wall: bool| crate::bundle::Card { name: name.into(), accent, light, wall };
                st.themes = vec![card("ash-dark", 0xa8a29c, false, false), card("sakura evening", 0xd9577c, false, true), card("paper", 0x3a9fd0, true, false), card("amber-light", 0xd98e1f, true, true), card("venom", 0x5fae34, false, false)];
                st.theme_note = crate::tf!("сохранена: {}", "saved: {}", "salvo: {}", "ash-dark");
            }
            // обои с skwd-wall: он стоит и включён, выбрано видео (здесь — его кадр)
            st.skwd_here = arg == "wall-skwd";
            if arg == "wall-skwd" {
                st.stab = "wall";
                st.set.wall_skwd = true;
                st.skwd.pick = Some(("/home/you/Videos/wallpapers/neon-rain.jpg".into(), "video".into()));
            } else if st.set.wall_skwd && st.skwd.pick.as_ref().is_some_and(|p| p.0.starts_with("/home/you")) {
                st.set.wall_skwd = false;
                st.skwd.pick = None;
            }
            // «всегда пять», римские, значки окон, плоские: то, что в баре даёт настройка столов
            if arg == "bar-ws-fixed" {
                st.stab = "bar-ws";
                let k = crate::workspaces::key(st.niri.comp).to_string();
                st.set.workspaces.insert(k, crate::workspaces::WsCfg { show: "fixed".into(), label: "roman".into(), icons: true, style: "flat".into(), click_active: "back".into(), ..Default::default() });
            }
            if arg == "bar-drag" {
                // фишка «музыка» в руке над правым рядом, щель раскрыта
                st.stab = "bar";
                st.still = true;
                st.bar_ed.drag = Some(crate::settings::BDrag { from: None, name: "media".into(), x: 560, y: 292, off: (20, 12), target: Some((2, 3)), out: false });
            }
            if arg == "screens" && (crate::comp::niri() || crate::comp::hyprland()) {
                st.disp.outs = crate::displays::mock();
            }
            if arg == "widgets" {
                // все виды и источники в списке, чтобы --lang en видел каждую подпись
                let mut ws = vec![];
                for (i, (k, _)) in crate::widgets::KINDS.iter().enumerate() {
                    ws.push(crate::config::Widget::new(i as u32 + 1, k));
                }
                for (i, (src, _)) in crate::widgets::SOURCES.iter().enumerate() {
                    ws.push(crate::config::Widget { source: src.to_string(), ..crate::config::Widget::new(20 + i as u32, "graph") });
                }
                st.set.widgets = ws;
                st.sel_widget = 1;
            }
            st.dial_pick = None;
            if let "font-shell" | "font-mono" = arg {
                st.stab = "fonts";
                crate::dialfont::mock(st, if arg == "font-mono" { crate::dialfont::MONO } else { crate::dialfont::SHELL });
            }
            if arg == "clock-font" {
                st.stab = "widgets";
                st.set.widgets = vec![crate::config::Widget::new(1, "clock")];
                st.sel_widget = 1;
                crate::dialfont::mock(st, 1);
            }
            if arg == "color-apps-scroll" {
                // низ страницы «программы»: итог своих шаблонов (#27)
                st.stab = "color-apps";
                st.sscroll = (400, "color-apps");
                st.sscroll_h.set(1200);
            }
            if arg == "color-catalog" {
                // самый низ: готовые шаблоны (#31), helix уже добавлен
                st.stab = "color-apps";
                st.sscroll = (1160, "color-apps");
                st.sscroll_h.set(2000);
            }
            if st.stab == "icons" || arg.starts_with("look-") {
                // наборы значков и курсоров этой машины (как их соберёт нить), на образце — с прокруткой к ним
                st.sets = Some(crate::iconsets::build(st.set.pix(&st.t), st.set.icon_pixel));
                st.sets_note = crate::tf!("поставлено: {}", "installed: {}", "instalado: {}", "Bibata-Modern-Ice");
            }
            if st.stab == "logs" {
                st.logs.set(crate::logtab::mock());
                let open = crate::logtab::id(&st.logs.rows[7]);
                st.logs.open.insert(open);
            }
            // поиск по строкам: что находится по одному слову
            if arg != "search" {
                st.set_search.clear();
                if st.field_focus == Some("set_search") {
                    st.field_focus = None;
                }
            } else {
                st.set_search.set(match crate::i18n::code() {
                    "ru" => "размытия", // i18n-ok
                    "pt-BR" => "ícones",
                    "de" => "Fenster",
                    _ => "window",
                });
                st.field_focus = Some("set_search");
            }
            if arg == "look-sets" {
                st.stab = "icons";
                st.sscroll = (300, "icons");
                st.sscroll_h.set(1600);
                st.sets_ask = st.sets.as_ref().and_then(|s| s.icons.iter().find(|c| c.own)).map(|c| c.name.clone());
            }
            if arg == "system-scroll" {
                // вкладка пролистана: шапка и полоса прокрутки на месте, зоны под шапкой обрезаны
                st.stab = "system";
                st.sscroll = (90, "system");
                st.sscroll_h.set(900);
            }
            if arg == "finger" {
                st.stab = "finger";
                st.finger = crate::finger::mock();
            }
            if let Some(k) = arg.strip_prefix("login") {
                // образец: стоит и вошли / не поднялся / не установлен
                st.stab = "login";
                st.login_probe = crate::login::Probe {
                    installed: k != "-none",
                    look: k != "-none",
                    dm: Some(k != "-none"),
                    last: match k {
                        "-fail" => "2026-11-07 10:58:27 text it did not come up 2 times in a row".into(),
                        "-none" => String::new(),
                        _ => "2026-11-07 10:59:43 ok 412".into(),
                    },
                };
            }
            if arg.starts_with("updates") {
                // образец, а не то, что стоит на этой машине
                st.stab = "updates";
                st.upd = crate::update::Upd::mock(arg);
            }
            if arg == "flow" {
                let f = |when: &str, arg: &str, act: &str, val: &str| crate::flow::Flow { when: when.into(), arg: arg.into(), act: act.into(), val: val.into(), ..Default::default() };
                st.set.flows = vec![f("time", "22:00-07:00", "night", ""), f("app", "obs*", "dnd", ""), f("battery", "30", "saver", ""), f("time", "ночью", "run", "")]; // i18n-ok
            }
            if let Some(k) = arg.strip_prefix("keys-") {
                // запись сочетания в разгаре; свои команды с одной записью
                st.stab = "keys";
                if k == "rec" {
                    st.keys.capture = Some("launcher".into());
                } else if k == "layout" {
                    st.keys.cat = "layout";
                } else {
                    st.keys.cat = "custom";
                    st.set.custom_binds = vec![crate::keys::Custom { key: "Mod+Shift+B".into(), cmd: "kitty -e btop".into() }];
                    st.keys.new_key = "Mod+Alt+M".into();
                }
            }
            crate::settings::size(&st.set, (4096, 4096))
        }
        "welcome" => {
            st.modal = Some(Modal::Settings);
            crate::welcome::mock(st, arg);
            crate::settings::size(&st.set, (4096, 4096))
        }
        "launcher" | "clipboard" => {
            st.modal = Some(Modal::Launcher);
            // launcher:strip (любимые, номера), :large, :small, :grid, :none — вид из настроек
            match arg {
                "strip" => {
                    st.set.launcher_pins = vec!["firefox".into(), "steam".into(), "kitty".into()];
                    st.set.launcher_nums = true;
                }
                "large" => st.set.launcher_size = "large".into(),
                "small" => (st.set.launcher_size, st.set.launcher_hint) = ("small".into(), false),
                "grid" => (st.set.launcher_grid, st.set.launcher_pins) = (true, vec!["steam".into()]),
                _ => {}
            }
            let size = st.launcher.fit(&st.set, (4096, 4096));
            st.launcher.open(kind == "clipboard", &st.apps, &st.niri.wins);
            if kind == "clipboard" {
                // свой буфер, не владельца: текст, картинка с миниатюрой и картинка, что ещё декодируется
                st.launcher.pins = vec![];
                st.launcher.clip_lines = ["12\thttps://github.com/Trendorin/yami", "11\t[[ binary data 812 KiB png 1920x1080 ]]", "10\tcargo build --release", "9\t[[ binary data 40 KiB jpeg 640x480 ]]", "8\tniri msg focused-window"].map(String::from).to_vec();
                let px = (0..48 * 24).map(|i| { let (x, y) = (i % 48, i / 48); 0xff000000 | ((x * 5) as u32) << 16 | ((y * 8) as u32) << 8 | 0x60 }).collect();
                st.launcher.thumbs.insert("11".into(), Some(crate::gfx::Img { w: 48, h: 24, px }));
                st.launcher.refresh(&st.apps, &st.niri.wins);
            }
            // launcher:calc, :find (окна и настройки), :cmd, :all (Ctrl+A)
            let q = match arg {
                "calc" => "2+2*3",
                "find" => "vrr",
                "win" => "wiki",
                "cmd" => "> btop",
                "all" => "firefox",
                "large" => "fi",
                "none" => "qqqq",
                _ => "",
            };
            if !q.is_empty() {
                st.launcher.field.set(q);
                if arg == "all" {
                    st.launcher.field.select_all();
                }
                st.launcher.refresh(&st.apps, &st.niri.wins);
            }
            size
        }
        "reply" => {
            st.modal = Some(Modal::Reply);
            st.reply = crate::reply::Reply { id: 1, app: "Telegram".into(), summary: "Ann: are we still on for tonight?".into(), field: Default::default(), phone: None };
            st.reply.field.set("yes, at 8");
            crate::reply::SIZE
        }
        "power" => {
            st.modal = Some(Modal::Power);
            crate::power::SIZE
        }
        "emoji" => {
            st.modal = Some(Modal::Emoji);
            st.emoji.open();
            st.emoji.recent = vec!["🔥".into(), "✨".into(), "🚀".into(), "🐧".into(), "🦀".into()];
            crate::emoji::SIZE
        }
        "walls" => {
            st.modal = Some(Modal::Walls);
            crate::walls::mock(st);
            st.walls.grid.size()
        }
        "popup" => {
            if arg == "profile" {
                st.prof = crate::profile::Prof { present: true, active: "performance".into(), list: vec!["power-saver".into(), "balanced".into(), "performance".into()], degraded: String::new() };
                st.sys.bat = Some(crate::sys::Bat { pct: 47, charging: false, plugged: false, mins: Some(137), charge_limit: Some(80), health: Some(94) });
                st.bat_hist = crate::bathist::BatHistory::mock(crate::bathist::now_unix());
            }
            if arg == "net" || arg.starts_with("wifi") {
                mock_net(st, arg == "wifi");
                st.wifi_qr = (arg == "wifi-qr").then(|| ("home".into(), crate::qr::Qr::new(b"WIFI:T:WPA;S:home;P:correct horse battery;;")));
            }
            if arg == "bt" {
                mock_bt(st);
            }
            if arg == "privacy" {
                mock_privacy(st);
            }

            if let Some(v) = arg.strip_prefix("phone") {
                crate::phone::mock(st, v.trim_start_matches('-'));
            }
            if arg.starts_with("control") {
                mock_net(st, true);
                mock_bt(st);
                st.audio.volume = 0.62;
                st.audio.ready = true;
                st.bright = Some(0.4);
                st.set.dnd = true;
            }
            // яркость (#38): подсветка ноутбука и два монитора по DDC/CI; -none — ddcutil нет, подсветки нет
            if arg == "bright" || arg == "control-net" {
                st.bright = Some(0.7);
                st.ddc.why = crate::ddc::Why::Ok;
                st.ddc.mons = vec![
                    crate::ddc::Mon { bus: 4, out: "DP-2".into(), name: "KG241Y P3".into(), val: 0.55 },
                    crate::ddc::Mon { bus: 7, out: "HDMI-A-1".into(), name: "DELL U2415".into(), val: 0.8 },
                ];
            }
            if arg == "bright-none" {
                st.ddc.why = crate::ddc::Why::NoTool;
            }
            if arg == "sound" {
                mock_audio(st);
            }
            if arg.starts_with("media") || arg.starts_with("peek") || arg == "sound" || arg == "control-media" {
                // играет: эквалайзер виден; за миг снимка позиция не сдвинется (во всплывашке звука
                // плеер виден, только когда модуля media в баре нет: --defaults)
                let at = std::time::Instant::now();
                st.media = crate::media::MediaState { inst: "mpv".into(), player: "mpv".into(), status: "Playing".into(), artist: "Ash Field".into(), title: "Pixel Rain".into(), album: "Night Bus".into(), length: 245.0, pos: 83.0, at, played: Some(at), ..Default::default() };
                // второй плеер на паузе: в шапке всплывашки — переключатель «mpv 1/2» (#24)
                let other = crate::media::MediaState { inst: "spotify".into(), player: "spotify".into(), status: "Paused".into(), title: "Dust".into(), ..Default::default() };
                st.players = vec![st.media.clone(), other];
                st.viz = crate::spectrum::Spectrum::mock(2.1);
                st.scene = crate::scene::Scene::mock(mock_cover());
            }
            // виды всплывашки музыки (#13): без эквалайзера, с текстом (с метками, простым), коротко, текста нет
            if arg.starts_with("weather") {
                mock_weather(st, arg != "weather-none");
            }
            let arg = if arg.starts_with("weather") { "weather" } else { arg };
            if let Some(v) = arg.strip_prefix("media-") {
                // media-ring, media-flame… — вид визуализатора
                st.set.media_viz = if v == "flat" { "off" } else if crate::viz::STYLES.iter().any(|x| x.0 == v) { v } else { "bars" }.into();
                st.set.media_view = match v {
                    "plain" => "lyrics",
                    "none" => "both",
                    "both" | "lyrics" | "minimal" => v,
                    _ => "cover",
                }
                .into();
                let text = if v == "plain" { MOCK_LYRICS.lines().map(|l| l.get(10..).unwrap_or("")).collect::<Vec<_>>().join("\n") } else { MOCK_LYRICS.to_string() };
                let (lines, synced) = crate::lyrics::parse(if v == "none" { "" } else { &text });
                st.lyrics = crate::lyrics::Lyrics { key: crate::lyrics::key(&st.media), lines, synced, done: true, ..Default::default() };
            }
            // всплывашка по наведению: карточка, большая обложка, визуализатор
            if let Some(v) = arg.strip_prefix("peek") {
                st.set.music.hover_view = if v.is_empty() { "card" } else { v.trim_start_matches('-') }.into();
                mock_lyrics(st);
            }
            // страница панели управления (#39): Wi-Fi со стрелкой назад
            let page = arg == "control-net";
            let arg = if page { "net" } else if arg.starts_with("media") { "media" } else if arg.starts_with("control") { "control" } else if arg.starts_with("phone") { "phone" } else if arg.starts_with("bright") { "bright" } else { arg };
            let k = crate::popups::KINDS.iter().copied().chain(["peek"]).find(|k| *k == if arg.starts_with("peek") { "peek" } else { arg }).unwrap_or(if arg.starts_with("wifi") { "net" } else { "cal" });
            st.popup = Some(Popup { kind: k, at: (String::new(), 0, 0), back: page.then_some("control") });
            crate::popups::size(k, st)
        }
        "menu" => {
            let w = Widget::new(900, "graph");
            st.menu = Some(crate::menu::MenuState::new("", 0, 0, &crate::tf!("виджет: {}", "widget: {}", "widget: {}", crate::i18n::tr("график")), crate::widgets::widget_menu(&w)));
            crate::menu::size(st.menu.as_ref().unwrap(), &mut res.fonts)
        }
        "widget" => {
            st.set.widgets.retain(|w| w.id != 900);
            // погода и скрипт (#6): размер и «нет данных» — суффиксом (weather-s, script-none)
            let (k, var) = arg.split_once('-').unwrap_or((arg, ""));
            mock_weather(st, var != "none");
            if k == "bt" {
                mock_bt(st);
            }
            if k == "phone" {
                crate::phone::mock(st, if var == "buttons" { var } else { "" });
            }
            let mut w = Widget { on: true, ..Widget::new(900, k) };
            if matches!(var, "s" | "l") {
                w.size = var.into();
            }
            if crate::widgets::plays(k) {
                // widget:media-poster, scene-city — раскладка; media-poster+cubes — и обложка
                let (lay, art) = var.split_once('+').unwrap_or((var, ""));
                if crate::widgets::layouts(k).iter().any(|x| x.0 == lay) {
                    w.layout = lay.into();
                }
                w.cover = art.into();
                if k == "viz" {
                    w.style = if crate::viz::STYLES.iter().any(|x| x.0 == var) { var } else { "flame" }.into();
                }
                let at = std::time::Instant::now();
                st.media = crate::media::MediaState { inst: "mpv".into(), player: "mpv".into(), status: "Playing".into(), artist: "Ash Field".into(), title: "Pixel Rain".into(), album: "Night Bus".into(), length: 245.0, pos: 83.0, at, ..Default::default() };
                st.viz = crate::spectrum::Spectrum::mock(2.1);
                // -none — ни обложки, ни текста: сцену держат название и значок
                let (lines, synced) = crate::lyrics::parse(if var == "none" { "" } else { MOCK_LYRICS });
                st.lyrics = crate::lyrics::Lyrics { key: crate::lyrics::key(&st.media), lines, synced, done: true, ..Default::default() };
                st.scene = if var == "none" { Default::default() } else { crate::scene::Scene::mock(mock_cover()) };
            }
            // widget:clock-stack+Inter — вид циферблата и шрифт
            if let Some((face, font)) = var.split_once('+').filter(|_| k == "clock") {
                w.clock_style = face.into();
                w.clock_font = font.into();
            }
            if k == "script" {
                w.source = if var == "none" { String::new() } else { "btc".into() };
                st.plugins.shown.insert("x:btc".into(), crate::plugins::Plug { text: "BTC 68 420 $\n+2.4 % today\nhigh 69 010 $".into(), icon: "chart".into(), color: "ok".into(), click: String::new() });
            }
            let s = crate::widgets::size_of(&w);
            st.set.widgets.push(w);
            s
        }
        "notif" if arg != "shot" => {
            if st.notifs.history.is_empty() {
                st.notifs.history.push(mock_note());
                st.notifs.popups.push(1);
            }
            crate::notif::size(st, &mut res.fonts)
        }
        "notif" => {
            // превью скриншота: широкая, высокая и крошечная области
            st.notifs.history.clear();
            st.notifs.popups.clear();
            for (i, (w, h)) in [(1600u32, 300u32), (300, 1000), (40, 30)].into_iter().enumerate() {
                let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x * 255 / w) as u8, 40, (y * 255 / h) as u8, 255]));
                let mut n = mock_note();
                n.id = i as u32 + 1;
                n.app = "yami-screenshot".into();
                n.summary = "скриншот сохранён и скопирован".into();
                n.body = "~/Pictures/Screenshots/shot-1200.png".into();
                n.actions = vec![("default".into(), "открыть".into()), ("folder".into(), "в папке".into())];
                n.image = Some(std::rc::Rc::new(crate::icons::fit_in(img, crate::notif::IMG_W, crate::notif::IMG_H)));
                st.notifs.history.push(n);
                st.notifs.popups.push(i as u32 + 1);
            }
            crate::notif::size(st, &mut res.fonts)
        }
        "grid" => {
            // расстановка виджетов: сетка, горит вертикаль креста, панель сверху
            st.editing = true;
            st.snap_cross = (true, false);
            (1280, 720)
        }
        "osd" => {
            st.osd = Some((match arg { "curtain" => "curtain", "bright" => "bright", "layout" => "layout", _ => "volume" }, Instant::now()));
            st.bright = Some(0.65);
            if arg == "curtain" {
                st.curtain = Some(Default::default());
            }
            crate::notif::OSD
        }
        "curtain" if arg == "badge" => (crate::curtain::badge_w(&mut res.fonts), 34),
        "curtain" => {
            // то, что увидят зрители: кадр — обои, в стиле шторки (как с настоящим экраном)
            let mut c = crate::curtain::Curtain::default();
            if let Some(i) = crate::wall::prepare(&crate::wall::Job::new(&st.set, &st.t, 1280, 720, crate::wall::source(st))).0 {
                c.imgs.insert("shot".into(), std::rc::Rc::new(crate::curtain::cover_of(&i, &st.set.curtain_style, st.set.curtain_cell / 2).unwrap_or(i)));
            }
            st.curtain = Some(c);
            (1280, 720)
        }
        "lock" => {
            st.locked = true;
            if arg == "finger" {
                st.finger = crate::finger::mock();
            }
            (1280, 720)
        }
        // значки программ во всех видах и размерах: как есть, пиксельные, в тонах палитры
        "icons" => (16 + 96 + ICON_APPS.len() as i32 * 56, 16 + 10 * 56),
        "pxicons" => {
            let n = yami_px::gfx::ICONS7.len() as i32;
            let rows = (n + 9) / 10;
            (840, 28 + rows * 78)
        }
        "fx" => {
            st.set.wall_fx = arg.into();
            st.wall = crate::wall::prepare(&crate::wall::Job::new(&st.set, &st.t, 1280, 720, None)).0.map(std::rc::Rc::new);
            (1280, 720)
        }
        "desktop" => {
            st.set.desk_icons = true;
            if st.wall.is_none() {
                st.wall = crate::wall::prepare(&crate::wall::Job::new(&st.set, &st.t, 1280, 720, crate::wall::source(st))).0.map(std::rc::Rc::new);
            }
            mock_desktop(st, 1280, 720, arg);
            (1280, 720)
        }
        "titlebar" => (640, 120),
        "maskedit" => {
            if st.wall.is_none() {
                st.wall = crate::wall::prepare(&crate::wall::Job::new(&st.set, &st.t, 1280, 720, crate::wall::source(st))).0.map(std::rc::Rc::new);
            }
            mock_maskedit(st, 1280, 720);
            (1280, 720)
        }
        "shelf" => {
            // бар и полка вместе, как на мониторе; -left, -right, -bottom, -strip, -islands — какой бар
            let (what, bar) = arg.split_once('-').unwrap_or((arg, ""));
            match bar {
                "left" | "right" | "bottom" => st.set.bar_pos = bar.into(),
                "strip" => (st.set.bar_float, st.set.bar_islands, st.set.bar_split) = (false, false, false),
                "islands" => st.set.bar_islands = true,
                _ => {}
            }
            st.set.bar_width_pc = 100;
            // монитор на снимке маленький: в баре — столько, сколько на такой помещается
            st.set.bar_left = ["launcher", "sep", "workspaces"].map(str::to_string).to_vec();
            st.set.bar_center = ["clock"].map(str::to_string).to_vec();
            st.set.bar_right = ["net", "vol", "sep", "settings", "power"].map(str::to_string).to_vec();
            let size = if matches!(bar, "left" | "right") { (620, 600) } else { (980, 340) };
            let b = crate::bar::rect(&st.set, size);
            crate::shelf::mock(st, &mut res.fonts, what, Some(b), size);
            size
        }
        "dock" => {
            mock_dock(st, arg);
            crate::dock::size(st)
        }
        _ => (300, 200),
    };
    // -end: первый проход узнаёт высоту содержимого, второй рисует прокрученное до низа
    if kind == "settings" && arg.ends_with("-end") {
        let mut tmp = vec![0u32; (w * h) as usize];
        let mut ui = Ui { cv: Canvas::new(&mut tmp, w, h), f: &mut res.fonts, ic: &mut res.icons, t: st.t, zones: vec![], ptr: None, down: false, anim: false, blink: true, tr: crate::i18n::tr };
        crate::settings::draw(&mut ui, st, w, h);
        st.sscroll = ((st.sscroll_h.get() - crate::settings::view_h(st)).max(0), st.stab);
        // надписи первого прохода — не в проверку вёрстки
        let _ = yami_px::gfx::take_text();
    }
    let (pw, ph) = crate::gfx::phys(w, h, SCALE.load(std::sync::atomic::Ordering::Relaxed) as f64 / 120.0);
    let mut buf = vec![0u32; (pw * ph) as usize];
    {
        let mut ui = Ui {
            cv: Canvas::scaled(&mut buf, (w, h), (pw, ph)),
            f: &mut res.fonts,
            ic: &mut res.icons,
            t: st.t,
            zones: vec![],
            ptr: None,
            down: false,
            anim: false,
            blink: true,
            tr: crate::i18n::tr,
        };
        // подложка — «рабочий стол»: стекло панелей видно, но снимок непрозрачный
        if !CLEAR.load(std::sync::atomic::Ordering::Relaxed) {
            ui.cv.clear(if st.t.light { C::hex(0xc4bdb8) } else { C::hex(0x2a2626) });
        }
        let st = &*st;
        match kind {
            "bar" => {
                // боковой — столбец уже обоев: под ним просто стол, без кандзи обоев
                if !crate::bar::vert(&st.set) {
                    crate::wall::draw(&mut ui, st, "", w, h, 1.0);
                }
                yami_px::gfx::text_layer();
                if crate::bar::vert(&st.set) {
                    let (m, side, th) = crate::bar::geo(&st.set, h);
                    ui.cv.ox = if st.set.bar_pos == "right" { w - m - th } else { m };
                    ui.cv.oy = side;
                    crate::bar::draw(&mut ui, st, "", th, h - 2 * side);
                    crate::shelf::gap(&mut ui, st, "", th, h - 2 * side);
                } else {
                    let (top, side, sh) = crate::bar::geo(&st.set, w);
                    ui.cv.ox = side;
                    ui.cv.oy = top;
                    crate::bar::draw(&mut ui, st, "", w - 2 * side, sh);
                    crate::shelf::gap(&mut ui, st, "", w - 2 * side, sh);
                }
                ui.cv.ox = 0;
                ui.cv.oy = 0;
            }
            "shelf" => {
                yami_px::gfx::text_layer();
                let (b, v) = (crate::bar::rect(&st.set, (w, h)), crate::bar::vert(&st.set));
                let (_, side, th) = crate::bar::geo(&st.set, if v { h } else { w });
                let (bw, bh) = if v { (th, h - 2 * side) } else { (w - 2 * side, th) };
                (ui.cv.ox, ui.cv.oy) = (b.x, b.y);
                crate::bar::draw(&mut ui, st, "", bw, bh);
                crate::shelf::gap(&mut ui, st, "", bw, bh);
                yami_px::gfx::text_layer();
                (ui.cv.ox, ui.cv.oy) = st.liquid.as_ref().map_or((0, 0), |l| l.at);
                crate::shelf::draw(&mut ui, st);
                (ui.cv.ox, ui.cv.oy) = (0, 0);
            }
            "settings" | "welcome" => crate::settings::draw(&mut ui, st, w, h),
            "launcher" | "clipboard" => crate::launcher::draw(&mut ui, st, w, h),
            "emoji" => crate::emoji::draw(&mut ui, st, w, h),
            "reply" => crate::reply::draw(&mut ui, st, w, h),
            "power" => crate::power::draw(&mut ui, st, w, h),
            "walls" => crate::walls::draw(&mut ui, st, w, h),
            "popup" => crate::popups::draw(&mut ui, st, w, h),
            "menu" => crate::menu::draw(&mut ui, st, w, h),
            "widget" => crate::widgets::draw(&mut ui, st, 900, w, h),
            "grid" => {
                crate::wall::draw(&mut ui, st, "", w, h, 1.0);
                yami_px::gfx::text_layer();
                crate::widgets::draw_grid(&mut ui, st, w, h);
                ui.cv.ox = (w - crate::widgets::EDITBAR_W) / 2;
                ui.cv.oy = 40;
                crate::widgets::draw_editbar(&mut ui, st, crate::widgets::EDITBAR_W, 52);
                ui.cv.ox = 0;
                ui.cv.oy = 0;
            }
            "notif" => crate::notif::draw(&mut ui, st, w, h),
            "osd" => crate::notif::draw_osd(&mut ui, st, w, h),
            "lock" => crate::lock::draw(&mut ui, st, "", w, h, true),
            "curtain" if arg == "badge" => crate::curtain::draw_badge(&mut ui, w, h),
            "curtain" => crate::curtain::draw(&mut ui, st, "shot", w, h),
            "dock" => {
                if arg.contains("hover") || arg.contains("drag") {
                    let (along, deep) = if crate::dock::vertical(&st.set) { (h, w) } else { (w, h) };
                    let (a, d) = (along as f64 * 0.47, if matches!(st.set.dock_side.as_str(), "top" | "left") { 30.0 } else { deep as f64 - 30.0 });
                    ui.ptr = Some(if crate::dock::vertical(&st.set) { (d, a) } else { (a, d) });
                }
                let all = [crate::ui::Zone { r: R::new(0, 0, w, h), act: crate::ui::Act::DockBg, cur: crate::ui::Cur::Default }];
                crate::dock::draw(&mut ui, st, w, h, true, &all);
            }
            "desktop" => {
                crate::wall::draw(&mut ui, st, "", w, h, 1.0);
                yami_px::gfx::text_layer();
                crate::desktop::draw(&mut ui, st, "", w, h);
                // поле имени — своя поверхность: ставим её, где поставил бы шелл
                if let Some(r) = crate::desktop::name_rect(st, (w, h), ui.f.line(crate::font::PX)) {
                    yami_px::gfx::text_layer();
                    (ui.cv.ox, ui.cv.oy) = (r.x, r.y);
                    crate::desktop::draw_name(&mut ui, st, r.w);
                    (ui.cv.ox, ui.cv.oy) = (0, 0);
                }
            }
            "titlebar" => {
                // три состояния шапки: в фокусе, развёрнутое, не в фокусе
                ui.cv.ox = 12;
                ui.cv.oy = 12;
                crate::titles::draw(&mut ui, st, 1, 616, crate::titles::title_h(st));
                ui.cv.ox = 12;
                ui.cv.oy = 52;
                crate::titles::draw(&mut ui, st, 2, 616, crate::titles::title_h(st));
                ui.cv.ox = 0;
                ui.cv.oy = 0;
            }
            "fx" => {
                crate::wall::draw(&mut ui, st, "", w, h, 1.0);
                if arg == "wave" {
                    let (w, h) = ui.cv.phys_size();
                    crate::wave::sample(ui.cv.buf, w, h, &[R::new(0, 0, w, 32), R::new(w / 2 - 240, h - 64, 480, 64)], [st.t.red, st.t.ember, st.t.blood]);
                } else if arg == "fireworks" {
                    let mut s = crate::festive::Show::new(w, h);
                    (0..90).for_each(|_| s.step());
                    s.paint(&mut ui);
                } else if let Some(k) = crate::festive::kind(st) {
                    let mut f = crate::festive::Field::new(k, w, h, 3);
                    (0..3000).for_each(|_| f.step());
                    f.paint(&mut ui.cv, &st.t);
                }
            }
            "maskedit" => crate::maskedit::draw(&mut ui, st, w, h),
            "icons" => icons_grid(&mut ui, st, arg),
            "pxicons" => pxicons_grid(&mut ui),
            _ => {}
        }
    }
    if !DRY.load(std::sync::atomic::Ordering::Relaxed) {
        save_png(&buf, pw, ph, path)
    } else {
        true
    }
}

const ICON_APPS: &[&str] = &["librewolf", "firefox", "kitty", "org.telegram.desktop", "steam", "discord", "chromium", "spotify", "obs", "code", "gimp", "vlc", "yami-files", "yami-view", "yami-play", "no-such-app"];

/// сетка `shot icons`: ряды — вид (как есть, пиксельные в своих цветах и в окрасках) × размер
fn icons_grid(ui: &mut Ui, st: &State, set: &str) {
    use yami_px::pixel::{ramp, Edge, PixStyle};
    let t = ui.t;
    let own = PixStyle::new(t.icon_ramp());
    let tint = |tone: &str, mix: f32| PixStyle { ramp: ramp(&t, tone), tint: true, mix, ..own };
    let rows = [
        ("smooth", false, own, 48),
        ("pixel 48", true, own, 48),
        ("pixel 40", true, own, 40),
        ("pixel 24", true, own, 24),
        ("dark edge", true, PixStyle { edge: Edge::Dark, ..own }, 48),
        ("3 px", true, PixStyle { cell: 3, ..own }, 48),
        ("accent", true, tint("", 1.0), 48),
        ("half", true, tint("", 0.55), 48),
        ("duo", true, tint("duo", 1.0), 48),
        ("mono", true, tint("mono", 1.0), 48),
    ];
    let mut y = 16;
    for (style, pixel, pix, size) in rows {
        let mut ic = crate::icons::Icons::new(if set.is_empty() { &st.set.icon_theme } else { set });
        ic.set_pix(pix, pixel);
        ui.cv.text(ui.f, crate::font::PX, 16, y + 20, style, t.text_dim);
        for (i, a) in ICON_APPS.iter().enumerate() {
            if let Some(img) = ic.app(a, size) {
                ui.cv.image(&img, 112 + i as i32 * 56 + (48 - size) / 2, y + (48 - size) / 2, 1.0);
            }
        }
        y += 56;
    }
}

/// сетка всех канонических пиксельных значков 7×7 (cell=2 и cell=4) для визуальной проверки чёткости
fn pxicons_grid(ui: &mut Ui) {
    let t = ui.t;
    ui.cv.clear(t.bg);
    let cols = 10;
    let cw = 80;
    let ch = 78;
    for (i, name) in yami_px::gfx::icon7_names().enumerate() {
        let c = i as i32 % cols;
        let r = i as i32 / cols;
        let x = 20 + c * cw;
        let y = 18 + r * ch;
        let box_r = R::new(x, y, cw - 8, ch - 8);
        ui.cv.pxbox(box_r, &crate::gfx::BoxStyle::new(t.panel, t.border));
        // сверху 14×14 (cell=2 → 14px) и 28px (cell=4 → 28px)
        ui.cv.icon(name, x + 8, y + 10, 2, t.text);
        ui.cv.icon(name, x + 28, y + 6, 4, t.red);
        ui.cv.text_center(ui.f, crate::font::PX, R::new(x + 2, y + 46, cw - 12, 18), name, t.text_dim);
    }
}

fn mock_desktop(st: &mut State, w: i32, h: i32, arg: &str) {
    use crate::desktop::{DeskItem, ItemKind};
    st.desk = Default::default();
    let mk = |key: &str, label: &str, kind: ItemKind, mime: &str| DeskItem { key: key.into(), label: crate::i18n::tr(label).into(), path: format!("/home/you/Desktop/{key}").into(), kind, mtime: 0, size: 1200, mime: mime.into(), link: false };
    let app = |id: &str, trusted: bool| ItemKind::DesktopApp { exec: id.into(), icon: id.into(), terminal: false, url: String::new(), trusted };
    st.desk.items = vec![
        mk(crate::desktop::HOME, "дом", ItemKind::Home, ""),
        mk(crate::desktop::TRASH, "корзина", ItemKind::Trash, ""),
        mk("Projects", "Projects", ItemKind::Dir, "inode/directory"),
        mk("Music", "Music", ItemKind::Dir, "inode/directory"),
        mk("firefox.desktop", "Firefox", app("firefox", true), "application/x-desktop"),
        mk("setup.desktop", "setup", app("steam", false), "application/x-desktop"),
        mk("notes.md", "notes.md", ItemKind::File { icon: "file" }, "text/markdown"),
        mk("snow.png", "snow.png", ItemKind::File { icon: "image" }, "image/png"),
        mk("report.pdf", "A very long name of the yearly report.pdf", ItemKind::File { icon: "file" }, "application/pdf"),
        mk("backup.tar.gz", "backup.tar.gz", ItemKind::File { icon: "layers" }, "application/x-compressed-tar"),
    ];
    let px = (0..40 * 28).map(|i| if (i / 40) * 2 > 28 + (i % 40 - 20i32).abs() / 2 { st.t.text.0 } else { st.t.ember.0 } | 0xff00_0000).collect();
    st.desk.thumbs.insert("snow.png".into(), (0, Some(std::rc::Rc::new(crate::gfx::Img { w: 40, h: 28, px }))));
    st.desk.select_one("report.pdf");
    let g = crate::desktop::Grid::new(R::new(0, BAR_H, w, h - BAR_H), &st.set);
    (st.desk.size, st.desk.focus) = ((w, h), true);
    st.desk.placed = crate::desktop::compute_layout(&st.desk.items, &st.desk.pos, g, &st.set.desk_align, &[]);
    let keys: Vec<String> = ["Music", "firefox.desktop", "notes.md"].map(String::from).into();
    match arg {
        "band" => {
            st.desk.sel = keys.into_iter().collect();
            st.desk.band = Some(crate::desktop::Band { from: (24, 330), to: (330, 520), base: Default::default() });
        }
        "drag" => {
            st.desk.sel = keys.iter().cloned().collect();
            st.desk.drag = Some(crate::desktop::DeskDrag { grab: keys[1].clone(), keys, press: (60, 460), at: (420, 300), over: true, native: false });
        }
        "rename" => {
            let mut f = crate::ui::Field::default();
            f.set("notes.md");
            f.place(0, false);
            st.desk.renaming = Some(("notes.md".into(), f));
            // появление уже прошло
            st.desk.rename_w.set(Some((200.0, Instant::now() - std::time::Duration::from_secs(2))));
        }
        _ => {}
    }
}

fn mock_maskedit(st: &mut State, w: i32, h: i32) {
    let mw = 512;
    let mh = 288;
    let mut mask = vec![0u8; (mw * mh) as usize];
    for y in 0..mh {
        for x in 0..mw {
            let dx = (x - mw / 2) as f32 / 90.0;
            let dy = (y - mh * 6 / 10) as f32 / 110.0;
            let d = dx * dx + dy * dy;
            if d < 1.0 {
                mask[(y * mw + x) as usize] = 255;
            }
        }
    }
    let guide = vec![[40u8, 36, 38]; (mw * mh) as usize];
    let mut ed = crate::maskedit::MaskEdit {
        ow: w,
        oh: h,
        mw,
        mh,
        mask,
        guide,
        fg: crate::gfx::Img { w: mw, h: mh, px: vec![0; (mw * mh) as usize] },
        fg_dirty: true,
        tool: crate::maskedit::Tool::Lasso,
        brush: 26,
        snap_edge: true,
        feather: 2,
        view: 0,
        stroke: vec![],
        drawing: false,
        erasing: false,
        last_pt: None,
        clock_x: (w - 360) / 2,
        clock_y: 120,
        clock_w: 360,
        clock_h: 170,
        clock_drag: None,
        undo: vec![],
        back_settings: false,
    };
    ed.rebuild_fg();
    st.mask_ed = Some(ed);
    st.modal = Some(Modal::MaskEdit);
}

fn save_png(buf: &[u32], w: i32, h: i32, path: &Path) -> bool {
    let mut rgba = Vec::with_capacity(buf.len() * 4);
    for &p in buf {
        // холст — premultiplied ARGB; в PNG альфа прямая
        let a = p >> 24;
        let un = |c: u32| (c * 255).checked_div(a).unwrap_or(0).min(255) as u8;
        if CLEAR.load(std::sync::atomic::Ordering::Relaxed) {
            rgba.extend_from_slice(&[un((p >> 16) & 255), un((p >> 8) & 255), un(p & 255), a as u8]);
        } else {
            rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
        }
    }
    if let Err(e) = image::save_buffer(path, &rgba, w as u32, h as u32, image::ColorType::Rgba8) {
        eprintln!("shot: {}: {e}", path.display());
        return false;
    }
    true
}

fn mock_niri() -> Niri {
    let mut n = Niri::default();
    n.comp = crate::comp::running();
    for i in 1..=3u64 {
        n.ws.push(Ws { id: i, idx: i as u32, output: String::new(), active: i == 1, focused: i == 1, ..Default::default() });
    }
    for (id, app, title) in [(1u64, "kitty", "~/projects/yami"), (2, "firefox", "niri wiki — Firefox")] {
        n.wins.push(Win { id, app_id: app.into(), title: title.into(), ws: Some(1), focused: id == 1, ..Default::default() });
    }
    n.kb_names = vec!["English (US)".into()];
    n
}

/// звук образца: два выхода с разъёмами, два микрофона и два потока программ
fn mock_audio(st: &mut State) {
    use crate::audio::{AudioState, Dev, Port, Stream};
    let dev = |idx: u32, n: &str, d: &str| Dev { idx, name: n.into(), desc: d.into(), vol: 0.6, ..Default::default() };
    let port = |n: &str, d: &str| Port { name: n.into(), desc: d.into() };
    let card = Dev { ports: vec![port("analog-output-lineout", "Line Out"), port("analog-output-headphones", "Headphones")], port: "analog-output-lineout".into(), ..dev(1, "alsa_output.pci-0.stereo", "Built-in Audio Analog Stereo") };
    st.audio = AudioState {
        ready: true,
        volume: 0.62,
        sink: "alsa_output.pci-0.stereo".into(),
        sinks: vec![card, dev(2, "hdmi", "HDMI / DisplayPort")],
        source: "usb-mic".into(),
        sources: vec![dev(10, "built-in", "Built-in Audio Analog Stereo"), dev(11, "usb-mic", "USB Microphone")],
        mic: 0.8,
        cards: vec![crate::audio::Card { name: "alsa_card.pci-0".into(), desc: "Built-in Audio".into(), active: "hifi".into(), profiles: ["hifi", "pro-audio", "off"].map(|n| crate::audio::CardProfile { name: n.into(), desc: n.into() }).to_vec() }],
        streams: vec![
            Stream { idx: 1, sink: 1, app: "mpv".into(), title: "Pixel Rain".into(), icon: "mpv".into(), vol: 1.0, muted: false },
            Stream { idx: 2, sink: 2, app: "Firefox".into(), title: "YouTube".into(), icon: "firefox".into(), vol: 0.72, muted: false },
        ],
        ..Default::default()
    };
}

/// сети образца; ask — сеть попросила пароль (поле под ней, подсказка)
fn mock_net(st: &mut State, ask: bool) {
    use crate::net::{SavedConn, WifiNet};
    let net = |ssid: &str, signal: u8, sec: &str, active: bool, known: bool| WifiNet { ssid: ssid.into(), signal, secure: !sec.is_empty(), active, known, sec: sec.into(), uuid: if known { "u".into() } else { String::new() }, mgmt: if known { "wpa-psk".into() } else { String::new() } };
    st.net = crate::net::NetState { loaded: true, wifi_present: true, wifi_on: true, active: vec![("home".into(), "wi-fi".into(), "wlan0".into())], ..Default::default() };
    st.sys.online = !ask;
    st.sys.ip = if ask { String::new() } else { "192.168.1.42".into() };
    st.net.nets = vec![net("home", 82, "WPA2", !ask, true), net("cafe-guest", 64, "", false, false), net("neighbour 5G", 41, "WPA2 WPA3", false, false), net("office", 27, "WPA2 802.1X", false, false)];
    st.net.saved = vec![
        SavedConn { name: "home".into(), uuid: "u1".into(), kind: "wi-fi".into(), active: !ask, auto: true },
        SavedConn { name: "work-vpn".into(), uuid: "u2".into(), kind: "vpn".into(), active: false, auto: false },
        SavedConn { name: "Wired 1".into(), uuid: "u3".into(), kind: "кабель".into(), active: false, auto: true },
    ];
    if ask {
        st.net.active.clear();
        st.net.msg = "нужен пароль".into();
        st.wifi_target = "home".into();
        st.wifi_pass.text = "secret".into();
        st.wifi_pass.cur = 6;
        st.field_focus = Some("wifi");
    }
}

/// три программы в трее: значки — клетки в тонах темы, одна зовёт (NeedsAttention)
fn mock_tray(st: &mut State) {
    let t = st.t;
    for (i, (name, status)) in [("Telegram", "Active"), ("Steam", "NeedsAttention"), ("nm-applet", "Active")].into_iter().enumerate() {
        let c = [t.red, t.ok, t.text_dim][i];
        let px = (0..256).map(|k| { let (x, y) = (k % 16, k / 16); if (2..14).contains(&x) && (2..14).contains(&y) && (x + y + i) % 5 != 0 { c.0 | 0xff000000 } else { 0 } }).collect();
        let pixmap = Some(crate::gfx::Img { w: 16, h: 16, px });
        crate::dbus::apply(&mut st.tray, crate::dbus::TrayEv::Upsert(Box::new(crate::dbus::TrayUpsert { service: format!(":1.{i}"), bus: format!(":1.{i}"), path: "/StatusNotifierItem".into(), id: name.to_lowercase(), title: name.into(), status: status.into(), icon: String::new(), file: None, pixmap, menu: String::new(), is_menu: false })));
    }
}

fn mock_bt(st: &mut State) {
    use crate::net::BtDev;
    let dev = |n: &str, icon: &str, c: bool, p: bool, b: Option<u8>| BtDev { path: format!("/org/bluez/hci0/{n}"), name: n.into(), icon: icon.into(), connected: c, paired: p, trusted: p, battery: b };
    st.bt = crate::net::BtState { present: true, powered: true, adapter: "/org/bluez/hci0".into(), devices: vec![dev("headphones", "audio-headset", true, true, Some(80)), dev("keyboard", "input-keyboard", true, true, Some(12)), dev("mouse", "input-mouse", false, true, None), dev("speaker", "audio-card", false, false, None)], msg: "AuthenticationFailed".into(), busy: "/org/bluez/hci0/speaker".into(), ..Default::default() };
}

/// датчики образца, а не этой машины: снимки одинаковы везде и не выдают железо
fn mock_sys(s: &mut crate::sys::Sys) {
    let wave = |i: usize, k: f32, b: f32| (b + 0.18 * ((i as f32 * k).sin() + 0.5 * (i as f32 * k * 2.7).cos())).clamp(0.02, 0.98);
    for i in 0..120 {
        s.h_cpu.push(wave(i, 0.21, 0.32));
        s.h_mem.push(wave(i, 0.05, 0.41));
        s.h_temp.push(wave(i, 0.08, 0.48) * 100.0);
        s.h_gpu.push(wave(i, 0.13, 0.41) * 100.0);
        s.h_rx.push(wave(i, 0.37, 0.3) * 2.0e6);
        s.h_tx.push(wave(i, 0.29, 0.15) * 4.0e5);
    }
    (s.cpu, s.mem, s.mem_used, s.mem_total, s.swap, s.temp, s.gpu_temp, s.disk) = (0.32, 0.41, 6.6, 16.0, 0.0, 48.0, 41.0, 0.37);
    s.iface = "wlan0".into();
    s.bat = Some(crate::sys::Bat { pct: 73, charging: true, plugged: false, mins: Some(48), charge_limit: Some(80), health: Some(97) });
    s.ip = "192.0.2.10".into();
    (s.rx, s.tx) = (6.1e5, 1.2e5);
}

/// док для снимка: слова через «+» — край, форма, фон, метки, «hover», «drag», «many», «fill», «badge»
fn mock_dock(st: &mut State, arg: &str) {
    let clean = Settings::default();
    let s = &mut st.set;
    (s.dock_side, s.dock_shape, s.dock_bg, s.dock_marks, s.dock_label_style) = (clean.dock_side, clean.dock_shape, clean.dock_bg, clean.dock_marks, clean.dock_label_style);
    (s.dock_fill, s.dock_margin, s.dock_size) = (false, clean.dock_margin, clean.dock_size);
    s.dock_pins = ["org.kde.dolphin", "kitty", "firefox", "steam"].map(String::from).to_vec();
    for w in arg.split('+') {
        match w {
            "left" | "right" | "top" => s.dock_side = w.into(),
            "notch" | "steps" | "round" | "square" => s.dock_shape = w.into(),
            "solid" | "none" => s.dock_bg = w.into(),
            "dot" | "line" => s.dock_marks = w.into(),
            "plain" => s.dock_label_style = w.into(),
            "fill" => (s.dock_fill, s.dock_margin) = (true, 0),
            "many" => s.dock_size = 64,
            _ => {}
        }
    }
    st.dock.badges.clear();
    if arg.contains("badge") {
        let b = |count, progress| crate::dock::Badge { count, progress, ..Default::default() };
        st.dock.badges.insert("steam".into(), b(None, Some(0.6)));
        st.dock.badges.insert("firefox".into(), b(Some(12), None));
    }
    crate::dock::rebuild(st, if arg.contains("many") { 420 } else { 1160 });
    crate::dock::mock_pointer(st, arg.contains("hover"), arg.contains("drag"));
}

fn mock_apps() -> Vec<crate::icons::App> {
    [("kitty", "kitty", "Terminal emulator", "kitty"), ("firefox", "Firefox", "Web browser", "firefox"), ("org.kde.dolphin", "Dolphin", "File manager", "system-file-manager"), ("steam", "Steam", "Game library", "steam")]
        .into_iter()
        .map(|(id, name, generic, icon)| crate::icons::App {
            id: id.into(),
            name: name.into(),
            generic: generic.into(),
            comment: String::new(),
            keywords: String::new(),
            icon: icon.into(),
            exec: id.into(),
            terminal: false,
            wm_class: id.into(),
            ..Default::default()
        })
        .collect()
}

/// обложка для снимков сцены: закат над водой
/// обложка образца: закат над водой, 400×400 — видно, чёткая ли она
fn mock_cover() -> std::rc::Rc<crate::cover::Cover> {
    let img = image::RgbaImage::from_fn(400, 400, |x, y| {
        let (x, y) = (x as f32 / 12.5, y as f32 / 12.5);
        let far = (x - 16.0).dist(y - 14.0);
        // солнце с прорезями, под ним — дорожка на воде
        let sun = far < 7.5 && y < 19.0 && !(y > 13.0 && (y * 1.4).fract() < 0.12 + (y - 13.0) * 0.07);
        let glint = y >= 19.0 && (x - 16.0).abs() < 8.0 - (y - 19.0) * 0.4 + (y * 9.0).sin() && (y * 1.3).fract() < 0.45;
        let hill = y < 19.0 && y > 16.6 + (x * 0.7).sin() * 1.3 + (x * 1.9).sin() * 0.5;
        let star = y < 9.0 && crate::cover::hash((x * 6.0) as i32, (y * 6.0) as i32) > 0.992;
        let sky = y / 19.0;
        image::Rgba(if hill {
            [40, 22, 58, 255]
        } else if sun || glint {
            [255, (214.0 - y * 5.0) as u8, 92, 255]
        } else if star {
            [240, 230, 255, 255]
        } else if y < 19.0 {
            let halo = (1.0 - far / 17.0).max(0.0) * 60.0;
            [(70.0 + 130.0 * sky + halo * 0.9) as u8, (30.0 + 40.0 * sky + halo) as u8, (112.0 - 18.0 * sky) as u8, 255]
        } else {
            [44, 30, (110.0 - y) as u8, 255]
        })
    });
    crate::cover::Cover::new(crate::cover::from_rgba(img).expect("a square picture"))
}

fn mock_note() -> crate::notif::Note {
    crate::notif::Note {
        id: 1,
        app: "Steam".into(),
        icon: String::new(),
        summary: "Download complete".into(),
        body: "Cyberpunk 2077 is ready to play".into(),
        actions: vec![],
        critical: false,
        image: None,
        // уже показано целиком (не в начале появления)
        born: Instant::now() - std::time::Duration::from_secs(2),
        time: "12:00".into(),
        life: 7.0,
        left: 7.0,
    }
}

/// текст песни для снимков всплывашки музыки: метки вокруг позиции макета (83 с)
/// играет песня с обложкой, звук слышен
fn mock_song(st: &mut State) {
    let at = Instant::now();
    st.media = crate::media::MediaState { inst: "mpv".into(), player: "mpv".into(), status: "Playing".into(), artist: "Ash Field".into(), title: "Pixel Rain".into(), album: "Night Bus".into(), length: 245.0, pos: 83.0, at, played: Some(at), ..Default::default() };
    st.viz = crate::spectrum::Spectrum::mock(2.1);
    st.scene = crate::scene::Scene::mock(mock_cover());
}

fn mock_lyrics(st: &mut State) {
    let (lines, synced) = crate::lyrics::parse(MOCK_LYRICS);
    st.lyrics = crate::lyrics::Lyrics { key: crate::lyrics::key(&st.media), lines, synced, done: true, ..Default::default() };
}

const MOCK_LYRICS: &str = "[01:02.00]grey morning on the glass
[01:08.00]the street below is quiet
[01:14.00]i count the drops in eights and fours
[01:20.00]and every one lands on a whole pixel, never between two of them
[01:24.00]
[01:27.00]the kettle hums along — it’s “café” time
[01:33.00]a single line of amber
[01:39.00]stays lit across the dark
[01:45.00]rain, rain, pixel rain
[01:51.00]fall in squares again";

/// погода для снимков: Берлин, дождь, почасовой + пять дней; city = false — город не задан
fn mock_weather(st: &mut State, city: bool) {
    st.set.weather_city = if city { "Berlin".into() } else { String::new() };
    let at = crate::clock::unix_now() - 300;
    let day = |date: &str, code: i32, hi: f32, lo: f32, precip: u8| crate::weather::Day { date: date.into(), code, hi, lo, precip };
    let hour = |label: &str, temp: f32, code: i32, precip: u8, day: bool| crate::weather::Hour { label: label.into(), temp, code, precip, day };
    st.weather = crate::weather::Weather {
        key: crate::weather::key(&st.set),
        place: "Berlin".into(),
        temp: 7.4,
        feels: 4.1,
        hum: 81.0,
        wind: 14.0,
        pressure: 1012.0,
        precip: 65,
        code: 61,
        day: true,
        hours: vec![
            hour("12:00", 7.4, 61, 65, true),
            hour("15:00", 8.5, 61, 50, true),
            hour("18:00", 6.9, 3, 25, true),
            hour("21:00", 5.2, 2, 10, false),
            hour("00:00", 4.4, 2, 5, false),
            hour("03:00", 3.8, 3, 15, false),
        ],
        days: vec![
            day("2026-11-06", 61, 9.0, 4.0, 65),
            day("2026-11-07", 3, 8.0, 3.0, 20),
            day("2026-11-08", 2, 11.0, 2.0, 10),
            day("2026-11-09", 0, 12.0, -1.0, 0),
            day("2026-11-10", 73, 2.0, -3.0, 80),
        ],
        at,
        ..Default::default()
    };
}


/// образец индикатора приватности: браузер пишет микрофон, OBS держит камеру и показывает экран,
/// вторая трансляция (окно) на паузе
fn mock_privacy(st: &mut State) {
    use crate::niri::Cast;
    st.mic = vec!["Firefox".into()];
    st.camera = vec!["obs".into()];
    st.audio.ready = true;
    st.niri.cast_only = true;
    st.niri.wins.push(Win { id: 77, app_id: "kitty".into(), title: "~/src/yami".into(), ws: Some(1), ..Default::default() });
    st.niri.casts = vec![
        Cast { stream: 1, session: 1, pipewire: true, active: true, output: "DP-2".into(), pw_node: Some(90), who: "OBS Studio".into(), ..Default::default() },
        Cast { stream: 2, session: 2, pipewire: true, active: false, window: Some(77), ..Default::default() },
    ];
}
