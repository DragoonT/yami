// Вкладка «шрифты»: шелл, файлы, просмотрщик, программы (GTK, Qt), терминал и часы — у каждого своя
// строка, щелчок открывает список всех установленных с живыми образцами (dialfont.rs), там же ставятся
// свои файлы (fontfiles.rs). Браузеру — только меню ПКМ в палитре и, по желанию, пиксельный шрифт.

use crate::app::{App, State};
use crate::dialfont::{label, FILES, LOCK, MONO, SHELL, UI, VIEW};
use crate::gfx::R;
use crate::settings::{num_text, opt_btn, title};
use crate::ui::{Act, Tone, Ui};
use std::time::{Duration, Instant};

/// установленные семейства: один раз, до смены набора шрифтов
static HAVE: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);

/// установлен ли шрифт
pub fn has(family: &str) -> bool {
    let mut have = HAVE.lock().unwrap_or_else(|e| e.into_inner());
    let l = have.get_or_insert_with(|| {
        let out = std::process::Command::new("fc-list").args([":", "family"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let mut v: Vec<String> = out.lines().flat_map(|l| l.split(',')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        v.sort();
        v.dedup();
        v
    });
    l.iter().any(|x| x == family)
}

/// шрифты поставили или убрали
pub fn forget() {
    *HAVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// у кого размер меняется: у программ и терминала. Вёрстка yami сделана под один размер
pub fn size_key(target: u32) -> Option<&'static str> {
    match target {
        UI => Some("font_ui_size"),
        MONO => Some("font_mono_size"),
        _ => None,
    }
}

pub fn size_text(s: &crate::config::Settings, target: u32) -> String {
    let (v, unit) = if target == MONO {
        (s.font_mono_pt, "pt")
    } else if s.font_ui.is_empty() {
        (s.font_size, "px")
    } else {
        (if s.font_pt == 0 { 11 } else { s.font_pt }, "pt")
    };
    if v == 0 { crate::i18n::tr("авто").to_string() } else { format!("{v} {unit}") }
}

/// соседнее значение в ряду
fn next(list: &[i32], cur: i32, d: i32) -> i32 {
    let i = list.iter().position(|v| *v >= cur).unwrap_or(list.len() - 1) as i32;
    list[(i + d).clamp(0, list.len() as i32 - 1) as usize]
}

/// сколько ждать, прежде чем переписать конфиги программ: стрелку жмут по нескольку раз подряд
const SETTLE: Duration = Duration::from_millis(500);

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let t = ui.t;
    let half = (b.w - 20) / 2;
    let x2 = b.x + half + 20;
    let mut y = title(ui, b.x, b.y, b.w, "шелл и приложения yami");
    // строки модулей, которых нет, не показываются
    let here = st.mods_here;
    let rows = [(SHELL, "шелл", &s.font_shell, true), (LOCK, "часы на блокировке", &s.font_lock, true), (FILES, "файлы", &s.font_files, here.files), (VIEW, "просмотр картинок", &s.font_view, here.view)];
    let mut n = 0;
    for (id, name, cur, _) in rows.into_iter().filter(|r| r.3) {
        opt_btn(ui, R::new(if n % 2 == 0 { b.x } else { x2 }, y + n / 2 * 32, half, 26), name, &label(id, cur, s.preset == "plain"), Act::FPick(id));
        n += 1;
    }
    y += (n + 1) / 2 * 32 + 8;
    y = title(ui, b.x, y, b.w, "программы");
    opt_btn(ui, R::new(b.x, y, half, 26), "GTK, Qt", &label(UI, &s.font_ui, false), Act::FPick(UI));
    num_text(ui, R::new(x2, y, half, 26), "размер", &size_text(s, UI), Act::SNum("font_ui_size", -1), Act::SNum("font_ui_size", 1));
    y += 40;
    y = title(ui, b.x, y, b.w, "терминал");
    opt_btn(ui, R::new(b.x, y, half, 26), "шрифт", &label(MONO, &s.font_mono, false), Act::FPick(MONO));
    num_text(ui, R::new(x2, y, half, 26), "размер", &size_text(s, MONO), Act::SNum("font_mono_size", -1), Act::SNum("font_mono_size", 1));
    y += 32;
    if !(s.theme_enabled("kitty") && s.kitty_pixel) {
        ui.wrap(crate::font::PX, R::new(b.x, y, b.w, 40), "kitty возьмёт его в виде yami: цвет → программы → терминал", t.text_faint, 2);
        y += 24;
    }
    y += 8;
    y = title(ui, b.x, y, b.w, "свои шрифты");
    ui.button(R::new(b.x, y, half, 26), "добавить файл или архив…", "plus", Tone::Plain, false, !st.font_busy, Act::FAdd);
    let note = if st.font_note.is_empty() { "ttf, otf, ttc, pcf, bdf; появятся первыми в каждом списке" } else { &st.font_note };
    ui.wrap(crate::font::PX, R::new(x2, y - 4, half, 40), note, t.text_faint, 2);
    y += 42;
    y = title(ui, b.x, y, b.w, "браузер (Firefox, LibreWolf, Floorp, Zen)");
    ui.toggle(R::new(b.x, y, half, 40), "меню ПКМ в палитре", "тема браузера — твоя, не трогаем", s.browser_menus, Act::SBool("browser_menus"));
    ui.toggle(R::new(x2, y, half, 40), "пиксельный шрифт", "в меню, не на сайтах", s.browser_font, Act::SBool("browser_font"));
    y += 48;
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
    let box_ = R::new(b.x, y, b.w, 240);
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
    opt_btn(ui, R::new(x, y + 124, lw, 26), "шрифт", &label(MONO, &s.font_mono, false), Act::FPick(MONO));
    // крутящийся логотип — только у kitty: у других терминалов он и так стоит
    ui.toggle(R::new(x, y + 156, lw, 40), "логотип крутится", "в kitty; выключить — будет стоять", s.fetch_spin, Act::SCycle("fetch_spin"));
    let has = crate::proc::have("fastfetch");
    if own {
        // свой config.jsonc не трогаем, пока не попросят; прежний ложится рядом копией
        let w = lw * 57 / 100;
        ui.button(R::new(x, y + 204, w, 26), "сделать основным", "check", Tone::Primary, false, true, Act::SCycle("fetch_main"));
        ui.button(R::new(x + w + 6, y + 204, lw - w - 6, 26), "посмотреть", "play", Tone::Plain, false, has, Act::SCycle("fetch_preview"));
    } else {
        ui.button(R::new(x, y + 204, lw, 26), "посмотреть в терминале", "play", Tone::Plain, false, has && fetch, Act::SCycle("fetch_preview"));
    }
    // маленький терминал: логотип и строки, как их покажет fastfetch
    let r = R::new(b.x + lw + 24, y + 10, lw, 220);
    ui.cv.pxbox(r, &crate::gfx::BoxStyle::new(t.bg, t.border));
    if !fetch {
        let txt = "fastfetch — твой: yami его не трогает";
        ui.wrap(crate::font::PX, R::new(r.x + 12, r.y + 12, r.w - 24, 60), txt, t.text_faint, 3);
        return y + 256;
    }
    fetch_sample(ui, r.inset(10), s.fetch_full, own);
    y + 256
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

impl App {
    /// стрелки размера: программам (пиксельному Tiny5 — по его сетке), терминалу
    pub fn font_step(&mut self, key: &str, d: i32) {
        let s = &mut self.st.set;
        let pts: Vec<i32> = (6..=32).collect();
        match key {
            "font_ui_size" if s.font_ui.is_empty() => s.font_size = next(&[0, 16, 24, 32, 48], s.font_size, d),
            "font_ui_size" => {
                let v = next(&pts, if s.font_pt == 0 { 11 } else { s.font_pt }, d);
                s.font_pt = if v == 11 { 0 } else { v };
            }
            "font_mono_size" => {
                let all: Vec<i32> = std::iter::once(0).chain(pts).collect();
                // с «авто» — сразу к обычным размерам, а не к шести
                s.font_mono_pt = if s.font_mono_pt == 0 && d > 0 { 12 } else { next(&all, s.font_mono_pt, d) };
            }
            _ => return,
        }
        self.settings_changed();
        self.fonts_soon();
    }

    /// шрифты программ — когда перестанут щёлкать (tick.rs)
    pub fn fonts_soon(&mut self) {
        self.st.fonts_due = Some(Instant::now() + SETTLE);
    }

    pub fn fonts_tick(&mut self) {
        if self.st.fonts_due.is_some_and(|t| Instant::now() >= t) {
            self.st.fonts_due = None;
            self.apply_fonts();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_step_along_their_row() {
        assert_eq!((next(&[0, 16, 24], 16, 1), next(&[0, 16, 24], 24, 1), next(&[0, 16, 24], 0, -1)), (24, 24, 0));
        // размера из файла, которого нет в ряду, хватает: шаг — к соседнему
        assert_eq!(next(&[0, 16, 24], 20, -1), 16);
        let mut s = crate::config::Settings { font_ui: String::new(), ..Default::default() };
        assert_eq!((size_text(&s, UI).as_str(), size_key(SHELL)), (crate::i18n::tr("авто"), None)); // i18n-ok
        s.font_ui = "Inter".into();
        assert_eq!(size_text(&s, UI), "11 pt");
        s.font_mono_pt = 14;
        assert_eq!(size_text(&s, MONO), "14 pt");
    }
}
