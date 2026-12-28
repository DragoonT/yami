// Страницы мастера первой настройки (welcome.rs): одна тема на экран, крупные карточки с
// миниатюрами. Тонкие настройки — за кнопкой «все настройки» того же шага: это вкладки настроек.
// Выборы, которых нет среди действий настроек, — Act::WSet, разбирает `set` внизу файла.

use crate::app::{App, State};
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::{opt_btn, title};
use crate::theme::PRESETS;
use crate::ui::{Act, Cur, Tone, Ui};
use crate::welcome::Welcome;
use yami_px::style::Style;

/// карточка выбора: сверху миниатюра, снизу имя и пояснение; выбранная — в рамке акцента
fn pick(ui: &mut Ui, r: R, name: &str, desc: &str, on: bool, act: Act, art: impl FnOnce(&mut Ui, R)) {
    let t = ui.t;
    let hov = ui.hover(r);
    ui.cv.pxbox(r, &BoxStyle::new(if on { t.surface_hi } else { t.surface }, if on { t.red } else if hov { t.ember } else { t.border }).shadow(2));
    let text_h = if desc.is_empty() { 26 } else { 46 };
    let pv = R::new(r.x + 10, r.y + 10, r.w - 20, r.h - 18 - text_h);
    art(ui, pv);
    let ty = pv.bottom() + 6;
    ui.cv.dot_mark(R::new(r.x + 12, ty + 6, 8, 8), if on { t.red } else { t.border });
    ui.text_in(PX, R::new(r.x + 28, ty, r.w - 38, 20), name, if on { t.text_hi } else { t.text });
    if !desc.is_empty() {
        ui.text_in(PX, R::new(r.x + 12, ty + 20, r.w - 24, 20), desc, t.text_faint);
    }
    ui.zone(r, act, Cur::Pointer);
}

/// карточка без миниатюры: значок, имя, пояснение
fn card(ui: &mut Ui, r: R, icon: &str, name: &str, desc: &str, on: bool, act: Act) {
    let t = ui.t;
    let hov = ui.hover(r);
    ui.cv.pxbox(r, &BoxStyle::new(if on { t.surface_hi } else { t.surface }, if on { t.red } else if hov { t.ember } else { t.border }).shadow(2));
    ui.cv.icon(icon, r.x + 14, r.y + (r.h - 21) / 2, 3, if on { t.red } else { t.text_dim });
    ui.text_in(PX, R::new(r.x + 50, r.y + (r.h - 42) / 2, r.w - 60, 20), name, if on { t.text_hi } else { t.text });
    ui.text_in(PX, R::new(r.x + 50, r.y + (r.h - 42) / 2 + 20, r.w - 60, 20), desc, t.text_faint);
    ui.zone(r, act, Cur::Pointer);
}

/// миниатюра стола в заданном стиле: бар, окно и заметный контраст пиксельного и нейтрального вида
fn art_style(ui: &mut Ui, r: R, style: Style) {
    let t = ui.t;
    let was = ui.cv.style;
    ui.cv.style = style;
    ui.cv.fill(r, t.bg);
    ui.cv.fill(R::new(r.x, r.y, r.w, 12), t.panel);
    ui.cv.dot_mark(R::new(r.x + 6, r.y + 4, 16, 4), t.red);
    ui.cv.dot_mark(R::new(r.right() - 26, r.y + 4, 20, 4), t.text_dim);
    let w = R::new(r.x + r.w / 8, r.y + 20, r.w * 3 / 4, r.h - 28);
    ui.cv.pxbox(w, &BoxStyle::new(t.surface, if !style.smooth { t.red.alpha(0.8) } else { t.border }).bevel(!style.smooth).shadow(3));
    ui.cv.dot_mark(R::new(w.x + 10, w.y + 9, w.w / 2, 4), t.red);
    if !style.smooth {
        // пиксельная диаграмма для наглядного отличия пиксельного пресета
        for (i, h) in [12, 22, 16, 28, 20, 32, 18].into_iter().enumerate() {
            let bx = w.x + 10 + i as i32 * 14;
            if bx + 10 < w.right() - 8 {
                ui.cv.fill(R::new(bx, w.bottom() - 8 - h.min(w.h - 26), 10, h.min(w.h - 26)), if i == 5 { t.red } else { t.surface_hi });
            }
        }
    } else {
        for i in 0..3 {
            ui.cv.dot_mark(R::new(w.x + 10, w.y + 22 + i * 11, (w.w - 20 - i * 24).max(16), 4), t.text_faint);
        }
    }
    ui.cv.style = was;
}

/// бар формы shape у края edge (bar_pos): полоса, плашка, плавающий; окно — в оставшемся месте
fn art_bar(ui: &mut Ui, r: R, shape: u8, edge: &str) {
    let t = ui.t;
    ui.cv.fill(r, t.bg);
    let vert = matches!(edge, "left" | "right");
    // вдоль края: от, длина; поперёк: отступ от края
    let len = if vert { r.h } else { r.w };
    let (from, along, off) = match shape {
        0 => (0, len, 0),
        1 => (len / 6, len * 2 / 3, 0),
        _ => (6, len - 12, 5),
    };
    let bar = match edge {
        "bottom" => R::new(r.x + from, r.bottom() - off - 10, along, 10),
        "left" => R::new(r.x + off, r.y + from, 10, along),
        "right" => R::new(r.right() - off - 10, r.y + from, 10, along),
        _ => R::new(r.x + from, r.y + off, along, 10),
    };
    if shape == 0 { ui.cv.fill(bar, t.surface_hi) } else { ui.cv.plate(bar, t.surface_hi) }
    if vert {
        ui.cv.dot_mark(R::new(bar.x + 3, bar.y + 4, 4, 12), t.red);
        ui.cv.dot_mark(R::new(bar.x + 3, bar.bottom() - 16, 4, 12), t.text_faint);
    } else {
        ui.cv.dot_mark(R::new(bar.x + 4, bar.y + 3, 12, 4), t.red);
        ui.cv.dot_mark(R::new(bar.right() - 16, bar.y + 3, 12, 4), t.text_faint);
    }
    // окно — посередине свободного места
    let (top, bot) = match edge {
        "bottom" => (r.y + 8, r.bottom() - 26),
        "top" => (r.y + 26, r.bottom() - 8),
        _ => (r.y + 10, r.bottom() - 10),
    };
    let cx = match edge {
        "left" => r.x + 18 + (r.w - 18) / 2,
        "right" => r.x + (r.w - 18) / 2,
        _ => r.x + r.w / 2,
    };
    ui.cv.plate(R::new(cx - 22, top, 44, bot - top), t.surface);
}

/// сколько всего на баре: фишки разной ширины
fn art_mods(ui: &mut Ui, r: R, n: i32) {
    let t = ui.t;
    ui.cv.plate(r, t.surface_hi);
    let w = ((r.w - 8) / 14).max(4);
    for i in 0..n {
        let x = if i < n / 2 { r.x + 4 + i * (w + 3) } else { r.right() - 4 - (n - i) * (w + 3) };
        ui.cv.dot_mark(R::new(x, r.y + r.h / 2 - 3, w, 6), if i == 0 { t.red } else { t.text_faint });
    }
}

pub fn hello(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let mut y = b.y + 6;
    hero(ui, st, R::new(b.x + 2, y, b.w - 4, 136));
    y += 150;
    let cur = if s.lang.is_empty() { yami_px::i18n::code() } else { s.lang.as_str() };
    y = title(ui, b.x, y, b.w, "язык");
    // названия языков — на своём языке, не переводятся; по четыре в ряд
    let bw = (b.w - 3 * 10) / 4;
    for (i, (code, name)) in yami_px::i18n::LANGS.iter().copied().enumerate() {
        let (col, row) = (i as i32 % 4, i as i32 / 4);
        let r = R::new(b.x + col * (bw + 10), y + row * 38, bw, 30);
        let (on, hov) = (cur == code, ui.hover(r));
        ui.cv.pxbox(r, &BoxStyle::new(if on { t.surface_hi } else { t.surface }, if on { t.red } else if hov { t.ember } else { t.border }).shadow(2));
        ui.cv.text_in(ui.f, PX, R::new(r.x + 14, r.y, r.w - 24, r.h), name, if on { t.text_hi } else { t.text });
        ui.zone(r, Act::WLang(code), Cur::Pointer);
    }
    y += 38 * ((yami_px::i18n::LANGS.len() as i32 + 3) / 4) + 6;
    // что впереди: четыре части мастера, по клетке на каждую
    let q = (b.w - 3 * 10) / 4;
    let rows = [("drop", "стиль", "цвет, тема, обои"), ("menu", "стол", "бар, док, окна"), ("shield", "система", "границы, службы"), ("folder", "модули", "файлы, фото, звук")];
    for (i, (icon, name, what)) in rows.into_iter().enumerate() {
        let r = R::new(b.x + i as i32 * (q + 10), y, q, 72);
        ui.cv.pxbox(r, &BoxStyle::new(t.surface, t.border));
        ui.cv.icon(icon, r.x + 12, r.y + 12, 2, t.red);
        ui.text_in(PX, R::new(r.x + 32, r.y + 6, r.w - 38, 20), name, t.text_hi);
        ui.wrap(PX, R::new(r.x + 12, r.y + 30, r.w - 18, 38), what, t.text_faint, 2);
    }
}

pub fn style(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let cw = (b.w - 16) / 2;
    let plain = s.preset == "plain";
    // стиль: пиксельный или нейтральный
    pick(ui, R::new(b.x, b.y, cw, 166), "пиксельный", "целые пиксели, чёткие фаски", !plain, Act::WPlain(false), |ui, r| art_style(ui, r, Style::PIXEL));
    pick(ui, R::new(b.x + cw + 16, b.y, cw, 166), "гладкий", "скругления, гладкие шрифты", plain, Act::WPlain(true), |ui, r| art_style(ui, r, Style::PLAIN));
    let mut y = b.y + 178;
    // тёмная / светлая: внутри карточки — наглядная плашка её собственного фона
    for (i, (icon, name, desc, is_light, act)) in [
        ("moon", "тёмная тема", "графит и яркий акцент", false, Act::SCycle("theme_dark")),
        ("sun", "светлая тема", "тёплая бумага и акцент", true, Act::SCycle("theme_light")),
    ]
    .into_iter()
    .enumerate()
    {
        let r = R::new(b.x + i as i32 * (cw + 16), y, cw, 58);
        let on = s.light == is_light;
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if on { t.surface_hi } else { t.surface }, if on { t.red } else if hov { t.ember } else { t.border }).shadow(2));
        // живой мини-квадрат тёмного или светлого фона с полоской акцента
        let sw = R::new(r.x + 10, r.y + 10, 38, 38);
        let bg = if is_light { crate::gfx::C::hex(0xf2efe9) } else { crate::gfx::C::hex(0x131112) };
        let fg = if is_light { crate::gfx::C::hex(0x1e1a1b) } else { crate::gfx::C::hex(0xe8e2e2) };
        ui.cv.pxbox(sw, &BoxStyle::new(bg, t.border));
        ui.cv.icon(icon, sw.x + 12, sw.y + 8, 2, t.red);
        ui.cv.dot_mark(R::new(sw.x + 8, sw.bottom() - 9, 22, 3), fg);
        ui.text_in(PX, R::new(r.x + 58, r.y + 10, r.w - 68, 20), name, if on { t.text_hi } else { t.text });
        ui.text_in(PX, R::new(r.x + 58, r.y + 30, r.w - 68, 18), desc, t.text_faint);
        ui.zone(r, act, Cur::Pointer);
    }
    y += 72;
    // палитры-пресеты по пять в ряд
    y = title(ui, b.x, y, b.w, "палитра");
    let pw = (b.w - 4 * 8) / 5;
    for (i, p) in PRESETS.iter().enumerate() {
        let r = R::new(b.x + i as i32 % 5 * (pw + 8), y + i as i32 / 5 * 46, pw, 40);
        let (on, hov) = (s.accent.is_empty() && s.palette == p.id, ui.hover(r));
        ui.cv.pxbox(r, &BoxStyle::new(if on { t.surface_hi } else { t.surface }, if on { t.red } else if hov { t.ember } else { t.border }).shadow(2));
        let c = crate::gfx::C(0xff000000 | p.accent);
        ui.cv.pxbox(R::new(r.x + 8, r.y + 8, 24, 24), &BoxStyle::new(c, c.lerp(crate::theme::WHITE, 0.3)).bevel(true));
        ui.text_in(PX, R::new(r.x + 40, r.y, r.w - 46, r.h), p.name, if on { t.text_hi } else { t.text_dim });
        ui.zone(r, Act::SPreset(i), Cur::Pointer);
    }
    y += PRESETS.len().div_ceil(5) as i32 * 46 + 4;
    let ph = if s.wall_skwd && s.wall_skwd_colors { "палитру ведёт skwd-wall" } else { "акцент берётся из картинки" };
    ui.toggle(R::new(b.x, y, b.w, 40), "палитра из обоев", ph, s.wall_accent, Act::SWall("accent"));
}

pub fn wall(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let pv = R::new(b.x, b.y, 440, 276);
    crate::wall::preview(ui, st, pv);
    let (rx, rw) = (pv.right() + 16, b.right() - pv.right() - 16);
    let mut y = b.y + 2;
    ui.button(R::new(rx, y, rw, 34), "выбрать картинку…", "folder", Tone::Primary, false, true, Act::SWall("pick"));
    y += 42;
    ui.button(R::new(rx, y, rw, 34), "узор из палитры", "image", Tone::Plain, false, crate::wall::own(s).is_some(), Act::SWall("reset"));
    y += 48;
    ui.toggle(R::new(rx, y, rw, 40), "палитра из обоев", "цвет — из картинки", s.wall_accent, Act::SWall("accent"));
    y += 46;
    ui.toggle(R::new(rx, y, rw, 40), "иероглиф на обоях", "в правом нижнем углу", s.wall_kanji, Act::SBool("wall_kanji"));
    y += 46;
    ui.toggle(R::new(rx, y, rw, 40), "строки развёртки", "как старый монитор", s.scanlines, Act::SBool("scanlines"));
    // эффекты внизу одной аккуратной строкой
    let ey = pv.bottom() + 18;
    let half = (b.w - 20) / 2;
    ui.toggle(R::new(b.x, ey, half, 40), "размытие под панелями", "стекло за баром и меню", s.blur_shell, Act::SBool("blur_shell"));
    ui.toggle(R::new(b.x + half + 20, ey, half, 40), "лёгкий режим", "без размытия и анимаций", s.lite, Act::SBool("lite"));
}

pub fn bar(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let cw4 = (b.w - 30) / 4;
    let strip = crate::bar::strip(s) && !s.bar_islands;
    let mut y = b.y;
    pick(ui, R::new(b.x, y, cw4, 132), "полоса", "во всю ширину", strip, Act::WSet("bar_strip"), |ui, r| art_bar(ui, r, 0, &s.bar_pos));
    pick(ui, R::new(b.x + cw4 + 10, y, cw4, 132), "плашка", "уже экрана", !strip && !s.bar_float && !s.bar_islands, Act::WSet("bar_panel"), |ui, r| art_bar(ui, r, 1, &s.bar_pos));
    pick(ui, R::new(b.x + (cw4 + 10) * 2, y, cw4, 132), "плавает", "с отступом", s.bar_float && !s.bar_islands, Act::WSet("bar_float"), |ui, r| art_bar(ui, r, 2, &s.bar_pos));
    pick(ui, R::new(b.x + (cw4 + 10) * 3, y, cw4, 132), "островки", "отдельно", s.bar_islands, Act::WSet("bar_islands"), |ui, r| art_mods(ui, r, 6));
    y += 144;
    // край экрана: четыре кнопки со стрелкой в его сторону
    let qw = (b.w - 30) / 4;
    for (i, ((k, name), icon)) in crate::bar::EDGES.iter().zip(["up", "down", "left", "right"]).enumerate() {
        ui.button(R::new(b.x + i as i32 * (qw + 10), y, qw, 32), name, icon, Tone::Plain, s.bar_pos == *k, true, Act::SPlace("bar_pos", k));
    }
    y += 44;
    // док и режим окон — сразу здесь, без лишних экранов
    let half = (b.w - 16) / 2;
    let cw2 = half;
    y = title(ui, b.x, y, b.w, "окна и док");
    card(ui, R::new(b.x, y, cw2, 64), "tile", "лента окон", "колонки как в niri", !s.stacking, Act::WSet("stack_off"));
    card(ui, R::new(b.x + cw2 + 16, y, cw2, 64), "float", "обычный стол", "плавающие окна с заголовками", s.stacking, Act::WSet("stack_on"));
    y += 74;
    ui.toggle(R::new(b.x, y, half, 40), "показывать док", "закреплённые и открытые окна", s.dock, Act::SBool("dock"));
    let same = |l: &[&str], c: &[&str], r: &[&str]| s.bar_left == l && s.bar_center == c && s.bar_right == r;
    let mlabel = if same(MODS_MIN.0, MODS_MIN.1, MODS_MIN.2) { "минимум" } else if same(MODS_STD.0, MODS_STD.1, MODS_STD.2) { "обычный" } else { "полный" };
    opt_btn(ui, R::new(b.x + half + 16, y + 6, half, 28), "модули бара", mlabel, Act::WSet("mods_cycle"));
}

type Mods = (&'static [&'static str], &'static [&'static str], &'static [&'static str]);
const MODS_FULL: Mods = (&["launcher", "sep", "workspaces", "sep", "mode"], &["tasks"], &["tray", "sep", "net", "kb", "cpu", "ram", "bat", "profile", "sep", "vol", "bright", "sep", "clock", "sep", "control", "settings", "power"]);
const MODS_STD: Mods = (&["launcher", "sep", "workspaces"], &["tasks"], &["tray", "sep", "net", "kb", "vol", "bat", "sep", "clock", "control", "power"]);
const MODS_MIN: Mods = (&["workspaces"], &["clock"], &["tray", "kb", "vol", "bat"]);

/// главные клавиши столбиками; действия без клавиши не показываются
fn keys_grid(ui: &mut Ui, st: &State, b: R, mut y: i32, ids: &[&str]) -> i32 {
    let t = ui.t;
    let half = (b.w - 20) / 2;
    let shown: Vec<&&str> = ids
        .iter()
        .filter(|id| **id != "files" || st.mods_here.files)
        .filter(|id| **id != "shot" || st.mods_here.shot)
        .filter(|id| crate::keys::BINDS.iter().find(|x| x.id == **id).is_some_and(|bd| !crate::keys::key_of(&st.set, bd).is_empty()))
        .collect();
    for (i, id) in shown.iter().enumerate() {
        let Some(bd) = crate::keys::BINDS.iter().find(|x| x.id == **id) else { continue };
        let x = if i % 2 == 0 { b.x } else { b.x + half + 20 };
        let key = crate::keys::key_of(&st.set, bd).replace("Slash", "/");
        let kw = (ui.w(PX, &key) + 16).max(64);
        ui.cv.pxbox(R::new(x, y, kw, 24), &BoxStyle::new(t.code_bg, t.border));
        ui.cv.text_in(ui.f, PX, R::new(x + 8, y, kw - 12, 24), &key, t.text_hi);
        ui.cv.text_in(ui.f, PX, R::new(x + kw + 10, y, half - kw - 10, 24), crate::keys::title_of(bd), t.text);
        if i % 2 == 1 {
            y += 32;
        }
    }
    if shown.len() % 2 == 1 {
        y += 32;
    }
    y
}

pub fn niri(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let Some(w) = &st.welcome else { return };
    let nl = &st.niri_link;
    let half = (b.w - 20) / 2;
    let (lx, rx) = (b.x, b.x + half + 20);
    let mut y = b.y;
    let hypr = crate::compcfg::hypr();
    let intro = if hypr {
        "yami не переписывает конфиг Hyprland: в его начало встаёт одна строка, и всё, что ниже неё, главнее. Конфига нет — yami положит свой стартовый."
    } else {
        "yami не переписывает конфиг niri: в его начало встаёт одна строка include, и всё, что ниже неё, главнее. Конфига нет — yami положит свой стартовый."
    };
    y += ui.wrap(PX, R::new(b.x, y, b.w, 60), intro, t.text_dim, 3) + 12;
    let ver = if hypr {
        (format!("Hyprland {}", crate::hypr::version()).trim().to_string(), t.text_faint)
    } else {
        match crate::niricfg::version() {
            Some((a, v)) if crate::niricfg::too_old() => (crate::tf!("niri {}.{:02}: слишком старый, нужен 25.11 или новее", "niri {}.{:02}: too old, yami needs 25.11 or newer", "niri {}.{:02}: antigo demais, o yami precisa do 25.11 ou mais novo", a, v), t.warn),
            Some((a, v)) => (format!("niri {a}.{v:02}"), t.text_faint),
            None => ("niri ?".to_string(), t.text_faint),
        }
    };
    let (state, c) = if nl.connected {
        (crate::tf!("подключён: {}", "connected: {}", "conectado: {}", yami_px::paths::pretty(&nl.path)), t.ok)
    } else if nl.exists {
        (crate::tf!("не подключён к {}", "not in {}", "fora de {}", yami_px::paths::pretty(&nl.path)), t.warn)
    } else if hypr {
        ("конфига Hyprland пока нет".to_string(), t.warn)
    } else {
        ("конфига niri пока нет".to_string(), t.warn)
    };
    ui.text_in(PX, R::new(lx, y, b.w - 120, 22), &state, c);
    ui.cv.text_in(ui.f, PX, R::new(b.right() - 110, y, 110, 22), &ver.0, ver.1);
    y += 32;
    if nl.connected {
        ui.button(R::new(lx, y, half, 32), "убрать строку yami", "close", Tone::Plain, false, true, Act::WNiri("disconnect"));
    } else {
        ui.button(R::new(lx, y, half, 32), "подключить одной строкой", "plus", Tone::Primary, false, true, Act::WNiri("connect"));
        if nl.exists && !nl.stock {
            ui.button(R::new(rx, y, half, 32), "заменить стартовым yami", "reboot", Tone::Plain, false, true, Act::WNiri("replace"));
        }
    }
    y += 40;
    if nl.exists && !nl.connected && !nl.stock {
        let note = if hypr { "заменить: твой файл уйдёт в копию рядом, hyprland.lua.bak-yami-…" } else { "заменить: твой файл уйдёт в копию рядом, config.kdl.bak-yami-…" };
        y += ui.wrap(PX, R::new(b.x, y, b.w, 20), note, t.text_faint, 1) + 8;
    }
    if !st.niri_note.is_empty() {
        y += ui.wrap(PX, R::new(b.x, y, b.w, 60), &st.niri_note, t.text_dim, 3) + 8;
    }
    y += 6;
    y = title(ui, b.x, y, b.w, if hypr { "другие программы в конфиге Hyprland" } else { "другие программы в конфиге niri" });
    if w.others.is_empty() {
        ui.wrap(PX, R::new(b.x, y, b.w, 22), "конфликтующих баров и уведомлений не найдено", t.text_faint, 1);
        y += 28;
    } else {
        for (i, o) in w.others.iter().enumerate() {
            let what = match o.kind {
                "bar" => "второй бар",
                "shell" => "второй шелл",
                "notif" => "свои уведомления",
                "wall" => "свои обои",
                "idle" => "своё ожидание",
                _ => "",
            };
            ui.cv.text_in(ui.f, PX, R::new(lx, y, 140, 26), o.prog, t.text_hi);
            ui.text_in(PX, R::new(lx + 140, y, b.w - 140 - 150, 26), what, t.text_dim);
            ui.button(R::new(b.right() - 140, y, 140, 26), "не запускать", "stop", Tone::Plain, false, true, Act::WOther(i));
            y += 32;
        }
        y += 6;
    }
    // честные границы yami: перекрашивать ли сторонние программы (или вообще не трогать чужие конфиги)
    y = title(ui, b.x, y, b.w, "границы yami: чужие программы");
    let apps_n = st.set.theme_apps.len();
    let w3 = (b.w - 20) / 3;
    ui.button(R::new(b.x, y, w3, 30), "только шелл", "shield", Tone::Plain, apps_n == 0, true, Act::WSet("restyle_none"));
    ui.button(R::new(b.x + w3 + 10, y, w3, 30), "базовые (GTK/Qt)", "drop", Tone::Plain, apps_n > 0 && apps_n <= 4, true, Act::WSet("restyle_basic"));
    ui.button(R::new(b.x + (w3 + 10) * 2, y, w3, 30), "все программы", "spark", Tone::Plain, apps_n > 4, true, Act::WSet("restyle_all"));
    y += 38;
    ui.wrap(PX, R::new(b.x, y, b.w, 36), "«только шелл» — yami не трогает GTK, Qt, терминалы и браузер; всё настраивается в цвет → программы", t.text_faint, 2);
}

pub fn modules(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let Some(w) = &st.welcome else { return };
    let half = (b.w - 20) / 2;
    let mut y = b.y;
    // поставлен пакетом: выбирать здесь нечего, модули ставит менеджер пакетов
    let packaged = !crate::update::enabled();
    let hint = if packaged { "Стоит то, что поставлено пакетами." } else { "Отмеченные поставятся, снятые уйдут." };
    ui.text_in(PX, R::new(b.x, y, b.w, 20), hint, t.text_dim);
    y += 30;
    for (i, m) in w.mods.iter().enumerate() {
        let x = if i % 2 == 0 { b.x } else { b.x + half + 20 };
        let r = R::new(x, y, half, 40);
        if packaged {
            ui.cv.text_in(ui.f, PX, R::new(r.x, r.y, r.w, 20), m.name, if m.have { t.text_hi } else { t.text_dim });
            ui.text_in(PX, R::new(r.x, r.y + 18, r.w, 20), m.what, t.text_faint);
            if m.have {
                let nw = ui.w(PX, m.name);
                ui.text_in(PX, R::new(r.x + nw + 10, r.y, r.w - nw - 10, 20), "стоит", t.ok);
            }
        } else {
            ui.toggle(r, m.name, m.what, m.want, Act::WMod(i));
            let nw = ui.w(PX, m.name);
            let (tag, c) = match (m.have, m.want) {
                (true, true) => ("стоит", t.ok),
                (false, true) => ("поставится", t.red),
                (true, false) => ("уйдёт", t.warn),
                _ => ("", t.text_faint),
            };
            if !tag.is_empty() {
                let tx = ui.toggle_text() + nw + 10;
                ui.text_in(PX, R::new(r.x + tx, r.y + 2, r.w - tx, 20), tag, c);
            }
        }
        if i % 2 == 1 {
            y += 48;
        }
    }
    if w.mods.len() % 2 == 1 {
        y += 48;
    }
    y += 4;
    install_row(ui, st, w, b, y, half, packaged);
}

/// под модулями: что с установкой сейчас и кнопка
fn install_row(ui: &mut Ui, st: &State, w: &Welcome, b: R, mut y: i32, half: i32, packaged: bool) {
    let t = ui.t;
    if packaged {
        ui.wrap(PX, R::new(b.x, y, b.w, 60), "yami поставлен пакетом: модули ставит менеджер пакетов — пакеты yami-files, yami-view, yami-play, yami-shot, yami-greet", t.text_dim, 3);
        return;
    }
    if !crate::wizinst::can_install() {
        ui.wrap(PX, R::new(b.x, y, b.w, 60), "ставить нечем: нет ни исходников yami, ни git. Каждый модуль ставится и сам: yami-files install", t.warn, 3);
        return;
    }
    let inst = &w.inst;
    if inst.running {
        let (k, n, text) = inst.step.clone().unwrap_or((0, 1, String::new()));
        let cells = 24;
        let cw = (b.w - (cells - 1) * 3) / cells;
        let lit = (k as i32 * cells) / (n.max(1) as i32);
        if ui.cv.style.smooth {
            // гладкий вид: сплошная полоса, а не клетки
            let bar = R::new(b.x, y + 2, b.w, 6);
            ui.cv.dot_mark(bar, t.border);
            if k > 0 {
                let done = (b.w as i64 * k as i64 / n.max(1) as i64).clamp(6, b.w as i64) as i32;
                ui.cv.dot_mark(R::new(bar.x, bar.y, done, bar.h), t.red);
            }
        } else {
            for i in 0..cells {
                ui.cv.fill(R::new(b.x + i * (cw + 3), y, cw, 10), if i < lit { t.red } else { t.border });
            }
        }
        y += 18;
        ui.cv.text_in(ui.f, PX, R::new(b.x, y, b.w, 20), &format!("[{k}/{n}] {text}"), t.text);
        y += 24;
        for l in inst.lines.iter().rev().take(3).rev() {
            ui.cv.text_in(ui.f, PX, R::new(b.x, y, b.w, 18), l, t.text_faint);
            y += 18;
        }
        return;
    }
    if let Some(e) = &inst.failed {
        y += ui.wrap(PX, R::new(b.x, y, b.w, 60), e, t.warn, 3) + 8;
    } else if inst.done && !w.changed() {
        ui.text_in(PX, R::new(b.x, y, b.w, 22), "готово: модули на месте", t.ok);
        return;
    }
    if !w.changed() {
        ui.wrap(PX, R::new(b.x, y, b.w, 40), "отметь, что поставить или убрать; ход установки виден здесь", t.text_faint, 2);
        return;
    }
    let go = if inst.failed.is_some() { "ещё раз" } else { "применить" };
    if inst.pass && w.needs_root() {
        let f = st.field_focus == Some("w_pass");
        ui.secret(R::new(b.x, y, half, 30), &w.pass, if inst.wrong { "неверный пароль, ещё раз" } else { "пароль sudo — для пакетов" }, f, st.caps, &st.niri.kb_hint(), Act::SField("w_pass"));
        // заперто системой: верный пароль она сейчас тоже отклонит, пробовать незачем
        let wait = match inst.locked {
            Some(Some(at)) => at.checked_duration_since(std::time::Instant::now()).map(|d| d.as_secs() / 60 + 1),
            Some(None) => Some(0),
            None => None,
        };
        ui.button(R::new(b.x + half + 20, y, half, 30), go, "download", Tone::Primary, false, !w.pass.text.is_empty() && wait.is_none(), Act::WInstall);
        y += 38;
        match wait {
            Some(0) => ui.wrap(PX, R::new(b.x, y, b.w, 60), "система заперла вход после неверных паролей и сама не отопрёт: нужен root — faillock --user ИМЯ --reset", t.warn, 3),
            Some(m) => ui.wrap(
                PX,
                R::new(b.x, y, b.w, 60),
                &crate::tf!("было несколько неверных паролей подряд, и система не принимает сейчас даже верный: подожди {} мин", "after several wrong passwords in a row the system refuses even the right one for now: wait {} min", "após várias senhas erradas seguidas o sistema recusa até a certa por enquanto: aguarde {} min", m),
                t.warn,
                3,
            ),
            None if inst.wrong => ui.wrap(PX, R::new(b.x, y, b.w, 40), "справа в поле видно раскладку и Caps Lock: проверь их и набери ещё раз", t.warn, 2),
            None => ui.wrap(PX, R::new(b.x, y, b.w, 40), "пароль уходит только sudo и нигде не сохраняется", t.text_faint, 2),
        };
    } else {
        ui.button(R::new(b.x, y, half, 30), go, "download", Tone::Primary, false, true, Act::WInstall);
        if !inst.sudo && w.needs_root() {
            ui.wrap(PX, R::new(b.x + half + 20, y, half, 40), "sudo нет: пакеты потом одной командой — yami update need", t.text_faint, 2);
        }
    }
}

pub fn done(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let y = title(ui, b.x, b.y + 6, b.w, "что выбрано");
    let y = summary(ui, st, b, y);
    let y = title(ui, b.x, y, b.w, "главные клавиши");
    let y = keys_grid(ui, st, b, y, &["launcher", "settings", "terminal", "files", "clipboard", "shot", "walls", "lock", "overview", "hotkeys", "close", "power"]);
    ui.wrap(PX, R::new(b.x, y + 6, b.w, 40), "все клавиши — в настройках → клавиши; их подсказка в niri — Mod+Shift+/", t.text_faint, 2);
}

/// выборы мастера, у которых в настройках нет своего действия «поставить именно это»
pub fn set(app: &mut App, k: &str) {
    if let Some(l) = k.strip_prefix("level").and_then(|n| n.parse::<usize>().ok()) {
        app.set_pixel_level(l);
        app.look_apply();
        return;
    }
    if let Some(side) = k.strip_prefix("dock_") {
        app.st.set.dock_side = side.into();
        app.settings_changed();
        app.sync_dock();
        return;
    }
    if matches!(k, "stack_on" | "stack_off") {
        if app.st.set.stacking != (k == "stack_on") {
            app.settings_click(&Act::SBool("stacking"));
        }
        return;
    }
    let s = &mut app.st.set;
    let list = |m: &[&str]| m.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let mods = |s: &mut crate::config::Settings, m: Mods| {
        s.bar_left = list(m.0);
        s.bar_center = list(m.1);
        s.bar_right = list(m.2);
    };
    match k {
        "bar_strip" => {
            s.bar_float = false;
            s.bar_islands = false;
            s.bar_width_pc = 100;
        }
        "bar_panel" => {
            s.bar_float = false;
            s.bar_islands = false;
            s.bar_width_pc = 70;
        }
        "bar_float" => {
            s.bar_float = true;
            s.bar_islands = false;
            s.bar_width_pc = 100;
        }
        "bar_islands" => {
            s.bar_islands = true;
            s.bar_float = true;
        }
        "mods_full" => mods(s, MODS_FULL),
        "mods_std" => mods(s, MODS_STD),
        "mods_min" => mods(s, MODS_MIN),
        "mods_cycle" => {
            let same = |m: Mods| s.bar_left == m.0 && s.bar_center == m.1 && s.bar_right == m.2;
            if same(MODS_MIN) {
                mods(s, MODS_STD);
            } else if same(MODS_STD) {
                mods(s, MODS_FULL);
            } else {
                mods(s, MODS_MIN);
            }
        }
        "restyle_none" => {
            s.theme_apps.clear();
            s.cursor = "system".into();
            app.settings_changed();
            app.theme_rerun();
            return;
        }
        "restyle_basic" => {
            s.theme_apps = vec!["gtk".into(), "qt".into(), "kitty".into()];
            app.settings_changed();
            app.theme_rerun();
            return;
        }
        "restyle_all" => {
            s.theme_apps = crate::config::THEME_APPS.iter().map(|a| a.0.to_string()).collect();
            app.settings_changed();
            app.theme_rerun();
            return;
        }
        _ => return,
    }
    app.settings_changed();
}

// ── сцена первого шага ──────────────────────────────────────────────────────

/// клетка сцены, px
const CELL: i32 = 4;

/// рабочий стол yami в миниатюре, клетками палитры: обои, бар, два окна, док. Что в клетке (cx, cy)
/// сетки cols×rows; true — передний план (падает на место), false — обои (проявляются)
fn scene_cell(t: &crate::theme::Theme, cols: i32, rows: i32, cx: i32, cy: i32) -> (crate::gfx::C, bool) {
    let h = (cx as u64).wrapping_mul(0x9e37_79b9) ^ (cy as u64).wrapping_mul(0x85eb_ca6b);
    let h = h ^ (h >> 13);
    // док внизу посередине: значки клетками 2×2
    let (dx0, dx1) = (cols / 2 - 16, cols / 2 + 16);
    if cy >= rows - 4 && cy < rows - 1 && cx >= dx0 && cx < dx1 {
        let ix = (cx - dx0 - 2).rem_euclid(6);
        let icon = cy == rows - 3 && cx > dx0 + 1 && cx < dx1 - 2 && ix < 2;
        let k = (cx - dx0 - 2) / 6;
        let c = [t.red, t.glow, t.ember, t.text_dim, t.ok][k.clamp(0, 4) as usize];
        return (if icon { c } else { t.panel }, true);
    }
    // окно справа (плавающее, поверх): график столбиками
    let (bx0, bx1, by0, by1) = (cols * 52 / 100, cols * 94 / 100, 7, rows - 7);
    if cx >= bx0 && cx < bx1 && cy >= by0 && cy < by1 {
        if cx == bx0 || cx == bx1 - 1 || cy == by0 || cy == by1 - 1 {
            return (t.border, true);
        }
        if cy == by0 + 1 {
            return (if cx == bx0 + 2 { t.red } else if cx > bx1 - 6 && cx % 2 == 0 { t.text_faint } else { t.surface_hi }, true);
        }
        let col = cx - bx0 - 3;
        let bar = (((col as u64).wrapping_mul(2_654_435_761) >> 7) % 9) as i32 + 2;
        let top = by1 - 3 - bar;
        if col >= 0 && cx < bx1 - 3 && col % 3 != 2 && cy >= top && cy < by1 - 2 {
            return (if cy == top { t.glow } else { t.red.lerp(t.surface, 0.25) }, true);
        }
        return (t.surface, true);
    }
    // окно слева: заголовок, строки текста
    let (ax0, ax1, ay0, ay1) = (cols * 6 / 100, cols * 56 / 100, 5, rows - 5);
    if cx >= ax0 && cx < ax1 && cy >= ay0 && cy < ay1 {
        if cx == ax0 || cx == ax1 - 1 || cy == ay0 || cy == ay1 - 1 {
            return (t.border, true);
        }
        if cy == ay0 + 1 {
            return (if cx == ax0 + 2 { t.red } else { t.surface_hi }, true);
        }
        let line = cy - ay0 - 3;
        if line >= 0 && line % 2 == 0 && line < 14 {
            let len = 8 + (((line as u64).wrapping_mul(0x2545_f491) >> 5) % 22) as i32;
            if cx > ax0 + 2 && cx < ax0 + 3 + len {
                return (if line == 0 { t.red } else { t.text_faint }, true);
            }
        }
        return (t.surface, true);
    }
    // бар: меню, столы, часы
    if cy < 3 {
        let lit = cy == 1 && ((2..5).contains(&cx) || cx == 7 || cx == 10 || cx == 13 || (cols - 11..cols - 3).contains(&cx) || (cx > cols - 22 && cx < cols - 13 && cx % 3 == 0));
        let c = if !lit {
            t.panel
        } else if cx < 5 || cx == 7 {
            t.red
        } else {
            t.text_dim
        };
        return (c, true);
    }
    // обои: от фона к тону акцента, Байер 4×4; редкие звёзды наверху
    let level = ((cy - 3) * 17 / (rows - 3).max(1)) as u8;
    let lower = yami_px::gfx::BAYER[(cy & 3) as usize][(cx & 3) as usize] < level;
    if !lower && cy < rows / 2 && h.is_multiple_of(71) {
        return (t.text_faint, false);
    }
    (if lower { t.red.lerp(t.bg, 0.72) } else { t.bg.lerp(t.panel, 0.6) }, false)
}

/// сцена: обои проявляются вразброс, остальное падает на место волной слева направо (~2 с), потом
/// стоит и кадров не просит. Без анимаций — сразу целиком
fn hero(ui: &mut Ui, st: &State, r: R) {
    let t = ui.t;
    let (cols, rows) = (r.w / CELL, r.h / CELL);
    let speed = 230.0 / st.set.anim_ms("windows").max(1.0);
    let el = match &st.welcome {
        Some(w) if st.set.anim() => w.since.elapsed().as_secs_f32() * speed,
        _ => 99.0,
    };
    let fr = R::new(r.x, r.y, cols * CELL, rows * CELL);
    ui.cv.pxbox(R::new(fr.x - 2, fr.y - 2, fr.w + 4, fr.h + 4), &BoxStyle::new(t.bg, t.border).shadow(2));
    ui.cv.push_clip(fr);
    let mut moving = false;
    for cy in 0..rows {
        // приземлившиеся клетки строки — отрезками одного цвета
        let mut run: Option<(i32, crate::gfx::C)> = None;
        for cx in 0..=cols {
            let mut here = None;
            if cx < cols {
                let (c, front) = scene_cell(&t, cols, rows, cx, cy);
                let jit = (((cx as u64 * 31 + cy as u64 * 17) * 2_654_435_761) >> 9) % 100;
                let d = if front { 0.45 + cx as f32 / cols as f32 * 0.8 + jit as f32 / 100.0 * 0.3 } else { jit as f32 / 100.0 * 0.55 };
                let k = ((el - d) / if front { 0.35 } else { 0.12 }).clamp(0.0, 1.0);
                if k <= 0.0 {
                    moving = true;
                } else if k < 1.0 {
                    moving = true;
                    let e = 1.0 - (1.0 - k).powi(3);
                    let drop = if front { (6 + (jit % 9) as i32) as f32 * (1.0 - e) } else { 0.0 };
                    let y = fr.y + cy * CELL - (drop * CELL as f32).round() as i32;
                    ui.cv.fill(R::new(fr.x + cx * CELL, y, CELL, CELL), c.alpha(if front { 1.0 } else { k }));
                } else {
                    here = Some(c);
                }
            }
            match (run, here) {
                (Some((_, rc)), Some(c)) if rc == c => {}
                _ => {
                    if let Some((x0, rc)) = run {
                        ui.cv.fill(R::new(fr.x + x0 * CELL, fr.y + cy * CELL, (cx - x0) * CELL, CELL), rc);
                    }
                    run = here.map(|c| (cx, c));
                }
            }
        }
    }
    ui.cv.pop_clip();
    if moving {
        ui.anim = true;
    }
}

/// итог мастера: что выбрано, коротко, плашками
fn summary(ui: &mut Ui, st: &State, b: R, y: i32) -> i32 {
    let t = ui.t;
    let s = &st.set;
    let pal = PRESETS.iter().find(|p| p.id == s.palette).map(|p| crate::i18n::tr(p.name).to_string()).unwrap_or_else(|| s.accent.clone());
    let wall = if s.wallpaper.is_empty() { crate::i18n::tr("пиксельные").to_string() } else { std::path::Path::new(&s.wallpaper).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() };
    let side = |v: &str| crate::i18n::tr(match v { "bottom" => "снизу", "left" => "слева", "right" => "справа", _ => "сверху" }).to_string();
    let dock = if s.dock { side(&s.dock_side) } else { crate::i18n::tr("нет").to_string() };
    let mods = st.welcome.as_ref().map(|w| w.mods.iter().filter(|m| m.have).count()).unwrap_or(0);
    let rows: [(&str, &str, String); 7] = [
        ("eye", "стиль", crate::i18n::tr(if s.preset == "plain" { "гладкий" } else { "пиксельный" }).to_string()),
        ("moon", "тема", crate::i18n::tr(if s.light { "светлая" } else { "тёмная" }).to_string()),
        ("drop", "палитра", pal),
        ("image", "обои", wall),
        ("menu", "бар", side(&s.bar_pos)),
        ("grid", "док", dock),
        ("folder", "программы", mods.to_string()),
    ];
    let (mut x, mut y) = (b.x, y);
    for (icon, what, val) in rows {
        let w = 34 + ui.w(PX, what) + 8 + ui.f.width(PX, &val).min(150);
        if x + w > b.right() {
            x = b.x;
            y += 32;
        }
        let r = R::new(x, y, w, 26);
        ui.cv.pxbox(r, &BoxStyle::new(t.surface, t.border));
        ui.cv.icon(icon, r.x + 8, r.y + 6, 2, t.red);
        let lw = ui.text_in(PX, R::new(r.x + 26, r.y, r.w - 30, r.h), what, t.text_faint);
        ui.cv.text_in(ui.f, PX, R::new(r.x + 34 + lw, r.y, r.w - 38 - lw, r.h), &val, t.text_hi);
        x += w + 8;
    }
    y + 36
}
