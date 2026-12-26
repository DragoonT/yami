// Вкладка «шрифты»: свой шрифт шеллу и отдельно файлам и просмотрщику, программам (GTK, Qt),
// терминалу; браузеру — только меню ПКМ в палитре и, по желанию, пиксельный шрифт.
// Список — из установленных (fc-list) среди известных и с буквами языка интерфейса (Noto без кириллицы
// не предлагается русскому); шеллу — только обычные шрифты: пиксельные, кроме Tiny5, в его вёрстку не
// влезают (Monocraft широк, у Terminess на 16 px пропадают штрихи, у DotGothic16 кириллица во всю
// ширину). Любое другое установленное семейство — полем «свой шрифт» (#42) или
// yami-shell config set fontShell "Имя".

use crate::app::{App, State};
use crate::gfx::R;
use crate::settings::{opt_btn, title};
use crate::ui::{Act, Tone, Ui};

/// обычные шрифты для интерфейса, лучшие на 13–14 px — первыми (проверены в шелле с хинтингом yami-px ft.rs)
const SANS: &[&str] = &[
    "Inter", "Adwaita Sans", "Noto Sans", "Open Sans", "Roboto", "IBM Plex Sans", "Cantarell", "Fira Sans", "Ubuntu", "PT Sans", "Source Sans 3", "Rubik",
    "Manrope", "Golos Text", "Lato", "Liberation Sans", "DejaVu Sans",
];
const PIXEL: &[&str] = &["Monocraft", "Terminess Nerd Font Mono", "DotGothic16", "Silkscreen", "Cozette"];
const MONO: &[&str] = &["JetBrains Mono", "Fira Code", "DejaVu Sans Mono", "Noto Sans Mono", "Hack", "Iosevka", "Cascadia Code", "Source Code Pro", "Liberation Mono"];

/// установленные семейства с буквами языка fc (`:lang=ru`); "" — все. Один раз на язык за жизнь шелла
fn installed(lang: &str) -> Vec<String> {
    static L: std::sync::Mutex<Vec<(String, Vec<String>)>> = std::sync::Mutex::new(Vec::new());
    let mut cache = L.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = cache.iter().find(|x| x.0 == lang) {
        return v.1.clone();
    }
    let pat = if lang.is_empty() { ":".to_string() } else { format!(":lang={lang}") };
    let out = std::process::Command::new("fc-list").args([pat.as_str(), "family"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let mut v: Vec<String> = out.lines().flat_map(|l| l.split(',')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    v.sort();
    v.dedup();
    cache.push((lang.to_string(), v.clone()));
    v
}

/// язык fontconfig для букв интерфейса: кириллица русскому и украинскому, польские знаки, остальным латиница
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

/// варианты для поля: "" (по умолчанию), особые значения, известные установленные, текущее
fn options(key: &str, cur: &str) -> Vec<String> {
    // программам и терминалу недостающие буквы подставит fontconfig, шеллу — нет
    let have = installed(if matches!(key, "font_ui" | "font_mono") { "" } else { ui_lang() });
    let pick = |xs: &[&str]| xs.iter().filter(|x| have.iter().any(|h| h.eq_ignore_ascii_case(x))).map(|x| x.to_string()).collect::<Vec<_>>();
    let mut v: Vec<String> = vec![String::new()];
    match key {
        "font_ui" => {
            v.push("sans".into());
            v.extend(pick(SANS));
            v.extend(pick(PIXEL));
        }
        "font_mono" => {
            v.extend(pick(PIXEL).into_iter().filter(|x| x != "DotGothic16"));
            v.extend(pick(MONO));
        }
        // шелл, файлы, просмотрщик: Tiny5 или обычный шрифт (см. шапку)
        _ => {
            v.push("sans".into());
            v.extend(pick(SANS));
        }
    }
    if !cur.is_empty() && !v.iter().any(|x| x == cur) {
        v.push(cur.to_string());
    }
    v.dedup();
    v
}

/// подпись значения
fn shown(key: &str, v: &str) -> String {
    if !v.is_empty() {
        return if v == "sans" { crate::i18n::tr("системный").to_string() } else { v.to_string() };
    }
    crate::i18n::tr(match key {
        "font_files" | "font_view" => "как у шелла",
        "font_mono" => "Monocraft (пиксельный)",
        _ => "Tiny5 (пиксельный)",
    })
    .to_string()
}

fn field<'a>(set: &'a mut crate::config::Settings, key: &str) -> Option<&'a mut String> {
    Some(match key {
        "font_shell" => &mut set.font_shell,
        "font_files" => &mut set.font_files,
        "font_view" => &mut set.font_view,
        "font_ui" => &mut set.font_ui,
        "font_mono" => &mut set.font_mono,
        _ => return None,
    })
}

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let t = ui.t;
    let half = (b.w - 20) / 2;
    let mut y = title(ui, b.x, b.y, b.w, "шелл и приложения yami");
    // строки модулей, которых нет, не показываются
    let here = st.mods_here;
    let rows = [("font_shell", "шелл", &s.font_shell, true), ("font_files", "файлы", &s.font_files, here.files), ("font_view", "просмотр картинок", &s.font_view, here.view)];
    for (key, label, cur, _) in rows.into_iter().filter(|r| r.3) {
        opt_btn(ui, R::new(b.x, y, b.w, 26), label, &shown(key, cur), Act::SCycle(key));
        y += 32;
    }
    opt_btn(ui, R::new(b.x, y, b.w, 26), "часы на блокировке", &crate::dialfont::shown(&s.font_lock), Act::FPick(crate::dialfont::LOCK));
    y += 40;
    y = title(ui, b.x, y, b.w, "программы");
    opt_btn(ui, R::new(b.x, y, b.w, 26), "интерфейс (GTK, Qt)", &shown("font_ui", &s.font_ui), Act::SCycle("font_ui"));
    y += 32;
    let pixel_ui = s.font_ui.is_empty() || ["Monocraft", "Terminess", "DotGothic", "Silkscreen", "Cozette"].iter().any(|p| s.font_ui.contains(p));
    let size = if pixel_ui {
        if s.font_size == 0 { crate::i18n::tr("авто").to_string() } else { format!("{} px", s.font_size) }
    } else if s.font_pt == 0 {
        "11 pt".to_string()
    } else {
        format!("{} pt", s.font_pt)
    };
    opt_btn(ui, R::new(b.x, y, b.w, 26), "размер", &size, Act::SCycle(if pixel_ui { "font_size" } else { "font_pt" }));
    y += 32;
    opt_btn(ui, R::new(b.x, y, b.w, 26), "моноширинный шрифт", &shown("font_mono", &s.font_mono), Act::SCycle("font_mono"));
    y += 40;
    y = title(ui, b.x, y, b.w, "браузер (Firefox, LibreWolf, Floorp, Zen)");
    ui.toggle(R::new(b.x, y, half, 40), "меню ПКМ в палитре", "тема браузера — твоя, не трогаем", s.browser_menus, Act::SBool("browser_menus"));
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "пиксельный шрифт", "в меню, не на сайтах", s.browser_font, Act::SBool("browser_font"));
    y += 48;
    // любое установленное семейство, которого нет в списках выше (#42): Iosevka, свой TTF из ~/.local/share/fonts
    y = title(ui, b.x, y, b.w, "свой шрифт");
    let ff = st.field_focus == Some("font_own");
    ui.field(R::new(b.x, y, half, 26), &st.font_field, "семейство, например Iosevka", ff, false, Act::SField("font_own"));
    let has = !st.font_field.text.trim().is_empty();
    let bw = (half - 12) / 3;
    for (i, (label, key)) in [("шелл", "font_own_shell"), ("программы", "font_own_ui"), ("терминал", "font_own_mono")].into_iter().enumerate() {
        ui.button(R::new(b.x + half + 20 + i as i32 * (bw + 6), y, bw, 26), label, "", Tone::Plain, false, has, Act::SCycle(key));
    }
    y += 34;
    ui.wrap(crate::font::PX, R::new(b.x, y, b.w, 40), "браузер подхватит при следующем запуске", t.text_faint, 2);
}

/// «терминал»: kitty и fastfetch плашкой над списком программ. Справа — каким выйдет fastfetch;
/// возвращает высоту под плашкой
pub fn terminal_panel(ui: &mut Ui, st: &State, b: R) -> i32 {
    let s = &st.set;
    let t = ui.t;
    let kitty = s.theme_enabled("kitty");
    let fetch = s.theme_enabled("fastfetch");
    let y = title(ui, b.x, b.y, b.w, "терминал");
    let own = fetch && st.restyle.fetch.is_some();
    let box_ = R::new(b.x, y, b.w, 196);
    ui.cv.pxbox(box_, &crate::gfx::BoxStyle::new(t.surface.alpha(0.5), t.border));
    let lw = (b.w - 36) / 2;
    let x = b.x + 12;
    let row = |ui: &mut Ui, y: i32, label: &str, options: [(&str, &'static str, bool); 3]| {
        ui.text_in(crate::font::PX, R::new(x, y, lw, 20), label, t.text);
        let w = (lw - 12) / 3;
        for (i, (label, key, on)) in options.into_iter().enumerate() {
            ui.button(R::new(x + i as i32 * (w + 6), y + 22, w, 26), label, "", Tone::Plain, on, true, Act::SCycle(key));
        }
    };
    row(ui, y + 8, "вид kitty", [("свой", "kitty_own", !kitty), ("палитра", "kitty_palette", kitty && !s.kitty_pixel), ("yami", "kitty_pixel", kitty && s.kitty_pixel)]);
    row(ui, y + 66, "вид fastfetch", [("свой", "fetch_own", !fetch), ("короткий", "fetch_mini", fetch && !s.fetch_full), ("полный", "fetch_full", fetch && s.fetch_full)]);
    opt_btn(ui, R::new(x, y + 124, lw, 26), "шрифт", &shown("font_mono", &s.font_mono), Act::SCycle("font_mono"));
    let has = crate::proc::have("fastfetch");
    if own {
        // свой config.jsonc не трогаем, пока не попросят; прежний ложится рядом копией
        let w = (lw - 6) / 2;
        ui.button(R::new(x, y + 158, w, 26), "сделать основным", "check", Tone::Primary, false, true, Act::SCycle("fetch_main"));
        ui.button(R::new(x + w + 6, y + 158, w, 26), "посмотреть", "play", Tone::Plain, false, has, Act::SCycle("fetch_preview"));
    } else {
        ui.button(R::new(x, y + 158, lw, 26), "посмотреть в терминале", "play", Tone::Plain, false, has && fetch, Act::SCycle("fetch_preview"));
    }
    // маленький терминал: логотип и строки, как их покажет fastfetch
    let r = R::new(b.x + lw + 24, y + 10, lw, 176);
    ui.cv.pxbox(r, &crate::gfx::BoxStyle::new(t.bg, t.border));
    if !fetch {
        let txt = "fastfetch — твой: yami его не трогает";
        ui.wrap(crate::font::PX, R::new(r.x + 12, r.y + 12, r.w - 24, 60), txt, t.text_faint, 3);
        return y + 212;
    }
    fetch_sample(ui, r.inset(10), s.fetch_full, own);
    y + 212
}

/// образец fastfetch: та же рамка и те же цвета, что пишет recolor_apps::fastfetch_config
fn fetch_sample(ui: &mut Ui, r: R, full: bool, own: bool) {
    let t = ui.t;
    // логотип-кандзи: тень и лицо
    let k = 2;
    let rows = crate::recolor_data::KANJI;
    for (dx, c) in [(k, t.blood), (0, t.red)] {
        for (j, l) in rows.iter().enumerate() {
            for (i, ch) in l.bytes().enumerate() {
                if ch == b'#' {
                    ui.cv.fill(R::new(r.x + i as i32 * k + dx, r.y + 6 + j as i32 * k + dx, k, k), c);
                }
            }
        }
    }
    let lines: &[(&str, &str)] = if full { &[("os", "CachyOS"), ("wm", "niri"), ("sh", "fish"), ("", ""), ("cpu", "12 × 4.6"), ("mem", "■■■■····")] } else { &[("os", "CachyOS"), ("wm", "niri"), ("sh", "fish"), ("up", "2h 14m")] };
    let x = r.x + 32 * k + 16;
    let mut y = r.y;
    let face = crate::font::PX;
    let mut line = |ui: &mut Ui, key: &str, v: &str, c: crate::gfx::C| {
        let w = ui.cv.text(ui.f, face, x, y, key, t.red);
        ui.cv.text(ui.f, face, x + w.max(44), y, v, c);
        y += 17;
    };
    line(ui, "╭─", "you@yami", t.ember);
    for (k, v) in lines {
        if k.is_empty() {
            line(ui, "├─", "hardware", t.text_faint);
        } else {
            line(ui, &format!("│ {k}"), v, t.text);
        }
    }
    line(ui, "╰─", "", t.text);
    for (i, c) in [t.blood, t.red, t.ember, t.ok, t.warn, t.text_dim, t.text].into_iter().enumerate() {
        ui.cv.fill(R::new(x + 22 + i as i32 * 14, y - 12, 8, 8), c);
    }
    if own {
        ui.text_in(face, R::new(r.x, r.bottom() - 18, r.w, 18), "сейчас открывается твой config.jsonc", t.warn);
    }
}

/// семейство, как его зовёт fontconfig (регистр не важен): принимает и начертание («Inter SemiBold» / «Inter:style=SemiBold», #53)
fn family(want: &str) -> Option<String> {
    let (base, style) = yami_px::font::split_font_style(want);
    let suffix = want.split_once(':').map(|(_, rest)| format!(":{rest}"));
    let out = std::process::Command::new("fc-list").args([":", "family"]).output().ok()?;
    let found = String::from_utf8_lossy(&out.stdout).lines().flat_map(|l| l.split(',')).map(str::trim).find(|f| f.eq_ignore_ascii_case(&base))?.to_string();
    if let Some(suf) = suffix {
        Some(format!("{found}{suf}"))
    } else if !style.is_empty() {
        Some(format!("{found} {style}"))
    } else {
        Some(found)
    }
}

impl App {
    /// SCycle по шрифтовым полям; true — обработано
    pub fn font_cycle(&mut self, key: &str) -> bool {
        // «свой шрифт»: имя из поля — шеллу, программам или терминалу
        if let Some(to) = key.strip_prefix("font_own_") {
            let want = self.st.font_field.text.trim().to_string();
            if want.is_empty() {
                return true;
            }
            let Some(fam) = family(&want) else {
                self.toast_note("шрифт", &crate::tf!("нет такого шрифта: {}", "no such font installed: {}", "fonte não instalada: {}", want));
                return true;
            };
            let k = match to {
                "ui" => "font_ui",
                "mono" => "font_mono",
                _ => "font_shell",
            };
            if let Some(f) = field(&mut self.st.set, k) {
                *f = fam;
            }
            // как при загрузке настроек: в имени не останется того, что сломало бы конфиги программ
            self.st.set.sanitize();
            self.st.font_field.set("");
            self.st.field_focus = None;
            self.settings_changed();
            if k != "font_shell" {
                self.apply_fonts();
            }
            return true;
        }
        let s = &mut self.st.set;
        match key {
            "font_pt" => {
                s.font_pt = match s.font_pt {
                    0 => 12,
                    12 => 13,
                    13 => 14,
                    14 => 10,
                    _ => 0,
                };
            }
            _ => {
                let Some(cur) = field(s, key) else { return false };
                let opts = options(key, cur);
                let i = opts.iter().position(|x| x == cur).unwrap_or(0);
                *cur = opts[(i + 1) % opts.len()].clone();
            }
        }
        self.settings_changed();
        if matches!(key, "font_ui" | "font_mono" | "font_pt") {
            self.apply_fonts();
        }
        true
    }
}
