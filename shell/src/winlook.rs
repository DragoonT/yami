// Вид окон (settings → windows): рамка или обводка, её цвета, тень и прозрачность неактивных окон.
// Одни настройки — три композитора: niri получает строки rules.kdl, Hyprland — часть look и живые цвета
// через IPC (hypr_borders.rs), sway — команды по IPC и только по просьбе (swayLook): его вид — дело его
// конфига. Пока всё по умолчанию, цвета рамок красит палитра (colors.kdl), и здесь о них ни строки.

use crate::app::{App, State};
use crate::config::Settings;
use crate::gfx::{C, R};
use crate::settings::{cycle, num_btn, opt_btn, title};
use crate::theme::Theme;
use crate::ui::{Act, Cur, Tone, Ui};
use yami_px::font::PX;

/// вид рамки: у всех окон; только у окна в фокусе, снаружи (focus-ring); никакой
pub const FRAMES: &[(&str, &str)] = &[("border", "рамка у всех окон"), ("ring", "только у активного"), ("off", "без рамки")];
pub const COLORS: &[(&str, &str)] = &[("accent", "акцент"), ("bright", "яркий"), ("deep", "тёмный"), ("text", "текст"), ("line", "линия")];
pub const IDLE: &[(&str, &str)] = &[("line", "линия"), ("deep", "тёмный акцент"), ("none", "не видна")];
pub const SHADOWS: &[(&str, &str)] = &[("off", "нет"), ("pixel", "пиксельная"), ("soft", "мягкая")];
pub const CENTER: &[(&str, &str)] = &[("never", "не двигать"), ("overflow", "если не влезает"), ("always", "всегда в центре")];
/// ширина новой колонки niri, % экрана; 0 — какую попросит программа
pub const COLUMNS: &[i32] = &[0, 33, 50, 67, 100];
/// прозрачность неактивных в base.kdl: с ней же сверяемся, писать ли своё правило
pub const IDLE_OPACITY: i32 = 97;
/// кино и картинки не просвечивают и без фокуса: сквозь них видно обои (#88)
pub const SOLID: &str = "yami-play, yami-view, mpv, vlc, org.gnome.Showtime, imv, swayimg";

const TERM_ANGLE: i32 = 45;

pub fn sanitize(s: &mut Settings) {
    let one = |v: &mut String, list: &[(&str, &str)]| {
        if !list.iter().any(|x| x.0 == v) {
            *v = list[0].0.into();
        }
    };
    one(&mut s.win_frame, FRAMES);
    one(&mut s.win_frame_idle, IDLE);
    one(&mut s.win_shadow, SHADOWS);
    one(&mut s.win_center, CENTER);
    match crate::theme::parse_hex(&s.win_frame_color) {
        Some(h) if !COLORS.iter().any(|x| x.0 == s.win_frame_color) => s.win_frame_color = format!("#{:06x}", h & 0xff_ffff),
        _ => one(&mut s.win_frame_color, COLORS),
    }
    s.win_idle_opacity = s.win_idle_opacity.clamp(40, 100);
    if !COLUMNS.contains(&s.win_column) {
        s.win_column = 50;
    }
}

/// рамка, какой её рисует композитор
pub struct Frame {
    pub width: i32,
    /// у активного окна: один цвет или два — тогда переход между ними
    pub active: Vec<C>,
    /// у остальных; прозрачный — рамки не видно
    pub idle: C,
}

pub fn frame(s: &Settings, t: &Theme) -> Frame {
    let solid = |c: C| C(c.0 | 0xff00_0000);
    let main = solid(match s.win_frame_color.as_str() {
        "bright" => t.ember,
        "deep" => t.blood,
        "text" => t.text,
        "line" => t.border,
        "accent" => t.red,
        hex => crate::theme::parse_hex(hex).map(C).unwrap_or(t.red),
    });
    let idle = match s.win_frame_idle.as_str() {
        "none" => C(0),
        "deep" => solid(t.blood),
        _ => solid(t.border),
    };
    Frame {
        width: if s.win_frame == "off" { 0 } else { s.num("win_border") },
        active: if s.win_frame_fade { vec![main, solid(main.lerp(t.bg, 0.7))] } else { vec![main] },
        idle: if s.win_frame == "ring" { C(0) } else { idle },
    }
}

/// цвета — как у палитры: рамки тогда красит она сама
fn stock_colors(s: &Settings) -> bool {
    s.win_frame_color == "accent" && s.win_frame_idle == "line" && !s.win_frame_fade
}

fn hexa(c: C) -> String {
    format!("#{:06x}{:02x}", c.0 & 0xff_ffff, c.a())
}

// ─── niri ──────────────────────────────────────────────────────────────────

/// строки внутрь `layout { … }` файла rules.kdl
pub fn niri_layout(s: &Settings, l: &mut Vec<String>) {
    let w = s.num("win_border");
    let kind = if w == 0 { "off" } else { s.win_frame.as_str() };
    let colors = |l: &mut Vec<String>| {
        let f = frame(s, &s.theme());
        match f.active[..] {
            [a, b] => l.push(format!("        active-gradient from=\"{}\" to=\"{}\" angle={TERM_ANGLE}", hexa(a), hexa(b))),
            _ => l.push(format!("        active-color \"{}\"", hexa(f.active[0]))),
        }
        l.push(format!("        inactive-color \"{}\"", hexa(f.idle)));
    };
    match kind {
        "border" => {
            if stock_colors(s) {
                l.push(format!("    border {{ on; width {w}; }}"));
            } else {
                // узел border у niri в одном layout один
                l.push("    border {".into());
                l.push("        on".into());
                l.push(format!("        width {w}"));
                colors(l);
                l.push("    }".into());
            }
        }
        "ring" => {
            l.push("    border { off; }".into());
            l.push("    focus-ring {".into());
            l.push("        on".into());
            l.push(format!("        width {w}"));
            colors(l);
            l.push("    }".into());
        }
        _ => l.push("    border { off; }".into()),
    }
    match s.win_shadow.as_str() {
        // жёсткая, как под панелями шелла: сдвиг без размытия
        "pixel" => l.push("    shadow { on; softness 0; spread 0; offset x=4 y=4; color \"#00000073\"; }".into()),
        "soft" => l.push("    shadow { on; softness 24; spread 2; offset x=0 y=6; color \"#00000080\"; }".into()),
        _ => {}
    }
    match s.win_center.as_str() {
        "overflow" => l.push("    center-focused-column \"on-overflow\"".into()),
        "always" => l.push("    center-focused-column \"always\"".into()),
        _ => {}
    }
    match s.win_column {
        50 => {}
        0 => l.push("    default-column-width {}".into()),
        33 => l.push("    default-column-width { proportion 0.33333; }".into()),
        67 => l.push("    default-column-width { proportion 0.66667; }".into()),
        p => l.push(format!("    default-column-width {{ proportion {:.2}; }}", p as f32 / 100.0)),
    }
}

/// правила niri: прозрачность неактивных и программы, которые не просвечивают никогда
pub fn niri_rules(s: &Settings, l: &mut Vec<String>) {
    if s.win_idle_opacity != IDLE_OPACITY {
        l.push("// inactive windows (settings → windows)".into());
        for x in ["window-rule {".into(), "    match is-active=false".into(), format!("    opacity {:.2}", s.win_idle_opacity as f32 / 100.0), "}".into(), String::new()] {
            l.push(x);
        }
    }
    let solid = crate::games::id_regexes(&s.solid_apps);
    if s.win_idle_opacity < 100 && !solid.is_empty() {
        l.push("// never see-through, focused or not (settings → windows)".into());
        l.push("window-rule {".into());
        for re in solid {
            l.push(format!("    match app-id=r#\"{re}\"# is-active=false"));
        }
        l.push("    opacity 1.0".into());
        l.push("}".into());
        l.push(String::new());
    }
}

// ─── Hyprland ──────────────────────────────────────────────────────────────

/// живые цвета рамок: [активная, остальные]; None — вернуть те, что были до нас
pub fn hypr_colors(s: &Settings, t: &Theme) -> Option<[Vec<u32>; 2]> {
    let ours = s.theme_apps.iter().any(|a| a == "hyprland") || !stock_colors(s) || s.win_frame == "ring";
    ours.then(|| {
        let f = frame(s, t);
        [f.active.iter().map(|c| c.0).collect(), vec![f.idle.0]]
    })
}

/// тень и прозрачность неактивных: отдельной частью после общего вида
pub fn hypr_look(s: &Settings, lua: bool) -> String {
    let op = if s.lite { 1.0 } else { s.win_idle_opacity as f32 / 100.0 };
    let shadow = match s.win_shadow.as_str() {
        "pixel" => Some((4, true, (4, 4), "rgba(00000073)")),
        "soft" => Some((24, false, (0, 6), "rgba(00000080)")),
        _ => None,
    };
    if lua {
        // каждая часть — своим pcall: незнакомое версии Hyprland имя не уносит с собой остальное
        let mut t = format!("pcall(hl.config, {{ decoration = {{ inactive_opacity = {op:.2} }} }})\n");
        t += &match shadow {
            Some((range, sharp, (x, y), c)) => format!(
                "pcall(hl.config, {{ decoration = {{ shadow = {{ enabled = true, range = {range}, sharp = {sharp}, color = \"{c}\" }} }} }})\npcall(hl.config, {{ decoration = {{ shadow = {{ offset = {{ {x}, {y} }} }} }} }})\n"
            ),
            None => "pcall(hl.config, { decoration = { shadow = { enabled = false } } })\n".into(),
        };
        return t;
    }
    let shadow = match shadow {
        Some((range, sharp, (x, y), c)) => format!("enabled = true\n        range = {range}\n        sharp = {sharp}\n        offset = {x} {y}\n        color = {c}"),
        None => "enabled = false".into(),
    };
    format!("decoration {{\n    inactive_opacity = {op:.2}\n    shadow {{\n        {shadow}\n    }}\n}}\n")
}

// ─── sway ──────────────────────────────────────────────────────────────────

/// команды sway: отступы, рамка и её цвета. Отступ от края у sway складывается с промежутком, поэтому к
/// нему идёт разница (бывает и отрицательной); тени и прозрачности неактивных у sway нет
pub fn sway_cmd(s: &Settings, t: &Theme, floats: bool) -> String {
    let g = s.num("win_gap");
    let mut c = format!("gaps inner {g}; gaps inner all set {g}; ");
    for (side, k) in [("left", "win_left"), ("right", "win_right"), ("top", "win_top"), ("bottom", "win_bottom")] {
        let v = s.num(k) - g;
        c += &format!("gaps {side} {v}; gaps {side} all set {v}; ");
    }
    let f = frame(s, t);
    let w = f.width;
    c += &format!("default_border pixel {w}; [tiling] border pixel {w}; ");
    // плавающие в режиме «стол» — с заголовком: их рамку ставит titles.rs
    if floats {
        c += &format!("default_floating_border pixel {w}; [floating] border pixel {w}; ");
    }
    // цвета: рамка заголовка, его фон, текст, указатель стороны, рамка окна
    for (k, c1) in [("focused", f.active[0]), ("focused_inactive", f.idle), ("unfocused", f.idle)] {
        let (line, bg, fg) = if k == "focused" { (c1, t.panel, t.text_hi) } else { (t.border, t.bg.lerp(t.panel, 0.5), t.text_dim) };
        let h = |c: C| format!("#{:06x}", c.0 & 0xff_ffff);
        c += &format!("client.{k} {} {} {} {} {}; ", h(line), h(bg), h(fg), hexa(c1), hexa(c1));
    }
    c
}

impl App {
    /// вид окон sway — по тумблеру: послать, что изменилось. После перечитывания конфига sway забывает
    /// присланное (sway::reloaded), выключенный тумблер возвращает его конфиг
    pub fn sync_sway_look(&mut self) {
        if self.st.niri.comp != crate::comp::Comp::Sway {
            return;
        }
        let again = crate::sway::reloaded();
        if again {
            crate::displays::sway_sync(true);
        }
        let cmd = if self.st.set.sway_look { sway_cmd(&self.st.set, &self.st.t, !(self.st.niri.stacking && self.st.set.titlebars)) } else { String::new() };
        if cmd == self.sway_look && !again {
            return;
        }
        let run = if cmd.is_empty() {
            if self.sway_look.is_empty() {
                return;
            }
            "reload".to_string()
        } else {
            cmd.clone()
        };
        self.sway_look = cmd;
        // шапки «стола» красим поверх заново
        self.sway_deco.clear();
        let _ = std::thread::Builder::new().name("sway-look".into()).spawn(move || crate::sway::run(&run));
    }

    /// выбор значения из ряда на вкладке; false — ключ не наш
    pub(crate) fn win_look_cycle(&mut self, k: &str) -> bool {
        let s = &mut self.st.set;
        match k {
            "win_frame" => s.win_frame = cycle(FRAMES, &s.win_frame).into(),
            "win_frame_idle" => s.win_frame_idle = cycle(IDLE, &s.win_frame_idle).into(),
            "win_shadow" => s.win_shadow = cycle(SHADOWS, &s.win_shadow).into(),
            "win_center" => s.win_center = cycle(CENTER, &s.win_center).into(),
            "win_column" => s.win_column = crate::settings::step_in(COLUMNS, s.win_column),
            "win_hex_apply" => {
                let v = self.st.win_hex.text.trim().to_string();
                if crate::theme::parse_hex(&v).is_none() {
                    return true;
                }
                s.win_frame_color = v;
                s.sanitize();
                self.st.field_focus = None;
            }
            "solid_apply" => {
                s.solid_apps = self.st.solid_field.text.trim().to_string();
                s.sanitize();
                self.st.field_focus = None;
            }
            _ => match k.strip_prefix("win_color_").filter(|c| COLORS.iter().any(|x| x.0 == *c)) {
                Some(c) => s.win_frame_color = c.into(),
                None => return false,
            },
        }
        self.settings_changed();
        true
    }
}

// ─── вкладка ───────────────────────────────────────────────────────────────

fn label<'a>(list: &[(&'a str, &'a str)], id: &str) -> &'a str {
    list.iter().find(|x| x.0 == id).unwrap_or(&list[0]).1
}

/// два окна так, как они встанут на экране: отступы, углы, рамка, тень, прозрачность — вполовину
fn preview(ui: &mut Ui, s: &Settings, r: R, sway: bool) {
    let t = ui.t;
    ui.cv.fill(r, t.border);
    let desk = r.inset(1);
    // «обои» — клетки двух тонов: на них видны и тень, и прозрачность
    ui.cv.fill(desk, t.blood.lerp(t.bg, 0.45));
    let mut y = desk.y;
    while y < desk.bottom() {
        let mut x = desk.x + (y - desk.y) / 8 % 2 * 8;
        while x < desk.right() {
            ui.cv.fill(R::new(x, y, 8, 8).inter(&desk), t.bg.lerp(t.blood, 0.25));
            x += 16;
        }
        y += 8;
    }
    let bar = R::new(desk.x, desk.y, desk.w, 8);
    ui.cv.fill(bar, t.panel);
    let k = |key: &str| s.num(key) / 2;
    let area = R::new(desk.x + k("win_left"), bar.bottom() + k("win_top"), desk.w - k("win_left") - k("win_right"), desk.h - bar.h - k("win_top") - k("win_bottom"));
    let ww = (area.w - k("win_gap")) / 2;
    if ww < 20 || area.h < 12 {
        return;
    }
    let f = frame(s, &t);
    let rad = if sway { 0 } else { k("win_radius") };
    ui.cv.push_clip(desk);
    for (i, on) in [(0, true), (1, false)] {
        let w = R::new(area.x + i * (ww + k("win_gap")), area.y, ww, area.h);
        // толщину рамки не делим: тонкую было бы не разглядеть
        let ring = s.win_frame == "ring";
        let tile = if ring { w.inset(-f.width) } else { w };
        if !sway {
            match s.win_shadow.as_str() {
                "pixel" => ui.cv.rounded(R::new(w.x + 4, w.y + 4, w.w, w.h), rad, C(0x7300_0000)),
                "soft" => {
                    for d in (1..=6).rev() {
                        ui.cv.rounded(R::new(w.x - d, w.y - d + 3, w.w + 2 * d, w.h + 2 * d), rad + d, C(0x1400_0000));
                    }
                }
                _ => {}
            }
        }
        let line = if on { f.active[0] } else { f.idle };
        if f.width > 0 && line.a() > 0 {
            ui.cv.rounded(tile, if rad > 0 { rad + f.width } else { 0 }, line);
            if let (true, [_, b]) = (on, &f.active[..]) {
                // переход — ступенями слева направо, как его видно на рамке
                for n in 1..8 {
                    let x = tile.x + tile.w * n / 8;
                    ui.cv.push_clip(R::new(x, tile.y, tile.right() - x, tile.h));
                    ui.cv.rounded(tile, if rad > 0 { rad + f.width } else { 0 }, line.lerp(*b, n as f32 / 7.0));
                    ui.cv.pop_clip();
                }
            }
        }
        let body = if ring || f.width == 0 { w } else { w.inset(f.width) };
        let see = if on || sway || s.lite { 1.0 } else { s.win_idle_opacity as f32 / 100.0 };
        ui.cv.rounded(body, rad, C(t.surface.0 | 0xff00_0000).alpha(see));
        let c = if on { t.text } else { t.text_faint };
        for (n, part) in [0.5, 0.75, 0.35].into_iter().enumerate() {
            let q = R::new(body.x + 8, body.y + 8 + n as i32 * 8, ((body.w - 16) as f32 * part) as i32, 3);
            if q.bottom() < body.bottom() - 4 {
                ui.cv.fill(q, c.alpha(0.6 * see));
            }
        }
    }
    ui.cv.pop_clip();
}

/// отступы, рамка, тень, прозрачность; возвращает низ
pub fn section(ui: &mut Ui, st: &State, b: R, mut y: i32) -> i32 {
    let s = &st.set;
    let t = ui.t;
    let sway = st.niri.comp == crate::comp::Comp::Sway;
    let half = (b.w - 20) / 2;
    let right = b.x + half + 20;
    if sway {
        y = title(ui, b.x, y, b.w, "вид окон sway");
        ui.toggle(R::new(b.x, y, b.w, 40), "настраивать окна из yami", "выкл — отступы, рамки и цвета из твоего конфига sway", s.sway_look, Act::SBool("sway_look"));
        y += 50;
        if !s.sway_look {
            return y;
        }
    }
    y = title(ui, b.x, y, b.w, "отступы и углы");
    preview(ui, s, R::new(b.x, y, b.w, 112), sway);
    y += 122;
    let cw = (b.w - 24) / 3;
    let nums = [("win_left", "слева"), ("win_right", "справа"), ("win_gap", "между"), ("win_top", "сверху"), ("win_bottom", "снизу"), ("win_radius", "углы")];
    for (i, (k, l)) in nums.into_iter().filter(|(k, _)| !sway || *k != "win_radius").enumerate() {
        let i = i as i32;
        num_btn(ui, R::new(b.x + i % 3 * (cw + 12), y + i / 3 * 32, cw, 26), l, s.num(k), k);
    }
    y += 64;
    if !sway {
        let corners = if s.num("win_radius") == 0 { "углы прямые, как пиксели" } else { "игры и окна на весь экран — с прямыми углами" };
        ui.text_in(PX, R::new(b.x, y, b.w, 20), corners, t.text_faint);
        y += 24;
    }
    y += 6;

    y = title(ui, b.x, y, b.w, "рамка и подсветка окна");
    opt_btn(ui, R::new(b.x, y, half, 26), "рамка", label(FRAMES, &s.win_frame), Act::SCycle("win_frame"));
    if s.win_frame != "off" {
        num_btn(ui, R::new(right, y, half, 26), "толщина рамки", s.num("win_border"), "win_border");
        y += 38;
        let f = frame(s, &t);
        // образцы: щелчок — цвет рамки активного окна
        ui.text_in(PX, R::new(b.x, y, 130, 28), "цвет активного", t.text_dim);
        let mut x = b.x + 136;
        const ACTS: [&str; 5] = ["win_color_accent", "win_color_bright", "win_color_deep", "win_color_text", "win_color_line"];
        for ((id, name), act) in COLORS.iter().zip(ACTS) {
            let r = R::new(x, y, 28, 28);
            let c = [("accent", t.red), ("bright", t.ember), ("deep", t.blood), ("text", t.text), ("line", t.border)].iter().find(|c| c.0 == *id).map_or(t.red, |c| c.1);
            let on = s.win_frame_color == *id;
            ui.cv.pxbox(r, &crate::gfx::BoxStyle::new(C(c.0 | 0xff00_0000), if on { t.text_hi } else if ui.hover(r) { t.red } else { t.border }));
            ui.note(name, "", r);
            ui.zone(r, Act::SCycle(act), Cur::Pointer);
            x += 34;
        }
        let own = s.win_frame_color.starts_with('#');
        if own {
            ui.cv.pxbox(R::new(x, y, 28, 28), &crate::gfx::BoxStyle::new(f.active[0], t.text_hi));
        }
        x += 38;
        let focused = st.field_focus == Some("win_hex");
        ui.field(R::new(x, y - 1, 120, 30), &st.win_hex, if own { &s.win_frame_color } else { "#rrggbb" }, focused, false, Act::SField("win_hex"));
        ui.button(R::new(b.right() - 120, y + 1, 120, 26), "применить", "check", Tone::Plain, false, true, Act::SCycle("win_hex_apply"));
        y += 40;
        if s.win_frame == "border" {
            opt_btn(ui, R::new(b.x, y, half, 26), "у остальных окон", label(IDLE, &s.win_frame_idle), Act::SCycle("win_frame_idle"));
        } else {
            ui.text_in(PX, R::new(b.x, y, half, 26), "остальные окна — без рамки", t.text_faint);
        }
        // sway красит рамку одним цветом
        if !sway {
            ui.toggle(R::new(right, y - 6, half, 38), "переход цвета", "от яркого угла к тёмному", s.win_frame_fade, Act::SBool("win_frame_fade"));
        }
    }
    y += 40;
    if sway {
        return y;
    }

    y = title(ui, b.x, y, b.w, "тень и прозрачность");
    opt_btn(ui, R::new(b.x, y + 6, half, 26), "тень окна", label(SHADOWS, &s.win_shadow), Act::SCycle("win_shadow"));
    ui.slider(R::new(right, y, half, 40), "непрозрачность неактивных", (s.win_idle_opacity - 40) as f32 / 60.0, &format!("{}%", s.win_idle_opacity), 60, Act::SSlider("win_idle_opacity", 40.0, 100.0, 60));
    y += 50;
    if s.win_idle_opacity < 100 {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "эти программы не просвечивают и без фокуса: видео и картинки", t.text_dim);
        y += 26;
        let pick = crate::comp::niri();
        let focused = st.field_focus == Some("solid_apps");
        ui.field(R::new(b.x, y, b.w - if pick { 300 } else { 130 }, 30), &st.solid_field, if s.solid_apps.is_empty() { "app-id через запятую" } else { &s.solid_apps }, focused, false, Act::SField("solid_apps"));
        ui.button(R::new(b.right() - if pick { 290 } else { 120 }, y + 2, 120, 26), "применить", "check", Tone::Primary, false, true, Act::SCycle("solid_apply"));
        if pick {
            ui.button(R::new(b.right() - 160, y + 2, 160, 26), "выбрать окно", "window", Tone::Plain, false, true, Act::SolidPick);
        }
        y += 40;
    }
    if crate::comp::niri() && !s.stacking {
        y = title(ui, b.x, y, b.w, "лента");
        opt_btn(ui, R::new(b.x, y, half, 26), "окно в фокусе", label(CENTER, &s.win_center), Act::SCycle("win_center"));
        let col = if s.win_column == 0 { "сама программа".to_string() } else { format!("{}%", s.win_column) };
        opt_btn(ui, R::new(right, y, half, 26), "ширина нового окна", &col, Act::SCycle("win_column"));
        y += 40;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(f: impl FnOnce(&mut Settings)) -> Settings {
        let mut s = Settings::default();
        f(&mut s);
        s.sanitize();
        s
    }
    fn kdl(s: &Settings) -> String {
        s.fx_kdl(0, false)
    }

    #[test]
    fn stock_look_leaves_colours_to_the_palette() {
        let k = kdl(&Settings::default());
        assert!(k.contains("border { on; width 2; }"), "{k}");
        for no in ["active-color", "active-gradient", "focus-ring {\n", "shadow { on", "center-focused-column", "is-active=false\n    opacity 0.97"] {
            assert!(!k.contains(no), "{no}: {k}");
        }
        // кино не просвечивает без всякой настройки (#88)
        assert!(k.contains(r##"match app-id=r#"^mpv$"# is-active=false"##), "{k}");
    }

    #[test]
    fn frame_kinds() {
        let k = kdl(&set(|s| s.win_frame = "ring".into()));
        assert!(k.contains("border { off; }") && k.contains("focus-ring {") && k.contains("inactive-color \"#00000000\""), "{k}");
        let k = kdl(&set(|s| s.win_frame = "off".into()));
        assert!(k.contains("border { off; }") && !k.contains("focus-ring {\n"), "{k}");
        let k = kdl(&set(|s| {
            s.win_frame_color = "#ABCDEF".into();
            s.win_frame_fade = true;
        }));
        assert!(k.contains("active-gradient from=\"#abcdefff\""), "{k}");
        assert_eq!(k.split("\n}").find(|p| p.contains("layout {")).unwrap().matches("border {").count(), 1, "one border node per layout: {k}");
    }

    #[test]
    fn opacity_and_the_solid_list() {
        let k = kdl(&set(|s| s.win_idle_opacity = 100));
        assert!(k.contains("opacity 1.00") && !k.contains("never see-through"), "{k}");
        let k = kdl(&set(|s| {
            s.win_idle_opacity = 5;
            s.solid_apps = "firefox, \"; spawn".into();
        }));
        assert!(k.contains("opacity 0.40") && k.contains("^firefox$") && !k.contains("\"; spawn"), "{k}");
        assert!(k.find("opacity 0.40") < k.find("^firefox$"), "the general rule comes before the exceptions");
    }

    #[test]
    fn unknown_values_fall_back() {
        let s = set(|s| {
            s.win_frame = "x\"".into();
            s.win_frame_color = "red; spawn".into();
            s.win_shadow = "huge".into();
            s.win_column = 7;
        });
        assert_eq!((s.win_frame.as_str(), s.win_frame_color.as_str(), s.win_shadow.as_str(), s.win_column), ("border", "accent", "off", 50));
    }

    #[test]
    fn sway_edges_are_relative_to_the_gap() {
        let t = Settings::default().theme();
        let c = sway_cmd(&set(|s| { s.win_gap = 10; s.win_left = 4; }), &t, true);
        assert!(c.contains("gaps inner all set 10; ") && c.contains("gaps left all set -6; "), "{c}");
        assert!(c.contains("[floating] border pixel 2"), "{c}");
        assert!(!sway_cmd(&Settings::default(), &t, false).contains("floating"));
    }
}
