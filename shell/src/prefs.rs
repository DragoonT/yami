// Применение настроек: любое изменение (панель, правка shell.json руками, CLI) пересобирает
// тему и шрифты, переписывает то, что читают niri и другие программы, перезапускает процессы шелла.

use crate::app::*;
use crate::config::{self, Settings};
use crate::font::Fonts;

/// сериализованный запуск recolor: пока один процесс работает, повторные запросы схлопываются в один хвост
fn spawn_recolor_serialized(p: std::path::PathBuf, tx: calloop::channel::Sender<Msg>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static PENDING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        PENDING.store(true, Ordering::Release);
        return;
    }
    std::thread::spawn(move || {
        // волне темы нужен прежний экран: программы перекрашиваются после снимка
        crate::wave::settle();
        loop {
            PENDING.store(false, Ordering::Release);
            crate::proc::recolor_run(&[p.as_os_str()]);
            let _ = tx.send(Msg::Theme);
            if !PENDING.swap(false, Ordering::AcqRel) {
                RUNNING.store(false, Ordering::Release);
                if PENDING.load(Ordering::Acquire) && !RUNNING.swap(true, Ordering::AcqRel) {
                    continue;
                }
                break;
            }
        }
    });
}

/// пустая папка шаблонов получает пример (выключенный: без строки yami-output он не пишется)
pub fn templates_example(d: &std::path::Path) {
    let _ = std::fs::create_dir_all(d);
    let empty = std::fs::read_dir(d).map(|mut r| r.next().is_none()).unwrap_or(false);
    if empty {
        let ex = "# yami template example: copy this file, put your app's colour config below and add the line\n# «yami-output: ~/.config/APP/colors» (where to write) and, if the app can reload,\n# «yami-reload: USR1 APP». Colours: {{accent}} {{deep}} {{bright}} {{bg}} {{panel}} {{surface}}\n# {{border}} {{text}} {{textDim}} {{textFaint}} {{foreground}} {{background}} {{cursor}} {{color0}}…{{color15}};\n# {{accent.strip}} — without «#», {{accent.rgb}} — «r, g, b». Files ending in .md are skipped.\n";
        let _ = std::fs::write(d.join("example.md"), ex);
    }
}

/// общий вид для модулей. Тот же текст не перезаписывается: модули не перечитывают его зря
pub fn write_style(s: &Settings) {
    let mut v = s.style_value();
    if let Some(o) = v.as_object_mut() {
        o.insert("_".into(), "written by yami-shell (settings → look); what one module does differently goes to style.<module>.json".into());
    }
    let t = serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
    let _ = config::write_atomic(&config::config_dir().join("yami/style.json"), &t);
}

/// что изменилось в настройках — в журнал. Значение пишется, когда в нём не может быть личного:
/// да/нет, числа и ключи вида; у остального (город, команды, папки) — только имя
fn changed_keys(old: &str, new: &str) -> String {
    use serde_json::Value;
    let parse = |s: &str| serde_json::from_str::<serde_json::Map<String, Value>>(&config::strip_jsonc(s)).unwrap_or_default();
    let (a, b) = (parse(old), parse(new));
    let plain = |k: &str, v: Option<&Value>| match v {
        None => Some("—".to_string()),
        Some(v @ (Value::Bool(_) | Value::Number(_))) => Some(v.to_string()),
        Some(Value::String(s)) if crate::bundle::is_look(k) && s.chars().count() <= 40 => Some(if s.is_empty() { "—".into() } else { s.clone() }),
        _ => None,
    };
    let word = |k: &String| match (plain(k, a.get(k)), plain(k, b.get(k))) {
        (Some(x), Some(y)) if x != y => format!("{k} {x} → {y}"),
        _ => k.clone(),
    };
    let changed = b.iter().filter(|(k, v)| a.get(*k) != Some(v)).map(|(k, _)| k);
    let gone = a.keys().filter(|k| !b.contains_key(*k));
    changed.chain(gone).map(word).collect::<Vec<_>>().join(", ")
}

impl App {
    // ── настройки ───────────────────────────────────────────────────────────
    pub fn settings_changed(&mut self) {
        let s = &self.st.set;
        crate::i18n::set(&s.lang);
        if s.font_family() != self.res.font {
            self.res.font = s.font_family();
            self.res.fonts = Fonts::with(&self.res.font);
        }
        // тот же разбор, что у модулей: шелл и модули не могут разойтись во внешности
        self.st.t = yami_px::look::Look::from_json(&s.style_value(), Some(s.light)).theme;
        // уход карточек уведомлений (настройки → анимации)
        self.st.notifs.leave_s = crate::notif::leave_s(s);
        // набор значков сменился (или «авто» и в системе теперь другой) — собрать заново
        let iset = crate::app::icon_set(&s.icon_theme);
        if iset != self.res.iset {
            self.res.icons = crate::icons::Icons::new(&iset);
            self.res.iset = iset;
        }
        self.res.icons.set_pix(s.pix(&self.st.t), s.icon_pixel);
        self.sync_bar_outputs();
        self.sync_desktop();
        self.dials_prune();
        self.music_changed();
        self.sync_widgets();
        self.sync_dock();
        self.sync_bar();
        // лаунчер открыт: закрепили, спрятали, сменили сетку — список сразу по-новому
        if self.st.modal == Some(crate::app::Modal::Launcher) {
            let w = self.st.launcher.wide;
            self.st.launcher.relook(&self.st.set, w);
            self.lrefresh();
        }
        self.dirty_all();
        // во время перетаскивания ползунка не делаем тяжёлые fsync / hyprctl reload / recolor на каждый кадр —
        // отложим их до отпускания кнопки мыши
        if self.press.is_some() {
            self.prefs_pending = true;
            return;
        }
        self.flush_prefs_side_effects();
    }

    /// применить дисковые и системные побочные эффекты настроек (конфиги, recolor, обои, службы)
    pub(crate) fn flush_prefs_side_effects(&mut self) {
        self.prefs_pending = false;
        crate::prefs::write_style(&self.st.set);
        self.write_palette();
        self.write_fx();
        // цвета и отступы окон, которые идут композитору сразу, без файла
        self.sync_hypr_borders();
        self.sync_titles();
        self.side_sync();
        self.portals_sync();
        self.sync_wall();
        self.fx_sync();
        crate::keys::write(&self.st.set, self.st.niri.overview);
        crate::login::publish(&self.st.set);
        self.setup_idle();
        self.sync_gyro();
    }

    fn write_settings_file(&mut self) -> bool {
        let j = self.st.set.to_json();
        if j != self.set_saved {
            let saved = match config::save_preserving_unknown(&self.st.set) {
                Ok(s) => s,
                Err(e) => {
                    log_error!("settings not saved: {e}");
                    return false;
                }
            };
            log_info!("settings: {}", changed_keys(&self.set_saved, &saved));
            self.set_saved = saved;
            self.set_mtime = config::conf_stamp();
        }
        self.set_seen = self.st.set.clone();
        true
    }

    /// записать настройки сейчас (перед перезапуском), даже посреди перетаскивания
    pub fn save_now(&mut self) {
        self.write_settings_file();
    }

    pub(crate) fn save_settings_if_changed(&mut self) {
        if self.press.is_some() {
            return;
        }
        if self.prefs_pending {
            self.flush_prefs_side_effects();
        }
        if self.st.set == self.set_seen {
            return;
        }
        self.write_settings_file();
    }

    pub(crate) fn check_settings_file(&mut self) {
        let m = config::conf_stamp();
        if m != self.set_mtime {
            self.set_mtime = m;
            // синтаксическая ошибка при правке руками — оставляем текущие настройки, не затираем дефолтами
            let Some(s) = Settings::try_load() else { return };
            if s != self.st.set {
                // правка извне (своя тема, yami config set, руками): шрифты и курсор программ
                // recolor перекрашивает сам только со сменой палитры — их входы сверяем отдельно
                let fonts = |s: &Settings| (s.font_ui.clone(), s.font_mono.clone(), s.font_pt, s.font_mono_pt, s.font_size, s.browser_font, s.browser_menus);
                let cursor = |s: &Settings| (s.cursor.clone(), s.cursor_size);
                let kitty = |s: &Settings| (s.theme_enabled("kitty"), s.kitty_pixel);
                let fetch = |s: &Settings| (s.theme_enabled("fastfetch"), s.fetch_full, s.fetch_spin);
                let (kitty0, fetch0) = (kitty(&self.st.set), fetch(&self.st.set));
                let (f0, c0, pal0) = (fonts(&self.st.set), cursor(&self.st.set), self.palette_written.clone());
                self.st.set = s;
                self.set_saved = self.st.set.to_json();
                self.set_seen = self.st.set.clone();
                self.settings_changed();
                // новая палитра — recolor уже идёт целиком (шрифты и курсор в нём)
                if self.palette_written == pal0 {
                    if fonts(&self.st.set) != f0 {
                        self.apply_fonts();
                    }
                    if cursor(&self.st.set) != c0 {
                        self.apply_cursor();
                    }
                }
                if kitty(&self.st.set) != kitty0 {
                    self.terminal_recolor("kitty");
                }
                if fetch(&self.st.set) != fetch0 {
                    self.terminal_recolor("fastfetch");
                }
            }
        }
    }

    /// палитра для остальных программ; yami-shell recolor перекрашивает их и рисует обои
    /// (сериализовано: быстрая смена палитры не запускает два конкурирующих recolor)
    pub fn write_palette(&mut self) {
        let j = self.st.t.palette_json();
        if j == self.palette_written {
            return;
        }
        self.palette_written = j.clone();
        let p = config::state_dir().join("palette.json");
        let changed = std::fs::read_to_string(&p).map(|t| t != j).unwrap_or(true);
        let _ = config::write_atomic(&p, &j);
        if changed {
            self.wave_begin(true);
        }
        if changed || !config::state_dir().join("wallpaper.png").exists() {
            spawn_recolor_serialized(p, self.tx.clone());
        }
        self.sync_hypr_borders();
    }

    /// живые цвета рамок Hyprland через IPC (без правки пользовательских конфигов)
    pub fn sync_hypr_borders(&self) {
        crate::hypr_borders::set_borders(crate::winlook::hypr_colors(&self.st.set, &self.st.t));
    }

    /// перекрасить программы заново той же палитрой (включили foot или свой шаблон): recolor
    /// читает настройки с диска — сначала сохранить
    pub fn theme_rerun(&mut self) {
        self.save_now();
        self.sync_hypr_borders();
        let p = config::state_dir().join("palette.json");
        spawn_recolor_serialized(p, self.tx.clone());
    }

    /// откатить все правки перекраски чужих программ (`yami-shell recolor --revert`)
    pub fn theme_revert(&mut self) {
        self.st.set.theme_apps.clear();
        self.st.set.cursor = "system".into();
        self.save_now();
        self.sync_hypr_borders();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            crate::proc::recolor_run(&["--revert".as_ref()]);
            let _ = tx.send(Msg::Theme);
        });
        self.settings_changed();
    }

    /// ползунок настроек: значение в настройки, всё зависящее — следом
    pub fn slider_set(&mut self, key: &str, v: f32) {
        if key == "pixel_level" {
            self.set_pixel_level(v.round().clamp(0.0, 3.0) as usize);
            return;
        }
        if key.starts_with("mus_") {
            self.st.set.music.put(key, v);
            self.music_changed();
            return;
        }
        crate::prefs::settings_set_f32(&mut self.st.set, key, v);
        self.settings_changed();
    }

    /// пиксельность одним ползунком (настройки → вид): шрифты шелла, файлов, просмотра и программ,
    /// пиксельные значки и курсор. 3 — всё пиксельное (как по умолчанию), 2 — только yami (GTK и Qt
    /// гладкие), 1 — мягче (пиксельные только панели шелла), 0 — гладко везде
    pub fn set_pixel_level(&mut self, lvl: usize) {
        if lvl == crate::settabs::pixel_level(&self.st.set) {
            return;
        }
        let (shell, apps, ui, icons, cursor) = match lvl {
            0 => ("sans", "sans", "sans", false, "system"),
            1 => ("", "sans", "sans", false, "yami"),
            2 => ("", "", "sans", true, "yami"),
            _ => ("", "", "", true, "yami"),
        };
        let s = &mut self.st.set;
        // свой набор курсоров (не yami и не system) ползунок не трогает: его выбрали руками
        let cursor = if matches!(s.cursor.as_str(), "yami" | "system" | "") { cursor } else { s.cursor.as_str() }.to_string();
        let (ui_new, cur_new) = (s.font_ui != ui, s.cursor != cursor);
        s.font_shell = shell.into();
        s.font_files = apps.into();
        s.font_view = apps.into();
        s.font_ui = ui.into();
        s.icon_pixel = icons;
        s.cursor = cursor;
        self.settings_changed();
        // программы (GTK, Qt) и курсор перекрашивает recolor — только если они правда сменились,
        // и не на каждое деление, пока ползунок тянут: один раз при отпускании (look_apply)
        self.look_pending.0 |= ui_new;
        self.look_pending.1 |= cur_new;
        if self.press.is_none() {
            self.look_apply();
        }
    }

    /// отложенное от ползунка пиксельности: шрифты программ и курсор
    pub fn look_apply(&mut self) {
        let (fonts, cursor) = std::mem::take(&mut self.look_pending);
        if fonts {
            self.apply_fonts();
        }
        if cursor {
            self.apply_cursor();
        }
    }

    /// курсор сменили в настройках: recolor --cursor (niri перечитает свой конфиг сам)
    pub fn apply_cursor(&mut self) {
        // настройки должны быть на диске до запуска скрипта
        self.write_settings_file();
        std::thread::spawn(|| {
            crate::proc::recolor_run(&["--cursor".as_ref()]);
        });
    }

    /// размер шрифта программ сменили (или экраны): recolor --fonts — GTK, Qt, kitty, браузер
    pub fn apply_fonts(&mut self) {
        self.write_settings_file();
        std::thread::spawn(|| {
            crate::proc::recolor_run(&["--fonts".as_ref()]);
        });
    }

    pub fn terminal_recolor(&mut self, app: &str) {
        if !self.write_settings_file() {
            return;
        }
        let tx = self.tx.clone();
        let step = if app == "kitty" { "--kitty" } else { "--fetch" };
        std::thread::spawn(move || {
            crate::proc::recolor_run(&[step.as_ref()]);
            let _ = tx.send(Msg::Restyled);
        });
    }

    pub fn fastfetch_preview(&mut self) {
        if !self.st.set.theme_enabled("fastfetch") || !crate::proc::have("fastfetch") {
            return;
        }
        let exe = yami_px::paths::self_exe();
        let Some(exe) = exe.to_str() else { return };
        if !self.write_settings_file() {
            return;
        }
        self.close_modal();
        let mut command = vec![exe.into(), "recolor".into(), "--fetch-preview".into()];
        let args = if crate::proc::terminal() == "kitty" {
            let mut args = vec!["kitty".into(), "--hold".into(), "--".into()];
            args.append(&mut command);
            args
        } else {
            // read держит окно открытым. Аргументы передаются отдельно от команды оболочки.
            let mut args = vec!["sh".into(), "-c".into(), "\"$@\"; IFS= read -r _".into(), "sh".into()];
            args.append(&mut command);
            crate::proc::in_term(args)
        };
        Self::spawn(&args);
    }

    /// процессы при шелле: ночной свет, модули-скрипты — по настройкам
    pub fn side_sync(&mut self) {
        self.night_sync();
        self.privacy_sync();
        self.ddc_sync();
        let s = &self.st.set;
        let mut on_bar: Vec<String> = s.bar_left.iter().chain(&s.bar_center).chain(&s.bar_right).cloned().collect();
        // виджет-скрипт на столе — тот же модуль, запущенный один раз
        on_bar.extend(s.widgets.iter().filter(|w| w.on && w.kind == "script" && !w.source.is_empty()).map(|w| format!("x:{}", w.source)));
        on_bar.sort_unstable();
        on_bar.dedup();
        self.st.plugins.sync(&on_bar, &self.tx);
    }

    /// rules.kdl и yami.kdl — только если другие: каждая запись — перечитывание конфига niri
    pub fn write_fx(&mut self) {
        crate::niricfg::write_yami(&self.st.set);
        // Hyprland (если стоит): его части из тех же настроек
        crate::hyprcfg::write(&self.st.set, self.st.curtain.is_some());
        let p = crate::dirs::niri_dir().join("rules.kdl");
        let text = self.st.set.fx_kdl(crate::niri::config_level(self.st.niri.level), self.st.curtain.is_some());
        if std::fs::read_to_string(&p).ok().as_deref() != Some(text.as_str()) {
            let _ = config::write_atomic(&p, &text);
        }
    }
}

/// ползунки настроек (SSlider): число в поле Settings по ключу и обратно
pub fn settings_set_f32(s: &mut Settings, key: &str, v: f32) {
    match key {
        "tint" => s.tint = (v * 10.0).round() / 10.0,
        "glass" => s.glass = (v * 100.0).round() / 100.0,
        "lift" => s.lift = (v * 100.0).round() / 100.0,
        "inner" => s.inner = (v * 100.0).round() / 100.0,
        "icon_mix" => s.icon_mix = (v * 100.0).round() / 100.0,
        "icon_vivid" => s.icon_vivid = (v * 100.0).round() / 100.0,
        "dim" => s.dim = (v * 100.0).round() / 100.0,
        "anim_speed" => s.anim_speed = (v * 10.0).round() / 10.0,
        "float_w" => s.float_w = (v * 20.0).round() / 20.0,
        "dock_size" => s.dock_size = ((v / 4.0).round() * 4.0) as i32,
        "dock_zoom" => s.dock_zoom = ((v / 4.0).round() * 4.0) as i32,
        "dock_gap" => s.dock_gap = v.round() as i32,
        "dock_pad" => s.dock_pad = v.round() as i32,
        "dock_margin" => s.dock_margin = v.round() as i32,
        "dock_radius" => s.dock_radius = v.round() as i32,
        "dock_opacity" => s.dock_opacity = (v / 5.0).round() / 20.0,
        "float_h" => s.float_h = (v * 20.0).round() / 20.0,
        "win_idle_opacity" => s.win_idle_opacity = (v.round() as i32).clamp(40, 100),
        "pointer_accel" => s.pointer_accel = ((v * 10.0).round() / 10.0).clamp(-1.0, 1.0),
        "touchpad_accel" => s.touchpad_accel = ((v * 10.0).round() / 10.0).clamp(-1.0, 1.0),
        "lock_after" => s.lock_after = v.round() as u32,
        "screen_off_after" => s.screen_off_after = v.round() as u32,
        "notif_timeout" => s.notif_timeout = v.round().max(2.0) as u32,
        "task_width" => s.task_width = (v / 10.0).round() as i32 * 10,
        "wall_pixel" => s.wall_pixel = v.round().max(1.0) as i32,
        "wall_dim" => s.wall_dim = (v * 20.0).round() / 20.0,
        "cut_edge" => s.cut_edge = v.round().clamp(-6.0, 6.0),
        "cut_soft" => s.cut_soft = v.round().clamp(0.0, 6.0),
        "greet_dim" => s.greet_dim = ((v * 20.0).round() / 20.0).clamp(0.2, 0.9),
        "greet_off" => s.greet_off = v.round() as u32,
        "curtain_cell" => s.curtain_cell = ((v / 4.0).round() * 4.0) as i32,
        "desk_icon_size" => s.desk_icon_size = ((v / 4.0).round() * 4.0).clamp(28.0, 72.0) as i32,
        "desk_grid" => s.desk_grid = ((v / 4.0).round() * 4.0).clamp(76.0, 148.0) as i32,
        _ => {}
    }
}

pub fn settings_get_f32(s: &Settings, key: &str) -> f32 {
    match key {
        "pixel_level" => crate::settabs::pixel_level(s) as f32,
        k if k.starts_with("mus_") => s.music.get(k),
        "tint" => s.tint,
        "glass" => s.glass,
        "lift" => s.lift,
        "inner" => s.inner,
        "icon_mix" => s.icon_mix,
        "icon_vivid" => s.icon_vivid,
        "dim" => s.dim,
        "anim_speed" => s.anim_speed,
        "float_w" => s.float_w,
        "dock_size" => s.dock_size as f32,
        "dock_zoom" => s.dock_zoom as f32,
        "dock_gap" => s.dock_gap as f32,
        "dock_pad" => s.dock_pad as f32,
        "dock_margin" => s.dock_margin as f32,
        "dock_radius" => s.dock_radius as f32,
        "dock_opacity" => s.dock_opacity * 100.0,
        "float_h" => s.float_h,
        "win_idle_opacity" => s.win_idle_opacity as f32,
        "pointer_accel" => s.pointer_accel,
        "touchpad_accel" => s.touchpad_accel,
        "lock_after" => s.lock_after as f32,
        "screen_off_after" => s.screen_off_after as f32,
        "notif_timeout" => s.notif_timeout as f32,
        "task_width" => s.task_width as f32,
        "wall_pixel" => s.wall_pixel as f32,
        "wall_dim" => s.wall_dim,
        "cut_edge" => s.cut_edge,
        "cut_soft" => s.cut_soft,
        "greet_dim" => s.greet_dim,
        "greet_off" => s.greet_off as f32,
        "curtain_cell" => s.curtain_cell as f32,
        "desk_icon_size" => s.desk_icon_size as f32,
        "desk_grid" => s.desk_grid as f32,
        _ => 0.0,
    }
}
