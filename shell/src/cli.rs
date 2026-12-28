// Командная строка для тех, кто любит конфиги: yami-shell config …, yami-shell binds ….
// Работающий шелл замечает правку файла сам (перечитывает по времени изменения).

use crate::config::{settings_path, Settings};
use serde_json::Value;

const HELP: &str = "yami-shell config [list | get KEY | set KEY VALUE | reset [KEY] | check | path | files | split | merge]
  list            every key with its value; * marks a value changed from the default
  get KEY         one value as JSON
  set KEY VALUE   VALUE is JSON (true, 12, [\"a\"], {…}) or else a plain string
  reset [KEY]     back to the default: one key, or the whole file (a .bak copy is kept)
  check           keys with a bad value (ignored, default used) and unknown keys
  path            where the file is
  files           list shell.json and all modular ~/.config/yami/conf.d/*.json overrides
  split           export settings into clean modular files under ~/.config/yami/conf.d/
  merge           merge ~/.config/yami/conf.d/*.json back into shell.json
  kdl [yami]      what the shell writes to ~/.config/yami/niri/rules.kdl (yami: as for yami-niri)
  lite-auto       lite mode on when this machine is weak or virtual and the file has no `lite` yet
  hw-auto         omit bar/control modules for absent hardware (Wi-Fi, BT, battery, backlight, fingerprint) when unset
  seed K=V …      (the installer) set keys in the file as they are: true/false or a string; look=\"78 0 100 50\"
  restyle \"LIST\" C  (the installer) what to restyle: themeApps = LIST, cursor = yami or system
  portals         write portal configs (niri, Hyprland, sway) for installed modules
Keys are camelCase, as in ~/.config/yami/shell.json (comments & conf.d/*.json supported). Reference: docs/CONFIG.md.

yami-shell binds [list | print | write]
  list            every keybinding: id, keys, what it does
  print           the niri binds block the shell writes
  write           write ~/.config/yami/niri/binds.kdl now (the shell does it on start)
Change one: yami-shell config set binds '{\"terminal\": \"Mod+Return\"}' (\"\" turns it off).";

pub fn file_json() -> serde_json::Map<String, Value> {
    let mut map = crate::config::read_json_obj(&settings_path()).unwrap_or_default();
    for f in crate::config::conf_files(&crate::config::conf_dir()) {
        if let Some(o) = crate::config::read_json_obj(&f) {
            map.extend(o);
        }
    }
    map
}

fn defaults() -> serde_json::Map<String, Value> {
    serde_json::to_value(Settings::default()).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// f32 настроек через Value выглядят как 1.2000000476837158: показываем как 1.2
fn tidy(v: &Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => n.as_f64().and_then(|x| format!("{}", x as f32).parse::<f64>().ok()).and_then(serde_json::Number::from_f64).map(Value::Number).unwrap_or(v.clone()),
        Value::Array(a) => Value::Array(a.iter().map(tidy).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), tidy(x))).collect()),
        _ => v.clone(),
    }
}

fn save(s: &Settings) -> bool {
    crate::config::save_preserving_unknown(s).is_ok()
}

/// предупредить, если ключ перекрыт файлом в conf.d/ (правки в shell.json не перекроют conf.d)
fn warn_if_in_conf_d(key: &str) {
    for f in crate::config::conf_files(&crate::config::conf_dir()) {
        if crate::config::read_json_obj(&f).is_some_and(|m| m.contains_key(key)) {
            eprintln!("note: `{key}` is also set in {} (conf.d overrides shell.json)", f.display());
        }
    }
}

/// разложить настройки по чистым тематическим файлам в ~/.config/yami/conf.d/
fn split_conf() -> i32 {
    let s = Settings::load();
    let cur = serde_json::to_value(&s).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let dir = crate::config::conf_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        eprintln!("cannot create {}", dir.display());
        return 1;
    }
    type SplitGroup = (&'static str, &'static str, fn(&str) -> bool);
    let groups: &[SplitGroup] = &[
        ("10-appearance.json", "// yami: palette, theme, fonts, wallpaper, animations\n", |k| {
            matches!(k, "palette" | "accent" | "tint" | "light" | "preset" | "corners" | "radius" | "shadow" | "colors" | "glass" | "lift" | "inner" | "dim" | "blurShell" | "blurTerm" | "animations" | "animSpeed" | "reveal" | "revealGrain" | "animClose" | "themeWave" | "anims" | "scanlines" | "lite" | "cursor" | "cursorSize" | "settingsW" | "settingsH" | "launcherW" | "launcherRows")
                || k.starts_with("icon")
                || k.starts_with("wall")
                || k.starts_with("font")
                || k.starts_with("style")
        }),
        ("20-bar.json", "// yami: bar layout, modules, clock, tray, workspaces, control center\n", |k| {
            k.starts_with("bar")
                || k.starts_with("clock")
                || k.starts_with("tray")
                || k.starts_with("ws")
                || k.starts_with("privacy")
                || k.starts_with("media")
                || k.starts_with("lyrics")
                || k == "music"
                || k.starts_with("control")
                || matches!(k, "cpuStyle" | "tempStyle" | "taskWidth" | "batHideFull" | "volBoost")
        }),
        ("30-dock-widgets.json", "// yami: dock and desktop widgets\n", |k| {
            k.starts_with("dock") || k.starts_with("widget")
        }),
        ("40-windows-input.json", "// yami: windows, touchpad, mouse, keyboard and binds\n", |k| {
            k.starts_with("win")
                || k.starts_with("float")
                || k.starts_with("touchpad")
                || k.starts_with("pointer")
                || k.starts_with("kb")
                || matches!(k, "stacking" | "titlebars" | "focusFollowsMouse" | "edgeScroll" | "castHide" | "solidApps" | "swayLook" | "binds" | "customBinds" | "autoRotate")
        }),
        ("50-system.json", "// yami: idle, lock, fingerprint, night light, notifications, weather, games, updates\n", |k| {
            k.starts_with("lock")
                || k.starts_with("screenOff")
                || k.starts_with("finger")
                || k.starts_with("osd")
                || k.starts_with("notif")
                || k.starts_with("shelf")
                || k.starts_with("night")
                || k.starts_with("weather")
                || k.starts_with("game")
                || k.starts_with("greet")
                || k.starts_with("backup")
                || k.starts_with("update")
                || matches!(k, "lang" | "sessionRestore" | "btReconnect" | "curtainStyle" | "curtainCell" | "audioNames")
        }),
        ("60-integrations.json", "// yami: external app restyling, compositor includes and portals\n", |k| {
            k.starts_with("niri")
                || k.starts_with("theme")
                || k.starts_with("agent")
                || k.starts_with("portal")
                || matches!(k, "managePortals" | "kittyPixel" | "fetchFull" | "fetchSpin" | "browserMenus" | "browserFont")
        }),
    ];
    let mut assigned = std::collections::HashSet::new();
    for (file, header, pred) in groups {
        let mut obj = serde_json::Map::new();
        for (k, v) in &cur {
            if pred(k) && assigned.insert(k.clone()) {
                obj.insert(k.clone(), tidy(v));
            }
        }
        let body = format!("{header}{}\n", serde_json::to_string_pretty(&Value::Object(obj)).unwrap_or_default());
        if crate::config::write_atomic(&dir.join(file), &body).is_err() {
            eprintln!("cannot write {}", dir.join(file).display());
            return 1;
        }
    }
    // остаток (если появятся новые ключи) — в 90-other.json
    let rest: serde_json::Map<String, Value> = cur.into_iter().filter(|(k, _)| !assigned.contains(k)).map(|(k, v)| (k, tidy(&v))).collect();
    if !rest.is_empty() {
        let body = format!("// yami: additional settings\n{}\n", serde_json::to_string_pretty(&Value::Object(rest)).unwrap_or_default());
        let _ = crate::config::write_atomic(&dir.join("90-other.json"), &body);
    }
    println!("split into {} ({} files)", dir.display(), crate::config::conf_files(&dir).len());
    0
}

fn merge_conf() -> i32 {
    let (raw, errs) = crate::config::load_raw_layers();
    if !errs.is_empty() {
        for (p, e) in &errs {
            eprintln!("syntax error in {}: {e}", p.display());
        }
        eprintln!("refusing to merge/remove conf.d files while syntax errors exist");
        return 1;
    }
    let files = crate::config::conf_files(&crate::config::conf_dir());
    let n = files.len();
    let body = serde_json::to_string_pretty(&Value::Object(raw)).unwrap_or_default() + "\n";
    if crate::config::write_atomic(&settings_path(), &body).is_err() {
        eprintln!("cannot write {}", settings_path().display());
        return 1;
    }
    Settings::save_last_good(&body);
    for f in files {
        let _ = std::fs::remove_file(f);
    }
    println!("merged {n} conf.d file(s) into {}", settings_path().display());
    0
}

/// файл настроек как есть, без подстановки значений по умолчанию (установщик пишет только своё)
fn write_raw(d: serde_json::Map<String, Value>) -> bool {
    crate::config::write_atomic(&settings_path(), &(serde_json::to_string_pretty(&Value::Object(d)).unwrap_or_default() + "\n")).is_ok()
}

/// установщик: ключи разом. Значение — true, false или строка; look — четыре числа панелей в процентах
fn seed(pairs: &[&str]) -> i32 {
    let mut d = crate::config::read_json_obj(&settings_path()).unwrap_or_default();
    for p in pairs {
        let Some((k, v)) = p.split_once('=') else { continue };
        if k == "look" {
            for (name, n) in ["glass", "lift", "inner", "dim"].iter().zip(v.split_whitespace()) {
                if let Ok(n) = n.parse::<f64>() {
                    d.insert(name.to_string(), serde_json::json!(n / 100.0));
                }
            }
            continue;
        }
        let val = match v {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => Value::String(v.to_string()),
        };
        d.insert(k.to_string(), val);
    }
    i32::from(!write_raw(d))
}

/// установщик: что перекрашивать. Пиксельный курсор включён — размер и вид, уже заданные, остаются
fn restyle(list: &str, cursor: &str) -> i32 {
    let mut d = crate::config::read_json_obj(&settings_path()).unwrap_or_default();
    let before = d.clone();
    d.insert("themeApps".into(), list.split_whitespace().map(Value::from).collect::<Vec<_>>().into());
    d.remove("appThemes");
    if cursor == "system" {
        d.insert("cursor".into(), "system".into());
    } else if matches!(d.get("cursor").and_then(|v| v.as_str()), None | Some("system")) {
        d.insert("cursor".into(), "yami".into());
    }
    if d == before && settings_path().exists() {
        return 0;
    }
    i32::from(!write_raw(d))
}

pub fn config(args: &[String]) -> i32 {
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    match a.as_slice() {
        ["path"] => println!("{}", settings_path().display()),
        ["files"] => {
            println!("{}", settings_path().display());
            for f in crate::config::conf_files(&crate::config::conf_dir()) {
                println!("{}", f.display());
            }
        }
        ["split"] => return split_conf(),
        ["merge"] => return merge_conf(),
        ["seed", rest @ ..] => return seed(rest),
        ["restyle", list, cursor] => return restyle(list, cursor),
        ["portals"] => {
            crate::portals::write(&Settings::load());
        }
        [] | ["list"] => {
            let cur = serde_json::to_value(Settings::load()).unwrap_or_default();
            let def = defaults();
            println!("# {}", settings_path().display());
            for (k, d) in &def {
                let v = &cur[k];
                println!("{}{k} = {}", if v != d { "* " } else { "  " }, serde_json::to_string(&tidy(v)).unwrap_or_default());
            }
        }
        ["get", k] => {
            let cur = serde_json::to_value(Settings::load()).unwrap_or_default();
            match cur.get(*k) {
                Some(v) => println!("{}", serde_json::to_string_pretty(&tidy(v)).unwrap_or_default()),
                None => {
                    eprintln!("no such key: {k} (yami-shell config list)");
                    return 2;
                }
            }
        }
        ["set", k, v] => {
            if !defaults().contains_key(*k) {
                eprintln!("no such key: {k} (yami-shell config list)");
                return 2;
            }
            let val: Value = serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.to_string()));
            let mut cur = serde_json::to_value(Settings::load()).unwrap_or_default();
            cur[*k] = val;
            // свой акцент при палитре из обоев (#33): обои его перекрасили бы — режим снимается
            if *k == "accent" && cur["wallAccent"] == Value::Bool(true) {
                cur["wallAccent"] = Value::Bool(false);
                eprintln!("wallAccent turned off: an accent of your own replaces the palette from the wallpaper");
            }
            match serde_json::from_value::<Settings>(cur) {
                Ok(mut s) => {
                    s.sanitize();
                    if !save(&s) {
                        eprintln!("cannot write {}", settings_path().display());
                        return 1;
                    }
                    warn_if_in_conf_d(k);
                }
                Err(e) => {
                    eprintln!("bad value for {k}: {e}");
                    return 2;
                }
            }
        }
        ["reset"] => {
            let p = settings_path();
            let _ = std::fs::copy(&p, p.with_extension("json.bak"));
            if !save(&Settings::default()) {
                return 1;
            }
            println!("defaults written; the old file is {}", p.with_extension("json.bak").display());
        }
        ["reset", k] => {
            let def = defaults();
            let Some(d) = def.get(*k) else {
                eprintln!("no such key: {k}");
                return 2;
            };
            let mut cur = serde_json::to_value(Settings::load()).unwrap_or_default();
            cur[*k] = d.clone();
            if !serde_json::from_value::<Settings>(cur).map(|mut s| { s.sanitize(); save(&s) }).unwrap_or(false) {
                return 1;
            }
            warn_if_in_conf_d(k);
        }
        ["kdl"] | ["kdl", _] => {
            // что шелл пишет в ~/.config/yami/niri/rules.kdl; `kdl yami` — как для yami-niri
            let lvl = if a.get(1) == Some(&"yami") { u32::MAX } else { crate::niri::config_level(crate::niri::fork_level()) };
            print!("{}", Settings::load().fx_kdl(lvl, false));
        }
        // установщик, чистая установка: слабая или виртуальная машина — сразу лёгкий режим;
        // ключ уже есть в файле (выбор человека) — не трогаем
        ["lite-auto"] => {
            if file_json().contains_key("lite") {
                return 0;
            }
            let Some(why) = crate::lite::reason() else { return 0 };
            let mut s = Settings::load();
            s.lite = true;
            if !save(&s) {
                return 1;
            }
            println!("lite mode on: {why}");
        }
        // установщик, чистая установка: убрать из начального бара и центра управления отсутствующее железо
        // (Wi-Fi, Bluetooth, батарея, подсветка, отпечаток); заданные пользователем ключи не трогаем
        ["hw-auto"] => {
            let eff = file_json();
            let mut d = crate::config::read_json_obj(&settings_path()).unwrap_or_default();
            let hw = crate::hw::Hw::probe();
            let def = Settings::default();
            let mut changed = Vec::new();
            if !eff.contains_key("barRight") {
                let has_ddc = crate::proc::have("ddcutil");
                let bar = crate::hw::filter_bar_right(def.bar_right.clone(), &hw, has_ddc);
                if bar != def.bar_right {
                    d.insert("barRight".into(), serde_json::json!(bar));
                    changed.push("barRight");
                }
            }
            if !eff.contains_key("controlTiles") {
                let tiles = crate::hw::filter_control_tiles(def.control_tiles.clone(), &hw);
                if tiles != def.control_tiles {
                    d.insert("controlTiles".into(), serde_json::json!(tiles));
                    changed.push("controlTiles");
                }
            }
            if !eff.contains_key("fingerLock") && !hw.fingerprint {
                d.insert("fingerLock".into(), Value::Bool(false));
                changed.push("fingerLock");
            }
            if !eff.contains_key("btReconnect") && !hw.bt {
                d.insert("btReconnect".into(), Value::Bool(false));
                changed.push("btReconnect");
            }
            if !changed.is_empty() {
                if !write_raw(d) {
                    return 1;
                }
                println!("hardware defaults applied: {}", changed.join(", "));
            }
        }
        ["check"] => {
            let (raw, errs) = crate::config::load_raw_layers();
            for (p, e) in &errs {
                println!("syntax error in {}: {e}", p.display());
            }
            let (bad, unknown) = Settings::problems(&raw);
            for k in &bad {
                println!("bad value, default used: {k}");
            }
            for k in &unknown {
                println!("unknown key, ignored: {k}");
            }
            if errs.is_empty() && bad.is_empty() && unknown.is_empty() {
                println!("ok");
            } else {
                return 1;
            }
        }
        _ => {
            println!("{HELP}");
            return 2;
        }
    }
    0
}

pub fn binds(args: &[String]) -> i32 {
    let s = Settings::load();
    crate::i18n::set(&s.lang);
    match args.first().map(|x| x.as_str()) {
        Some("list") => {
            for b in crate::keys::BINDS {
                let k = crate::keys::key_of(&s, b);
                println!("{:<16} {:<28} {}", b.id, if k.is_empty() { "-" } else { &k }, crate::keys::title_of(b));
            }
            for c in &s.custom_binds {
                println!("{:<16} {:<28} {}", "custom", c.key, c.cmd);
            }
        }
        Some("print") => print!("{}", crate::keys::kdl(&s, false)),
        None | Some("write") => {
                    crate::keys::write(&s, false);
                }
        _ => {
            println!("{HELP}");
            return 2;
        }
    }
    0
}
