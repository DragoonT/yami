// Виджеты рабочего стола: свой слой bottom (над обоями, под окнами). Каждый — со своими
// настройками (вид графика, анимация, размер, цвет, подложка…): ПКМ по виджету или
// настройки → виджеты. В режиме расстановки таскаются мышью: видимая часть липнет к краям монитора,
// кресту посередине, барам, соседям и сетке GRID (snap, из yami-lite; с Shift — свободно), сетка — своя
// поверхность под ними (SKind::EditGrid, draw_grid).

use crate::app::{App, SKind, State};
use crate::clock::{local_now, RU_DAY_FULL, RU_MON, RU_MON_NOM};
use crate::config::Widget;
use crate::font::{self, PX};
use crate::gfx::{BoxStyle, C, R};
use crate::menu::{MAct, MItem, MenuState};
use crate::theme::{Theme, WHITE};
use crate::ui::{Act, Cur, Tone, Ui};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;

pub const KINDS: &[(&str, &str)] = &[("clock", "часы"), ("graph", "график"), ("net", "сеть"), ("media", "музыка"), ("scene", "сцена"), ("viz", "спектр"), ("cal", "календарь"), ("weather", "погода"), ("bt", "bluetooth"), ("phone", "телефон"), ("script", "скрипт")];
pub const SOURCES: &[(&str, &str)] = &[("cpu", "процессор"), ("ram", "память"), ("swap", "подкачка"), ("temp", "температура"), ("gpu", "видеокарта")];
pub const STYLES: &[(&str, &str)] = &[("bars", "столбики"), ("line", "линия"), ("blocks", "клетки"), ("wave", "волна"), ("dots", "точки")];
/// обложка у виджетов музыки: своя или общая
pub const COVERS: &[(&str, &str)] = &[("", "как в настройках музыки"), ("sharp", "чёткая"), ("vinyl", "пластинка"), ("disc", "кружок"), ("cubes", "кубики")];
pub const ANIMS: &[(&str, &str)] = &[("scroll", "бегущий"), ("rise", "рост"), ("flicker", "мерцание"), ("none", "без анимации")];
pub const SIZES: &[(&str, &str)] = &[("s", "маленький"), ("m", "средний"), ("l", "большой")];
pub const COLORS: &[(&str, &str)] = &[
    ("accent", "акцент"),
    ("bright", "яркий"),
    ("text", "белый"),
    ("ok", "зелёный"),
    ("warn", "жёлтый"),
    ("wall", "из обоев"),
    ("rose", "розовый"),
    ("pink", "фуксия"),
    ("violet", "фиолет"),
    ("cyan", "голубой"),
    ("mint", "мятный"),
];
pub const ALIGNS: &[(&str, &str)] = &[("left", "слева"), ("center", "по центру"), ("right", "справа")];
pub const CLOCK_STYLES: &[(&str, &str)] = &[
    ("digits", "цифры"),
    ("stack", "в два ряда"),
    ("outline", "контур"),
    ("day", "день"),
    ("analog", "стрелки"),
    ("arc", "шкала"),
];
pub const PLATE_SHAPES: &[(&str, &str)] = &[("square", "прямые"), ("round", "мягкие"), ("line", "полоса")];
pub const PLATE_TONES: &[(&str, &str)] = &[("glass", "стекло"), ("solid", "плотная"), ("tint", "в тон"), ("clear", "рамка")];
pub const PLATE_SHADOWS: &[(&str, &str)] = &[("hard", "резкая"), ("soft", "мягкая"), ("none", "нет")];

/// виджет слушает звук
pub fn plays(kind: &str) -> bool {
    matches!(kind, "media" | "scene" | "viz")
}

/// виды рисунка: у музыки — визуализаторы, у датчиков — графики
pub fn styles(kind: &str) -> &'static [(&'static str, &'static str)] {
    if plays(kind) { crate::viz::STYLES } else { STYLES }
}

pub fn layouts(kind: &str) -> &'static [(&'static str, &'static str)] {
    if kind == "scene" { crate::scene::LAYOUTS } else { crate::player::LAYOUTS }
}

/// раскладка виджета; неизвестная — первая
pub fn layout(w: &Widget) -> &'static str {
    let l = layouts(&w.kind);
    l.iter().find(|x| x.0 == w.layout).unwrap_or(&l[0]).0
}

pub fn name_of(list: &[(&'static str, &'static str)], id: &str) -> &'static str {
    list.iter().find(|x| x.0 == id).map(|x| x.1).unwrap_or("?")
}

/// цвет виджета: системный, из палитры или произвольный #RRGGBB
pub fn color(t: &Theme, c: &str) -> C {
    if let Some(rgb) = crate::theme::parse_hex(c) {
        return C::hex(rgb);
    }
    match c {
        "bright" => t.ember,
        "ok" => t.ok,
        "warn" => t.warn,
        "text" => t.text,
        "wall" => t.red.lerp(t.ember, 0.35),
        "rose" => C::hex(0xf43f5e),
        "pink" => C::hex(0xec4899),
        "violet" => C::hex(0xa855f7),
        "cyan" => C::hex(0x38bdf8),
        "mint" => C::hex(0x34d399),
        _ => t.red,
    }
}

/// быстрый акцентный цвет текущих обоев (самый насыщенный тон на сетке 24×16, 0 аллокаций)
pub(crate) fn wall_dominant(img: &crate::gfx::Img) -> Option<u32> {
    if img.w <= 0 || img.h <= 0 || img.px.is_empty() {
        return None;
    }
    let sx = (img.w / 24).max(1) as usize;
    let sy = (img.h / 16).max(1) as usize;
    let (mut best_rgb, mut best_score) = (0u32, -1.0f32);
    for y in (0..img.h as usize).step_by(sy) {
        for x in (0..img.w as usize).step_by(sx) {
            let p = img.px[y * img.w as usize + x];
            let (r, g, b) = (((p >> 16) & 255) as f32, ((p >> 8) & 255) as f32, (p & 255) as f32);
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let sat = if mx > 1.0 { (mx - mn) / mx } else { 0.0 };
            let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
            // избегаем совсем чёрных и пересвеченных белых тонов
            let score = sat * (1.0 - (luma - 0.55).abs() * 1.6);
            if score > best_score {
                best_score = score;
                best_rgb = p & 0x00ff_ffff;
            }
        }
    }
    (best_score > 0.15).then_some(best_rgb)
}

/// цвет виджета с учётом доминирующего цвета текущих обоев (для варианта "wall")
pub fn color_for(st: &State, t: &Theme, c: &str) -> C {
    if c == "wall" {
        if let Some(img) = &st.wall {
            if let Some(rgb) = wall_dominant(img) {
                return C::hex(rgb);
            }
        }
    }
    color(t, c)
}

/// безопасный минимальный размер виджета (без учёта тени +4)
pub fn min_size(w: &Widget) -> (i32, i32) {
    match w.kind.as_str() {
        "clock" => (152, 72),
        "cal" => (216, 200),
        "media" => match layout(w) {
            "poster" => (150, 190),
            "strip" => (300, 56),
            _ => (260, 100),
        },
        "scene" => (320, 112),
        "viz" => (80, 40),
        "weather" => (192, 84),
        "graph" | "net" => (160, 72),
        _ => (160, 64),
    }
}

pub fn preset_size(w: &Widget) -> (i32, i32) {
    let k = match w.size.as_str() {
        "s" => 0,
        "l" => 2,
        _ => 1,
    };
    let (a, b, c) = match w.kind.as_str() {
        "clock" => ((260, 100), (360, 128), (540, 190)),
        "graph" | "net" => ((220, 96), (300, 124), (440, 180)),
        "media" => match layout(w) {
            "poster" => ((200, 264), (260, 324), (340, 404)),
            "strip" => ((420, 60), (560, 72), (720, 88)),
            _ => ((340, 124), (440, 152), (560, 196)),
        },
        "scene" => ((460, 148), (680, 220), (920, 300)),
        "viz" => ((280, 90), (460, 140), (760, 220)),
        "cal" => ((236, 220), (280, 252), (350, 316)),
        "weather" => ((230, 96), (300, 150), (390, 176)),
        "bt" => ((230, 76), (300, 120), (380, 164)),
        "phone" => ((230, 64), (300, 112), (380, 150)),
        "script" => ((220, 64), (300, 110), (400, 160)),
        _ => ((200, 100), (300, 140), (400, 200)),
    };
    [a, b, c][k]
}

pub fn size_of(w: &Widget) -> (i32, i32) {
    let (pw, ph) = preset_size(w);
    let (mw, mh) = min_size(w);
    let ww = if w.w > 0 { w.w.clamp(mw, 1600) } else { pw };
    let hh = if w.h > 0 { w.h.clamp(mh, 1000) } else { ph };
    (ww + 4, hh + 4)
}

pub fn set_opt(w: &mut Widget, key: &str, val: &str) {
    let (mw, mh) = min_size(w);
    match key {
        // у другой раскладки другие пропорции: свой размер ей не подходит
        "layout" => {
            w.layout = val.into();
            w.w = 0;
            w.h = 0;
        }
        "cover" => w.cover = val.into(),
        "source" => w.source = val.into(),
        "style" => w.style = val.into(),
        "anim" => w.anim = val.into(),
        "size" => {
            w.size = val.into();
            w.w = 0;
            w.h = 0;
        }
        "size_auto" => {
            w.w = 0;
            w.h = 0;
        }
        "w_delta" => {
            let d: i32 = val.parse().unwrap_or(0);
            let base = if w.w > 0 { w.w } else { preset_size(w).0 };
            w.w = (base + d).clamp(mw, 1600);
        }
        "h_delta" => {
            let d: i32 = val.parse().unwrap_or(0);
            let base = if w.h > 0 { w.h } else { preset_size(w).1 };
            w.h = (base + d).clamp(mh, 1000);
        }
        "color" => w.color = val.into(),
        "align" => w.align = val.into(),
        "clock_style" => w.clock_style = val.into(),
        "plate_shape" => w.plate_shape = val.into(),
        "plate_tone" => w.plate_tone = val.into(),
        "plate_shadow" => w.plate_shadow = val.into(),
        "opacity" => {
            if let Ok(v) = val.parse::<f32>() {
                w.opacity = v.clamp(0.2, 1.0);
            }
        }
        "depth_behind" => {
            w.depth_behind = match val {
                "1" | "true" => true,
                "0" | "false" => false,
                _ => !w.depth_behind,
            };
            // часы за объектом — по умолчанию без подложки, чтобы персонаж перекрывал сами цифры
            if w.depth_behind && val == "1" {
                w.frame = false;
            }
        }
        "frame" => w.frame = !w.frame,
        "label" => w.label = !w.label,
        "seconds" => w.seconds = !w.seconds,
        "date" => w.date = !w.date,
        "on" => w.on = !w.on,
        _ => {}
    }
}

/// живое меню виджета: секции, чипы, размер W×H, стиль циферблата, глубина, подложка (не закрывается при правках)
pub fn widget_menu(w: &Widget) -> Vec<MItem> {
    let id = w.id;
    let pick = |key: &'static str, list: &[(&'static str, &'static str)], cur: &str| -> Vec<MItem> {
        list.iter().map(|(v, n)| MItem::new(n, "", MAct::Widget(id, key, v.to_string())).check(*v == cur).keep()).collect()
    };
    let mut items = vec![];
    match w.kind.as_str() {
        "graph" => {
            items.push(MItem::head("график"));
            items.push(MItem::sub(&crate::tf!("источник: {}", "source: {}", "origem: {}", crate::i18n::tr(name_of(SOURCES, &w.source))), "chart", pick("source", SOURCES, &w.source)));
            items.push(MItem::sub(&crate::tf!("вид: {}", "style: {}", "estilo: {}", crate::i18n::tr(name_of(STYLES, &w.style))), "grid", pick("style", STYLES, &w.style)));
            items.push(MItem::sub(&crate::tf!("анимация: {}", "animation: {}", "animação: {}", crate::i18n::tr(name_of(ANIMS, &w.anim))), "eye", pick("anim", ANIMS, &w.anim)));
        }
        "net" => {
            items.push(MItem::head("сеть"));
            items.push(MItem::sub(&crate::tf!("вид: {}", "style: {}", "estilo: {}", crate::i18n::tr(name_of(STYLES, &w.style))), "grid", pick("style", STYLES, &w.style)));
            items.push(MItem::sub(&crate::tf!("анимация: {}", "animation: {}", "animação: {}", crate::i18n::tr(name_of(ANIMS, &w.anim))), "eye", pick("anim", ANIMS, &w.anim)));
        }
        k if plays(k) => {
            items.push(MItem::head("музыка"));
            if k != "viz" {
                let l = layouts(k);
                items.push(MItem::sub(&crate::tf!("раскладка: {}", "layout: {}", "disposição: {}", crate::i18n::tr(name_of(l, layout(w)))), "grid", pick("layout", l, layout(w))));
                items.push(MItem::sub(&crate::tf!("обложка: {}", "cover: {}", "capa: {}", crate::i18n::tr(name_of(COVERS, &w.cover))), "image", pick("cover", COVERS, &w.cover)));
            }
            let l = crate::viz::STYLES;
            items.push(MItem::sub(&crate::tf!("визуализатор: {}", "visualizer: {}", "visualizador: {}", crate::i18n::tr(name_of(l, &w.style))), "music", pick("style", l, &w.style)));
        }
        "script" => {
            let names: Vec<MItem> = crate::plugins::scripts().into_iter().map(|n| MItem::new(&n, "", MAct::Widget(id, "source", n.clone())).check(n == w.source).keep()).collect();
            if !names.is_empty() {
                items.push(MItem::sub(&crate::tf!("скрипт: {}", "script: {}", "script: {}", if w.source.is_empty() { "—" } else { &w.source }), "term", names));
            }
        }
        "clock" => {
            items.push(MItem::head("циферблат"));
            items.push(MItem::sub(
                &crate::tf!("вид: {}", "style: {}", "estilo: {}", crate::i18n::tr(name_of(CLOCK_STYLES, &w.clock_style))),
                "clock",
                pick("clock_style", CLOCK_STYLES, &w.clock_style),
            ));
            if w.clock_style != "analog" {
                items.push(MItem::new(&crate::tf!("шрифт: {}", "font: {}", "fonte: {}", crate::dialfont::shown(&w.clock_font)), "text", MAct::DialFont(id)));
            }
            items.push(MItem::chips(
                "слой",
                vec![
                    ("спереди".into(), MAct::Widget(id, "depth_behind", "0".into()), !w.depth_behind),
                    ("за объектом".into(), MAct::Widget(id, "depth_behind", "1".into()), w.depth_behind),
                ],
            ));
            items.push(MItem::new("обвести объект…", "lasso", MAct::MaskEdit));
            items.push(MItem::chips(
                "край",
                vec![
                    ("←".into(), MAct::Widget(id, "align", "left".into()), w.align == "left"),
                    ("•".into(), MAct::Widget(id, "align", "center".into()), w.align == "center"),
                    ("→".into(), MAct::Widget(id, "align", "right".into()), w.align == "right"),
                ],
            ));
            items.push(MItem::new("секунды", "", MAct::Widget(id, "seconds", String::new())).check(w.seconds).keep());
            items.push(MItem::new("дата", "", MAct::Widget(id, "date", String::new())).check(w.date).keep());
        }
        _ => {}
    }

    items.push(MItem::head("размер"));
    let custom_sz = w.w > 0 || w.h > 0;
    items.push(MItem::chips(
        "пресет",
        vec![
            ("S".into(), MAct::Widget(id, "size", "s".into()), !custom_sz && w.size == "s"),
            ("M".into(), MAct::Widget(id, "size", "m".into()), !custom_sz && w.size == "m"),
            ("L".into(), MAct::Widget(id, "size", "l".into()), !custom_sz && w.size == "l"),
        ],
    ));
    let (cw, ch) = size_of(w);
    let mut w_chips = vec![
        ("−".into(), MAct::Widget(id, "w_delta", "-32".into()), false),
        ("+".into(), MAct::Widget(id, "w_delta", "32".into()), false),
    ];
    if custom_sz {
        w_chips.push(("авто".into(), MAct::Widget(id, "size_auto", String::new()), false));
    }
    items.push(MItem::chips(&crate::tf!("ширина {}", "width {}", "largura {}", cw - 4), w_chips));
    items.push(MItem::chips(
        &crate::tf!("высота {}", "height {}", "altura {}", ch - 4),
        vec![
            ("−".into(), MAct::Widget(id, "h_delta", "-24".into()), false),
            ("+".into(), MAct::Widget(id, "h_delta", "24".into()), false),
        ],
    ));

    items.push(MItem::head("вид"));
    let col_name = if crate::theme::parse_hex(&w.color).is_some() { w.color.as_str() } else { crate::i18n::tr(name_of(COLORS, &w.color)) };
    items.push(MItem::sub(&crate::tf!("цвет: {}", "color: {}", "cor: {}", col_name), "image", pick("color", COLORS, &w.color)));
    items.push(MItem::chips(
        "видимость",
        vec![
            ("50%".into(), MAct::Widget(id, "opacity", "0.5".into()), (w.opacity - 0.5).abs() < 0.12),
            ("75%".into(), MAct::Widget(id, "opacity", "0.75".into()), (w.opacity - 0.75).abs() < 0.12),
            ("100%".into(), MAct::Widget(id, "opacity", "1.0".into()), w.opacity >= 0.9),
        ],
    ));
    items.push(MItem::new("подложка", "", MAct::Widget(id, "frame", String::new())).check(w.frame).keep());
    if w.frame {
        items.push(MItem::chips(
            "форма",
            PLATE_SHAPES.iter().map(|(k, n)| ((*n).to_string(), MAct::Widget(id, "plate_shape", (*k).to_string()), w.plate_shape == *k)).collect(),
        ));
        items.push(MItem::chips(
            "фон",
            PLATE_TONES.iter().map(|(k, n)| ((*n).to_string(), MAct::Widget(id, "plate_tone", (*k).to_string()), w.plate_tone == *k)).collect(),
        ));
        items.push(MItem::chips(
            "тень",
            PLATE_SHADOWS.iter().map(|(k, n)| ((*n).to_string(), MAct::Widget(id, "plate_shadow", (*k).to_string()), w.plate_shadow == *k)).collect(),
        ));
    }
    if matches!(w.kind.as_str(), "graph" | "net" | "media" | "viz") {
        items.push(MItem::new("подпись", "", MAct::Widget(id, "label", String::new())).check(w.label).keep());
    }
    items.push(MItem::sep());
    items.push(MItem::new("расставить и размер", "drag", MAct::WidgetEdit));
    items.push(MItem::new("дублировать", "grid", MAct::WidgetDup(id)));
    items.push(MItem::new("спрятать", "eye", MAct::Widget(id, "on", String::new())));
    items.push(MItem::new("убрать совсем", "trash", MAct::WidgetDel(id)).danger());
    items
}

// ── погода и скрипт (#6) ────────────────────────────────────────────────────
/// погода на столе: значок, температура, что за погода и где; средний и большой — ещё дни
fn weather(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let t = ui.t;
    let Some(wt) = crate::weather::ready(st) else {
        let msg = crate::weather::status(st, "погода: город — в настройках → службы → сеть");
        ui.cv.icon("cloud", r.x, r.y + 2, 2, t.text_faint);
        ui.wrap(PX, R::new(r.x + 22, r.y, r.w - 22, r.h), &msg, t.text_faint, 3);
        return;
    };
    let (cell, face) = match w.size.as_str() {
        "s" => (4, font::px(32)),
        "l" => (7, font::px(64)),
        _ => (5, font::px(48)),
    };
    ui.cv.icon(crate::weather::icon(wt.code, wt.day), r.x, r.y + 4, cell, c);
    let x = r.x + cell * 7 + 12;
    let tw = ui.cv.text(ui.f, face, x, r.y, &crate::weather::deg(wt.temp), t.text);
    let tx = x + tw + 12;
    ui.text_in(PX, R::new(tx, r.y + 2, r.right() - tx, 18), crate::weather::text(wt.code), t.text_dim);
    ui.cv.text_in(ui.f, PX, R::new(tx, r.y + 22, r.right() - tx, 18), &wt.place, t.text_faint);
    let n = match w.size.as_str() {
        "s" => 0,
        "l" => 5,
        _ => 4,
    }
    .min(wt.days.len());
    if n == 0 {
        return;
    }
    let y = r.bottom() - 54;
    let cw = r.w / n as i32;
    for (i, d) in wt.days.iter().take(n).enumerate() {
        let b = R::new(r.x + i as i32 * cw, y, cw, 54);
        ui.text_center(PX, R::new(b.x, b.y, b.w, 16), crate::weather::day_name(i, d), t.text_dim);
        ui.cv.icon(crate::weather::icon(d.code, true), b.x + b.w / 2 - 7, b.y + 18, 2, c);
        ui.cv.text_center(ui.f, PX, R::new(b.x, b.y + 36, b.w, 16), &format!("{} {}", crate::weather::deg(d.hi), crate::weather::deg(d.lo)), t.text_faint);
    }
}

/// bluetooth на столе (#36): подключённые устройства с зарядом; щелчок — настройки → bluetooth
fn bt(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let t = ui.t;
    let s = &st.bt;
    ui.zone(r, Act::BtSettings, Cur::Pointer);
    let on: Vec<&crate::net::BtDev> = s.devices.iter().filter(|d| d.connected).collect();
    let head = if !s.present { "нет адаптера".to_string() } else if !s.powered { crate::i18n::tr("выключен").to_string() } else if on.is_empty() { crate::i18n::tr("ничего не подключено").to_string() } else { crate::tf!("подключено {}", "{} connected", "{} conectados", on.len()) };
    ui.cv.icon("bt", r.x, r.y + 2, 2, if on.is_empty() { t.text_faint } else { c });
    ui.text_in(PX, R::new(r.x + 22, r.y, r.w - 22, 18), &head, t.text_dim);
    let n = match w.size.as_str() {
        "s" => 1,
        "l" => 4,
        _ => 3,
    };
    let mut y = r.y + 26;
    for d in on.into_iter().take(n) {
        if y + 20 > r.bottom() {
            break;
        }
        ui.cv.icon(d.icon7(), r.x, y + 3, 2, c);
        let right = if d.battery.is_some() { 70 } else { 0 };
        ui.text_in(PX, R::new(r.x + 22, y, r.w - 22 - right, 20), &d.name, t.text);
        if let Some(p) = d.battery {
            let col = if p <= 15 { t.warn } else { c };
            ui.cv.battery(r.right() - 66, y + 3, 2, p as f32 / 100.0, t.text_dim, col, t.surface_hi.lerp(t.border, 0.45));
            ui.text_right(PX, R::new(r.right() - 40, y, 40, 20), &format!("{p}%"), t.text_dim);
        }
        y += 26;
    }
}

/// вывод скрипта из ~/.config/yami/scripts на столе: значок и строки текста (как модуль бара,
/// «\n» в JSON-поле text — новая строка); click — по щелчку
fn script(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let t = ui.t;
    let p = st.plugins.shown.get(&format!("x:{}", w.source));
    let Some(p) = p.filter(|p| !p.text.is_empty() || !p.icon.is_empty()) else {
        let msg = if w.source.is_empty() { crate::i18n::tr("скрипт не выбран: настройки виджета → скрипт").to_string() } else { crate::tf!("{}: ждёт вывода", "{}: waiting for output", "{}: aguardando saída", w.source) };
        ui.cv.icon("term", r.x, r.y + 2, 2, t.text_faint);
        ui.wrap(PX, R::new(r.x + 22, r.y, r.w - 22, r.h), &msg, t.text_faint, 3);
        return;
    };
    let (cell, face) = match w.size.as_str() {
        "s" => (2, PX),
        "l" => (4, crate::font::PX24),
        _ => (3, PX),
    };
    let col = if p.color.is_empty() { c } else { crate::plugins::color(&t, &p.color) };
    let icon = !p.icon.is_empty() && crate::gfx::icon7(&p.icon).is_some();
    let x = if icon {
        ui.cv.icon(&p.icon, r.x, r.y + 2, cell, col);
        r.x + cell * 7 + 10
    } else {
        r.x
    };
    let lh = ui.f.line(face) + 4;
    let mut y = r.y;
    for (i, l) in p.text.lines().enumerate() {
        if y + lh > r.bottom() + 4 {
            break;
        }
        ui.cv.text_in(ui.f, face, R::new(x, y, r.right() - x, lh), l, if i == 0 { col } else { t.text_dim });
        y += lh;
    }
    if !p.click.is_empty() {
        ui.zone(r, Act::Plug(p.click.clone()), Cur::Pointer);
    }
}

// ── графики ─────────────────────────────────────────────────────────────────
/// график по точкам 0..1 (старые слева). phase 0..1 — доля секунды до следующей точки.
#[allow(clippy::too_many_arguments)]
pub fn graph(ui: &mut Ui, r: R, data: &[f32], style: &str, anim: &str, phase: f32, c: C, mirror_c: Option<(&[f32], C)>) {
    if ui.cv.style.smooth {
        return graph_smooth(ui, r, data, style, anim, phase, c, mirror_c);
    }
    let t = ui.t;
    let col = match style {
        "line" | "dots" => 3,
        "blocks" => 6,
        _ => 4,
    };
    let n = (r.w / col) as usize + 2;
    let pts: Vec<f32> = data.iter().rev().take(n).rev().copied().collect();
    // бегущий график: сдвиг на долю столбца, по 2 px
    let shift = if anim == "scroll" { ((phase * col as f32 / 2.0).floor() as i32) * 2 } else { 0 };
    // рост: свежая точка вырастает ступенями
    let grow = if anim == "rise" { ((phase * 3.0).ceil() / 3.0).min(1.0) } else { 1.0 };
    let cnt = pts.len();
    let base = r.bottom();
    ui.cv.push_clip(r);
    // сетка: редкие точки
    for gy in (r.y..r.bottom()).step_by(8) {
        for gx in (r.x..r.right()).step_by(8) {
            ui.cv.fill(R::new(gx, gy, 1, 1), t.border.fade(0.5));
        }
    }
    let x_of = |i: usize| r.right() - ((cnt - i) as i32) * col - shift + col;
    let val = |i: usize| -> f32 {
        let v = pts[i].clamp(0.0, 1.0);
        if i + 1 == cnt && grow < 1.0 && i > 0 {
            pts[i - 1] + (v - pts[i - 1]) * grow
        } else {
            v
        }
    };
    let mut prev_y: Option<i32> = None;
    for i in 0..cnt {
        let x = x_of(i);
        let v = val(i);
        let newest = i + 1 == cnt;
        let mut cc = c;
        if anim == "flicker" {
            // CRT: свежий столбец вспыхивает, старые тлеют
            let age = (cnt - i) as f32 / cnt as f32;
            cc = c.lerp(t.bg, age * 0.55);
            if newest && (phase * 6.0) as i32 % 2 == 0 {
                cc = t.ember;
            }
        } else if newest {
            cc = c.lerp(WHITE, 0.25);
        }
        let h = (v * r.h as f32).round() as i32;
        match style {
            "line" => {
                let y = base - h.max(1);
                ui.cv.fill(R::new(x, y - 1, col, 2), cc);
                if let Some(py) = prev_y {
                    let (a, b) = (py.min(y), py.max(y));
                    ui.cv.fill(R::new(x, a - 1, 2, b - a + 2), cc);
                }
                // заливка под линией — шахматкой
                for yy in (y + 2..base).step_by(2) {
                    let off = if (yy / 2) % 2 == 0 { 0 } else { 1 };
                    for xx in (x + off..x + col).step_by(2) {
                        ui.cv.fill(R::new(xx, yy, 1, 1), cc.fade(0.35));
                    }
                }
                prev_y = Some(y);
            }
            "dots" => {
                let y = base - h.max(2);
                ui.cv.fill(R::new(x, y, 2, 2), cc);
            }
            "blocks" => {
                let cells = (h / 5).max(if v > 0.01 { 1 } else { 0 });
                for k in 0..cells {
                    let cy = base - (k + 1) * 5;
                    let top = k + 1 == cells;
                    ui.cv.fill(R::new(x, cy + 1, col - 1, 4), if top { cc.lerp(WHITE, 0.2) } else { cc.fade(0.85) });
                }
            }
            "wave" => {
                let mid = r.y + r.h / 2;
                let hh = (h / 2).max(1);
                ui.cv.fill(R::new(x, mid - hh, col - 1, hh * 2), cc.fade(0.85));
                ui.cv.fill(R::new(x, mid - hh, col - 1, 1), cc.lerp(WHITE, 0.3));
            }
            _ => {
                if h > 0 {
                    ui.cv.fill(R::new(x, base - h, col - 1, h), cc.fade(0.8));
                    ui.cv.fill(R::new(x, base - h, col - 1, 2.min(h)), cc.lerp(WHITE, 0.3));
                }
            }
        }
    }
    // вторая серия (сеть: отдача) — контуром поверх
    if let Some((d2, c2)) = mirror_c {
        let p2: Vec<f32> = d2.iter().rev().take(n).rev().copied().collect();
        let cnt2 = p2.len();
        let mut py: Option<i32> = None;
        for (i, val) in p2.iter().enumerate() {
            let x = r.right() - ((cnt2 - i) as i32) * col - shift + col;
            let y = base - (val.clamp(0.0, 1.0) * r.h as f32).round().max(1.0) as i32;
            ui.cv.fill(R::new(x, y - 1, col, 2), c2);
            if let Some(p) = py {
                let (a, b) = (p.min(y), p.max(y));
                ui.cv.fill(R::new(x, a - 1, 2, b - a + 2), c2);
            }
            py = Some(y);
        }
    }
    ui.cv.pop_clip();
    ui.cv.fill(R::new(r.x, r.bottom(), r.w, 1), t.border);
}

/// тот же график гладкого вида: линия без ступенек с тающей заливкой, скруглённые столбики, сдвиг без шага
#[allow(clippy::too_many_arguments)]
fn graph_smooth(ui: &mut Ui, r: R, data: &[f32], style: &str, anim: &str, phase: f32, c: C, mirror_c: Option<(&[f32], C)>) {
    let t = ui.t;
    let col = match style {
        // вся история — во всю ширину: на широком графике слева не остаётся пустого места
        "line" => (r.w as f32 / (crate::sys::HIST - 2) as f32).max(3.0),
        "blocks" => 7.0,
        _ => 5.0,
    };
    let n = (r.w as f32 / col) as usize + 3;
    let shift = if anim == "scroll" { phase * col } else { 0.0 };
    let tail = |d: &[f32]| -> Vec<f32> { d[d.len().saturating_sub(n)..].iter().map(|v| v.clamp(0.0, 1.0)).collect() };
    let mut pts = tail(data);
    let cnt = pts.len();
    if anim == "rise" && cnt > 1 {
        pts[cnt - 1] = pts[cnt - 2] + (pts[cnt - 1] - pts[cnt - 2]) * phase.min(1.0);
    }
    let blink = anim == "flicker" && (phase * 6.0) as i32 % 2 == 0;
    ui.cv.push_clip(r);
    for q in 1..4 {
        ui.cv.fill(R::new(r.x, r.y + r.h * q / 4, r.w, 1), t.border.fade(0.35));
    }
    // линия целиком внутри рамки: половина толщины сверху и снизу
    let line = |d: &[f32]| -> Vec<(f32, f32)> {
        let len = d.len();
        d.iter().enumerate().map(|(i, v)| (r.right() as f32 - (len - 1 - i) as f32 * col - shift + col, r.bottom() as f32 - 1.0 - v * (r.h - 2) as f32)).collect()
    };
    if style == "line" {
        let p = line(&pts);
        ui.cv.area(&p, r.bottom() as f32, c.fade(0.4));
        ui.cv.stroke(&p, 1.6, if blink { t.ember } else { c });
    } else {
        for (i, v) in pts.iter().enumerate() {
            let x = (r.right() as f32 - (cnt - i) as f32 * col - shift + col).round() as i32;
            let w = col as i32 - if style == "dots" { 2 } else { 1 };
            let h = (v * r.h as f32).round() as i32;
            let age = (cnt - i) as f32 / cnt as f32;
            let cc = match anim {
                "flicker" if blink && i + 1 == cnt => t.ember,
                "flicker" => c.lerp(t.bg, age * 0.55),
                _ => c,
            };
            match style {
                "dots" => ui.cv.dot_mark(R::new(x, r.bottom() - h.max(w), w, w), cc),
                "blocks" => {
                    let cells = (h / 5).max(i32::from(*v > 0.01));
                    for k in 0..cells {
                        ui.cv.rounded(R::new(x, r.bottom() - (k + 1) * 5 + 1, w, 4), 1, if k + 1 == cells { cc } else { cc.fade(0.75) });
                    }
                }
                "wave" => {
                    let hh = (h / 2).max(1);
                    ui.cv.rounded(R::new(x, r.y + r.h / 2 - hh, w, hh * 2), 2, cc.fade(0.9));
                }
                // низ столбика уходит под обрезку: скруглён только верх
                _ if h > 0 => ui.cv.rounded(R::new(x, r.bottom() - h, w, h + 4), 2, cc.fade(0.9)),
                _ => {}
            }
        }
    }
    if let Some((d2, c2)) = mirror_c {
        ui.cv.stroke(&line(&tail(d2)), 1.4, c2);
    }
    ui.cv.pop_clip();
    ui.cv.fill(R::new(r.x, r.bottom(), r.w, 1), t.border);
}

fn panel(ui: &mut Ui, w: &Widget, r: R, c: C) {
    let t = ui.t;
    if !w.frame {
        return;
    }
    let bg = match w.plate_tone.as_str() {
        "solid" => t.panel,
        "tint" => t.panel.lerp(c, 0.16).alpha(0.88),
        "clear" => C(0),
        _ => t.glass_bg(),
    };
    let border = if w.plate_tone == "tint" { c.fade(0.65) } else { t.border };
    let sh = match w.plate_shadow.as_str() {
        "none" => 0,
        "soft" => 2,
        _ => 4,
    };
    let mut style = BoxStyle::new(bg, border).shadow(sh);
    style.notch = plate_notch(w, ui.cv.style.smooth);
    ui.cv.pxbox(r, &style);
    if w.plate_shape == "line" {
        ui.cv.dot_mark(R::new(r.x + 2, r.y + 4, 3, (r.h - 8).max(4)), c);
    }
}

/// срез углов подложки виджета. В гладком виде и у прямой углы чуть скруглены: рядом с остальными
/// круглыми панелями острый угол — как чужой
fn plate_notch(w: &Widget, smooth: bool) -> i32 {
    match w.plate_shape.as_str() {
        "round" => 3,
        "square" | "line" => i32::from(smooth),
        _ => 2,
    }
}

/// линия циферблата под углом ang, от r0 до r1 от середины: в пиксельном виде — квадратиками
fn hand(ui: &mut Ui, (cx, cy): (i32, i32), ang: f32, (r0, r1): (f32, f32), thick: i32, col: C) {
    if ui.cv.style.smooth {
        let at = |r: f32| (cx as f32 + ang.cos() * r, cy as f32 + ang.sin() * r);
        return ui.cv.stroke(&[at(r0), at(r1)], thick as f32 * 0.8, col);
    }
    let at = |r: f32| (cx + (ang.cos() * r).round() as i32, cy + (ang.sin() * r).round() as i32);
    let ((x0, y0), (x1, y1)) = (at(r0), at(r1));
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let x = x0 + ((x1 - x0) as f32 * f).round() as i32;
        let y = y0 + ((y1 - y0) as f32 * f).round() as i32;
        ui.cv.fill(R::new(x - thick / 2, y - thick / 2, thick, thick), col);
    }
}

/// рисование часов во всех 6 стилях (digits, stack, outline, day, analog, arc) с автоподбором кегля под произвольный размер
fn draw_clock(ui: &mut Ui, st: &State, w: &Widget, r: R, c: C) {
    let t = ui.t;
    let tm = local_now();
    let pad = if w.frame { 14 } else { 4 };
    let inner = R::new(r.x + pad, r.y + pad, (r.w - 2 * pad).max(16), (r.h - 2 * pad).max(16));
    let h_val = if st.set.clock_12 {
        match tm.hour % 12 {
            0 => 12,
            x => x,
        }
    } else {
        tm.hour
    };
    let hour = if st.set.clock_12 { format!("{h_val}") } else { format!("{h_val:02}") };
    let min = format!("{:02}", tm.min);
    let suf = if st.set.clock_12 { if tm.hour < 12 { " AM" } else { " PM" } } else { "" };
    // для часов за объектом на обоях основной цвет цифр берём из цвета виджета (выглядит как постер)
    let digit_col = if w.depth_behind || !matches!(w.color.as_str(), "accent" | "") { c } else { t.text };

    // цифры — своим шрифтом виджета или шрифтом шелла
    let dial = if w.clock_style == "analog" { None } else { crate::dialfont::dial(st, &w.clock_font) };
    let mut d = dial.as_ref().map(|d| d.borrow_mut());

    match w.clock_style.as_str() {
        "analog" => {
            let side = inner.w.min(inner.h).max(40);
            let cx = match w.align.as_str() {
                "right" => inner.right() - side / 2,
                "left" => inner.x + side / 2,
                _ => inner.x + inner.w / 2,
            };
            let cy = inner.y + inner.h / 2;
            let rad = (side / 2 - 4).max(14);
            // 12 пиксельных делений циферблата
            for i in 0..12 {
                let ang = (i as f32 * 30.0 - 90.0).to_radians();
                let major = i % 3 == 0;
                let r1 = rad as f32;
                let r0 = (rad - if major { 7 } else { 4 }) as f32;
                hand(ui, (cx, cy), ang, (r0, r1), if major { 3 } else { 2 }, if major { c } else { t.text_dim });
            }
            // часовая стрелка
            let ha = (((tm.hour % 12) as f32 + tm.min as f32 / 60.0) * 30.0 - 90.0).to_radians();
            hand(ui, (cx, cy), ha, (0.0, rad as f32 * 0.52), 4, t.text_hi);
            // минутная стрелка
            let ma = ((tm.min as f32 + tm.sec as f32 / 60.0) * 6.0 - 90.0).to_radians();
            hand(ui, (cx, cy), ma, (0.0, rad as f32 * 0.78), 3, digit_col);
            // секундная стрелка
            if w.seconds {
                let sa = (tm.sec as f32 * 6.0 - 90.0).to_radians();
                hand(ui, (cx, cy), sa, (0.0, rad as f32 * 0.85), 2, t.ember);
            }
            ui.cv.dot_mark(R::new(cx - 3, cy - 3, 6, 6), c);
            if w.date && inner.w > side + 64 {
                let tx = if w.align == "right" { inner.x } else { cx + side / 2 + 12 };
                let tw = (inner.w - side - 12).max(40);
                let day = crate::i18n::tr(RU_DAY_FULL[tm.wday as usize]);
                ui.text_in(PX, R::new(tx, cy - 18, tw, 18), day, c);
                ui.text_in(PX, R::new(tx, cy + 2, tw, 18), &format!("{:02}.{:02}", tm.day, tm.mon), t.text_dim);
            }
            return;
        }
        "stack" => {
            let max_h = ((inner.h - if w.date { 24 } else { 0 }) / 2).clamp(24, 240) as u16;
            let mut big = ((max_h / 8) * 8).max(24);
            let face = loop {
                let f = font::px(big);
                let tw = ui.num_w(d.as_deref_mut(), big, &hour).max(ui.num_w(d.as_deref_mut(), big, &min));
                if (tw <= inner.w && ui.f.line(f) * 2 <= inner.h) || big <= 24 {
                    break f;
                }
                big = big.saturating_sub(8);
            };
            let lh = ui.f.line(face);
            let total_h = lh * 2 + if w.date { 22 } else { 0 };
            let y0 = inner.y + ((inner.h - total_h) / 2).max(0);
            let top_col = if w.depth_behind || !matches!(w.color.as_str(), "accent" | "") { digit_col } else { t.text_hi };
            for (row, (txt, col)) in [(&hour, top_col), (&min, digit_col)].into_iter().enumerate() {
                let tw = ui.num_w(d.as_deref_mut(), big, txt);
                let x = match w.align.as_str() {
                    "center" => inner.x + (inner.w - tw) / 2,
                    "right" => inner.right() - tw,
                    _ => inner.x,
                };
                ui.num(d.as_deref_mut(), big, (x, y0 + row as i32 * lh), txt, col);
            }
            if w.date {
                let s = format!("{}, {:02}.{:02}", crate::i18n::tr(RU_DAY_FULL[tm.wday as usize]), tm.day, tm.mon);
                let dr = R::new(inner.x, y0 + lh * 2 + 2, inner.w, 18);
                match w.align.as_str() {
                    "center" => { ui.text_center(PX, dr, &s, t.text_dim); }
                    "right" => { ui.text_right(PX, dr, &s, t.text_dim); }
                    _ => { ui.text_in(PX, dr, &s, t.text_dim); }
                }
            }
            return;
        }
        _ => {}
    }

    // digits | outline | day | arc
    let extra_h = if w.clock_style == "day" { 24 } else { 0 } + if w.date { 24 } else { 0 } + if w.seconds || w.clock_style == "arc" { 10 } else { 0 };
    let avail_h = (inner.h - extra_h).max(24);
    let target_big = if w.w > 0 || w.h > 0 {
        ((avail_h as u16 / 8) * 8).clamp(24, 320)
    } else {
        match w.size.as_str() {
            "s" => 48,
            "l" => 96,
            _ => 64,
        }
    };
    let mut big = target_big;
    let sep = if w.clock_style == "digits" && w.depth_behind && w.w >= 460 { " " } else { ":" };
    let (face, time_w) = loop {
        let f = font::px(big);
        let tw = ui.num_w(d.as_deref_mut(), big, &hour) + ui.num_w(d.as_deref_mut(), big, sep) + ui.num_w(d.as_deref_mut(), big, &min) + if suf.is_empty() { 0 } else { ui.w(PX, suf) };
        if (tw <= inner.w && ui.f.line(f) <= avail_h + 8) || big <= 24 {
            break (f, tw);
        }
        big = big.saturating_sub(8);
    };
    let lh = ui.f.line(face);
    let block_h = (if w.clock_style == "day" { 22 } else { 0 }) + lh + (if w.date { 24 } else { 0 }) + (if w.seconds || w.clock_style == "arc" { 10 } else { 0 });
    let mut y = inner.y + ((inner.h - block_h) / 2).max(0);
    if w.clock_style == "day" {
        let day = crate::i18n::tr(RU_DAY_FULL[tm.wday as usize]).to_uppercase();
        let dr = R::new(inner.x, y, inner.w, 18);
        match w.align.as_str() {
            "center" => { ui.text_center(PX, dr, &day, c); }
            "right" => { ui.text_right(PX, dr, &day, c); }
            _ => { ui.text_in(PX, dr, &day, c); }
        }
        y += 22;
    }
    let x0 = match w.align.as_str() {
        "center" => inner.x + (inner.w - time_w) / 2,
        "right" => inner.right() - time_w,
        _ => inner.x,
    };
    let mut x = x0;
    if w.clock_style == "outline" {
        let full = format!("{hour}{sep}{min}");
        for (ox, oy) in [(-2, 0), (2, 0), (0, -2), (0, 2)] {
            ui.num(d.as_deref_mut(), big, (x + ox, y + oy), &full, digit_col);
        }
        x += ui.num(d.as_deref_mut(), big, (x, y), &full, t.bg.alpha(0.75));
    } else {
        x += ui.num(d.as_deref_mut(), big, (x, y), &hour, digit_col);
        let colon = if w.seconds && tm.sec % 2 == 1 { t.dim } else { c };
        x += ui.num(d.as_deref_mut(), big, (x, y), sep, colon);
        x += ui.num(d.as_deref_mut(), big, (x, y), &min, digit_col);
    }
    if !suf.is_empty() {
        ui.text(PX, x, y + lh - ui.f.line(PX) - 2, suf, t.text_dim);
    }
    let mut yy = y + lh + 6;
    if w.date {
        let mon_name = crate::i18n::tr(RU_MON[(tm.mon - 1) as usize]);
        let full = yami_px::i18n::long_date(crate::i18n::tr(RU_DAY_FULL[tm.wday as usize]), tm.day as u32, (tm.mon - 1) as usize, mon_name);
        let s = if ui.w(PX, &full) <= inner.w {
            full
        } else {
            let mid = format!("{} {mon_name}", tm.day);
            if ui.w(PX, &mid) <= inner.w { mid } else { format!("{:02}.{:02}", tm.day, tm.mon) }
        };
        match w.align.as_str() {
            "center" => { ui.text_center(PX, R::new(inner.x, yy, inner.w, 18), &s, t.text_dim); }
            "right" => { ui.text_right(PX, R::new(inner.x, yy, inner.w, 18), &s, t.text_dim); }
            _ => { ui.text(PX, inner.x, yy, &s, t.text_dim); }
        }
        yy += 22;
    }
    if w.clock_style == "arc" {
        // 24 сегмента шкалы часа/секунд
        let cells = 24;
        let cw = ((inner.w - (cells - 1) * 2) / cells).clamp(3, 18);
        let total_w = cells * cw + (cells - 1) * 2;
        let sx = match w.align.as_str() {
            "center" => inner.x + (inner.w - total_w) / 2,
            "right" => inner.right() - total_w,
            _ => inner.x,
        };
        let active = if w.seconds { (tm.sec as i32 * cells) / 60 } else { (tm.min as i32 * cells) / 60 };
        for i in 0..cells {
            let col = if i <= active { c } else { t.border.fade(0.65) };
            let hh = if i % 6 == 0 { 6 } else { 4 };
            ui.cv.dot_mark(R::new(sx + i * (cw + 2), yy + (6 - hh) / 2, cw, hh), col);
        }
    } else if w.seconds {
        let cw = (inner.w / 12 - 2).clamp(6, 24);
        let total_w = 12 * cw + 11 * 2;
        let sx = match w.align.as_str() {
            "center" => inner.x + (inner.w - total_w) / 2,
            "right" => inner.right() - total_w,
            _ => inner.x,
        };
        for i in 0..12 {
            let on = i < (tm.sec / 5) as i32 + 1;
            ui.cv.dot_mark(R::new(sx + i * (cw + 2), yy, cw, 4), if on { c } else { t.border.fade(0.7) });
        }
    }
}

/// средняя яркость обоев (0..1) под прямоугольником r монитора ow×oh. Картинка обоев ложится на
/// монитор «как обложка» (wall::cover) — тем же пересчётом; берётся сетка ~48×24 точек
pub fn wall_luma(img: &crate::gfx::Img, ow: i32, oh: i32, r: R) -> Option<f32> {
    if img.w <= 0 || img.h <= 0 || r.w <= 0 || r.h <= 0 {
        return None;
    }
    let k = (ow as f32 / img.w as f32).max(oh as f32 / img.h as f32);
    let (offx, offy) = ((ow as f32 - img.w as f32 * k) / 2.0, (oh as f32 - img.h as f32 * k) / 2.0);
    let (sx, sy) = ((r.w / 48).max(1), (r.h / 24).max(1));
    let (mut sum, mut n) = (0.0f32, 0u32);
    for y in (r.y..r.bottom()).step_by(sy as usize) {
        for x in (r.x..r.right()).step_by(sx as usize) {
            let ix = (((x as f32 - offx) / k) as i32).clamp(0, img.w - 1);
            let iy = (((y as f32 - offy) / k) as i32).clamp(0, img.h - 1);
            let p = img.px[(iy * img.w + ix) as usize];
            let (rr, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
            sum += (0.299 * rr as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;
            n += 1;
        }
    }
    (n > 0).then_some(sum / n as f32)
}

/// виджет прямо на обоях: тема под их яркость (светлая — тёмный текст) и тень у букв в
/// противоположный тон. Решает замер App::widget_contrast; с подложкой — тема шелла как есть
pub fn draw(ui: &mut Ui, st: &State, id: u32, sw: i32, sh: i32) {
    let Some(w) = st.set.widgets.iter().find(|x| x.id == id) else { return };
    let (saved, bright) = (ui.t, st.widget_bg.get(&id).copied().filter(|_| !w.frame && st.set.widget_contrast));
    if let Some(light) = bright {
        let s = &st.set;
        if light != saved.light {
            ui.t = Theme::new(s.accent_rgb(), s.tint, s.glass, s.lift, s.inner, light);
        }
        ui.cv.text_shade = Some(if light { C(0xffffffff).alpha(0.55) } else { C(0xff000000).alpha(0.6) });
    }
    // музыка живёт в цветах обложки: та же тема, но от её тона (если цвет виджета не выбран руками)
    if plays(&w.kind) && w.color == "accent" {
        ui.t = crate::player::theme(st, ui.t);
    }
    draw_widget(ui, st, w, sw, sh);
    ui.t = saved;
    ui.cv.text_shade = None;
}

fn draw_widget(ui: &mut Ui, st: &State, w: &Widget, sw: i32, sh: i32) {
    let id = w.id;
    let t = ui.t;
    if sw < 20 || sh < 20 {
        return;
    }
    let r = R::new(0, 0, sw - 4, sh - 4);
    let c = color_for(st, &t, &w.color);
    let phase = st.sys_phase();
    let prev_op = ui.cv.opacity;
    ui.cv.opacity = (prev_op * w.opacity.clamp(0.2, 1.0)).clamp(0.1, 1.0);
    // фоновый перехват ПКМ по любому виджету — мгновенная панель настроек (не мешает ЛКМ по кнопкам)
    if !st.editing {
        ui.zone(r, Act::WQuickMenu(id), Cur::Default);
    }
    panel(ui, w, r, c);
    if w.frame && crate::festive::on(st) {
        let notch = plate_notch(w, ui.cv.style.smooth);
        crate::festive::cap(ui, r, ui.cv.corner(r, notch));
    }
    ui.cv.push_clip(r);
    match w.kind.as_str() {
        "clock" => draw_clock(ui, st, w, r, c),
        "graph" => {
            let (ser, full) = st.sys.series(&w.source);
            let data: Vec<f32> = ser.tail(160).iter().map(|v| v / full).collect();
            let (label, val) = match w.source.as_str() {
                "ram" => {
                    let mut val = crate::tf!("{:.0}%  {:.1}/{:.0} ГБ", "{:.0}%  {:.1}/{:.0} GB", "{:.0}%  {:.1}/{:.0} GB", st.sys.mem * 100.0, st.sys.mem_used, st.sys.mem_total);
                    if r.w >= 260 {
                        if st.sys.zram_total > 0.0 {
                            val += &crate::tf!(" · zram {:.0}%", " · zram {:.0}%", " · zram {:.0}%", st.sys.zram_used / st.sys.zram_total * 100.0);
                        } else if st.sys.swap_total > 0.0 {
                            val += &crate::tf!(" · swap {:.0}%", " · swap {:.0}%", " · swap {:.0}%", st.sys.swap * 100.0);
                        }
                    }
                    ("память", val)
                }
                "swap" if st.sys.zram_total > 0.0 => ("zram", crate::tf!("{:.0}%  {:.1}/{:.0} ГБ", "{:.0}%  {:.1}/{:.0} GB", "{:.0}%  {:.1}/{:.0} GB", st.sys.zram_used / st.sys.zram_total * 100.0, st.sys.zram_used, st.sys.zram_total)),
                "swap" => ("подкачка", crate::tf!("{:.0}%  {:.1}/{:.0} ГБ", "{:.0}%  {:.1}/{:.0} GB", "{:.0}%  {:.1}/{:.0} GB", st.sys.swap * 100.0, st.sys.swap_used, st.sys.swap_total)),
                "temp" => ("температура", format!("{:.0}°C", st.sys.temp)),
                "gpu" if st.sys.gpu_sleep => ("видеокарта", "сон".into()),
                "gpu" => ("видеокарта", format!("{:.0}°C  {:.0}%", st.sys.gpu_temp, st.sys.gpu_load * 100.0)),
                _ => ("процессор", format!("{:.0}%", st.sys.cpu * 100.0)),
            };
            let pad = if w.frame { 10 } else { 2 };
            let mut gy = pad;
            if w.label {
                ui.cv.icon(match w.source.as_str() {
                    "ram" | "swap" => "ram",
                    "temp" | "gpu" => "temp",
                    _ => "cpu",
                }, pad, pad + 1, 2, c);
                ui.text_in(PX, R::new(pad + 20, pad, r.w / 2, 18), label, t.text_dim);
                ui.text_right(PX, R::new(pad, pad, r.w - 2 * pad, 18), &val, t.text);
                gy += 24;
            }
            if r.h - gy - pad >= 12 {
                graph(ui, R::new(pad, gy, (r.w - 2 * pad).max(8), r.h - gy - pad), &data, &w.style, &w.anim, phase, c, None);
            }
            if w.anim != "none" {
                ui.anim = false;
            }
        }
        "net" => {
            let full = st.sys.h_rx.max().max(st.sys.h_tx.max()).max(64.0 * 1024.0);
            let rx: Vec<f32> = st.sys.h_rx.tail(160).iter().map(|v| v / full).collect();
            let tx: Vec<f32> = st.sys.h_tx.tail(160).iter().map(|v| v / full).collect();
            let pad = if w.frame { 10 } else { 2 };
            let mut gy = pad;
            if w.label {
                ui.cv.icon("net", pad, pad + 1, 2, c);
                let s = crate::tf!("↓{}/с", "↓{}/s", "↓{}/s", crate::sys::rate(st.sys.rx));
                let s2 = crate::tf!("↑{}/с", "↑{}/s", "↑{}/s", crate::sys::rate(st.sys.tx));
                let w1 = ui.text_in(PX, R::new(pad + 20, pad, 120, 18), &s, c);
                ui.text_in(PX, R::new(pad + 32 + w1, pad, 120, 18), &s2, t.text_dim);
                ui.text_right(PX, R::new(pad, pad, r.w - 2 * pad, 18), &st.sys.iface, t.text_faint);
                gy += 24;
            }
            if r.h - gy - pad >= 12 {
                graph(ui, R::new(pad, gy, (r.w - 2 * pad).max(8), r.h - gy - pad), &rx, &w.style, &w.anim, phase, c, Some((&tx, t.text_dim)));
            }
        }
        "media" => crate::player::widget(ui, st, w, r, c),
        "viz" => crate::player::viz_widget(ui, st, w, r, c),
        "scene" => crate::scene::draw(ui, st, w, r, c),
        "cal" => {
            let pad = if w.frame { 12 } else { 2 };
            calendar(ui, st, R::new(pad, pad, (r.w - 2 * pad).max(16), (r.h - 2 * pad).max(16)), 0, c, false);
        }
        "phone" => {
            let pad = if w.frame { 12 } else { 4 };
            crate::phone::widget(ui, st, &w.size, R::new(pad, pad, (r.w - 2 * pad).max(16), (r.h - 2 * pad).max(16)), c);
        }
        "weather" | "script" | "bt" => {
            let pad = if w.frame { 12 } else { 4 };
            let f = match w.kind.as_str() {
                "weather" => weather,
                "bt" => bt,
                _ => script,
            };
            f(ui, st, w, R::new(pad, pad, (r.w - 2 * pad).max(16), (r.h - 2 * pad).max(16)), c);
        }
        _ => {}
    }
    ui.cv.pop_clip();
    ui.cv.opacity = prev_op;

    // режим расстановки: рамка, перетаскивание, угловая ручка изменения размера, кнопка настроек
    if st.editing {
        ui.cv.fill(r, t.red.fade(0.08));
        ui.cv.outline(r, t.red, 2);
        let lbl = format!("{} · {}×{}", crate::i18n::tr(name_of(KINDS, &w.kind)), r.w, r.h);
        let tw = (ui.w(PX, &lbl) + 14).min(r.w - 34).max(40);
        let tag = R::new(r.x + 2, r.y + 2, tw, 22);
        ui.cv.fill(tag, t.red);
        ui.cv.text_in(ui.f, PX, R::new(tag.x + 6, tag.y, tag.w - 8, tag.h), &lbl, t.on_accent);
        ui.zone(r, Act::WDrag(id), Cur::Grab);
        ui.button(R::new(r.right() - 28, r.y + 4, 24, 22), "", "gear", Tone::Primary, false, true, Act::WMenu(id));
        // ручка произвольного изменения размера в правом нижнем углу
        let grip = R::new(r.right() - 20, r.bottom() - 20, 18, 18);
        let gh = ui.hover(grip);
        ui.cv.pxbox(grip, &BoxStyle::new(if gh { t.ember } else { t.red }, t.ember));
        for d in 0..3 {
            for k in 0..=d {
                ui.cv.fill(R::new(grip.right() - 6 - k * 4, grip.bottom() - 6 - (d - k) * 4, 2, 2), t.on_accent);
            }
        }
        ui.zone(grip, Act::WResize(id), Cur::Resize);
    }
}

/// месяц сеткой: сегодня — в акценте, выходные — тусклее
pub fn calendar(ui: &mut Ui, _st: &State, r: R, month_shift: i32, c: C, nav: bool) {
    let t = ui.t;
    let now = local_now();
    let mut y = now.year;
    let mut m = now.mon as i32 - 1 + month_shift;
    y += m.div_euclid(12);
    m = m.rem_euclid(12);
    let title = format!("{} {}", crate::i18n::tr(RU_MON_NOM[m as usize]), y);
    let head = R::new(r.x, r.y, r.w, 22);
    if nav {
        ui.button(R::new(head.x, head.y, 24, 22), "", "left", Tone::Ghost, false, true, Act::CalMonth(-1));
        ui.button(R::new(head.right() - 24, head.y, 24, 22), "", "right", Tone::Ghost, false, true, Act::CalMonth(1));
        ui.text_center(PX, head, &title, if month_shift == 0 { t.text } else { c });
        ui.zone(R::new(head.x + 30, head.y, head.w - 60, head.h), Act::CalMonth(0), Cur::Pointer);
    } else {
        ui.text_in(PX, head, &title, t.text);
    }
    let cw = r.w / 7;
    let ch = ((r.h - 50) / 6).max(16);
    for (i, d) in ["пн", "вт", "ср", "чт", "пт", "сб", "вс"].iter().enumerate() {
        ui.text_center(PX, R::new(r.x + i as i32 * cw, r.y + 26, cw, 18), d, if i >= 5 { t.red.fade(0.7) } else { t.text_faint });
    }
    // первый день месяца
    let first = days_from_civil(y, m as u32 + 1, 1);
    let wd = ((first + 3).rem_euclid(7)) as i32; // 0 = пн
    let dim = days_in_month(y, m as u32 + 1);
    let gy = r.y + 48;
    for d in 1..=dim as i32 {
        let cell = d - 1 + wd;
        let (cx, cy) = (r.x + (cell % 7) * cw, gy + (cell / 7) * ch);
        let rr = R::new(cx + 1, cy, cw - 2, ch - 2);
        let today = month_shift == 0 && d == now.day as i32;
        if today {
            ui.cv.pxbox(rr, &BoxStyle::new(c, t.ember).bevel(true));
        }
        let col = if today { t.on_accent } else if cell % 7 >= 5 { t.red.lerp(t.text, 0.4) } else { t.text };
        ui.text_center(PX, rr, &d.to_string(), col);
    }
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// ширина панели расстановки
pub const EDITBAR_W: i32 = 640;

pub fn draw_editbar(ui: &mut Ui, _st: &State, w: i32, _h: i32) {
    let t = ui.t;
    let r = R::new(0, 0, w - 4, 40);
    ui.cv.pxbox(r, &BoxStyle::new(t.glass_panel(), t.red).shadow(4));
    ui.zone(r, Act::Block, Cur::Default);
    ui.cv.icon("grid", 12, 13, 2, t.red);
    let mut x = r.right() - 6;
    for (label, icon, act, tone) in [("готово", "check", Act::EditDone, Tone::Primary), ("виджеты", "gear", Act::SEdit, Tone::Plain)] {
        let bw = ui.w(PX, label) + 34;
        x -= bw;
        ui.button(R::new(x, 8, bw, 24), label, icon, tone, false, true, act);
        x -= 6;
    }
    ui.text_in(PX, R::new(34, 0, x - 40, 40), "тащи: липнет к сетке и соседям, Shift — свободно", t.text);
}

/// шаг сетки расстановки, px; линии идут от креста посередине монитора (из yami-lite)
pub const GRID: i32 = 32;
/// откуда притягивают края монитора, крест, бары и соседи; сетка — слабее
const MAGNET: i32 = 12;
const GRID_MAGNET: i32 = 8;
/// поверхность виджета выше видимой части на запас под всплытие (render.rs) и больше на тень
pub const RISE: i32 = 16;
pub const SHADOW: i32 = 4;

/// видимая часть виджета, чья поверхность w×h стоит на (x, y): к ней и притягивать
pub fn visible(x: i32, y: i32, w: i32, h: i32) -> R {
    R::new(x, y + RISE, w - SHADOW, h - RISE - SHADOW)
}

/// одна ось: начало pos у отрезка длиной size. guides — линии (координата, это крест); к линии
/// прилипает начало или конец отрезка, к кресту — ещё и середина. Нет линии рядом — сетка от
/// середины монитора origin (начало или конец на её линии). Возвращает начало и прилип ли к кресту
fn snap_axis(pos: i32, size: i32, origin: i32, guides: &[(i32, bool)]) -> (i32, bool) {
    let mut best: Option<(i32, i32, bool)> = None;
    for &(g, cross) in guides {
        let mid = if cross { Some(g - size / 2) } else { None };
        for c in [Some(g), Some(g - size), mid].into_iter().flatten() {
            let d = (c - pos).abs();
            if d <= MAGNET && best.is_none_or(|b| d < b.0) {
                best = Some((d, c, cross));
            }
        }
    }
    if let Some((_, c, cross)) = best {
        return (c, cross);
    }
    let round = |v: i32| origin + ((v - origin) as f32 / GRID as f32).round() as i32 * GRID;
    let (a, b) = (round(pos), round(pos + size) - size);
    let c = if (a - pos).abs() <= (b - pos).abs() { a } else { b };
    if (c - pos).abs() <= GRID_MAGNET {
        (c, false)
    } else {
        (pos, false)
    }
}

/// куда встать видимой части w×h, которую тянут в (x, y), на мониторе ow×oh: края монитора, крест
/// посередине, кромки баров (bars — горизонтальные линии), стороны других виджетов — встык и
/// вровень; дальше — сетка. Третье — к какой линии креста прилипло (её подсветить)
#[allow(clippy::too_many_arguments)]
pub fn snap(x: i32, y: i32, w: i32, h: i32, ow: i32, oh: i32, bars: &[i32], bars_x: &[i32], others: &[R]) -> (i32, i32, (bool, bool)) {
    let mut gx = vec![(0, false), (ow, false), (ow / 2, true)];
    let mut gy = vec![(0, false), (oh, false), (oh / 2, true)];
    gy.extend(bars.iter().filter(|b| **b > 0 && **b < oh).map(|b| (*b, false)));
    gx.extend(bars_x.iter().filter(|b| **b > 0 && **b < ow).map(|b| (*b, false)));
    for o in others {
        gx.extend([(o.x, false), (o.right(), false)]);
        gy.extend([(o.y, false), (o.bottom(), false)]);
    }
    let (nx, cx) = snap_axis(x, w, ow / 2, &gx);
    let (ny, cy) = snap_axis(y, h, oh / 2, &gy);
    (nx, ny, (cx, cy))
}

/// сетка расстановки под виджетами: лёгкая вуаль для контраста, линии через GRID точками от креста
/// посередине; линия креста горит, пока к ней прилип виджет
pub fn draw_grid(ui: &mut Ui, st: &State, w: i32, h: i32) {
    let t = ui.t;
    ui.cv.fill(R::new(0, 0, w, h), t.bg.alpha(0.3));
    let dot = t.text.fade(0.22);
    for x in ((w / 2) % GRID..w).step_by(GRID as usize) {
        for y in (0..h).step_by(4) {
            ui.cv.fill(R::new(x, y, 1, 1), dot);
        }
    }
    for y in ((h / 2) % GRID..h).step_by(GRID as usize) {
        for x in (0..w).step_by(4) {
            ui.cv.fill(R::new(x, y, 1, 1), dot);
        }
    }
    let (cx, cy) = st.snap_cross;
    let line = |on: bool| if on { (t.red, 2) } else { (t.red.fade(0.45), 1) };
    let (c, lw) = line(cx);
    ui.cv.fill(R::new(w / 2 - lw / 2, 0, lw, h), c);
    let (c, lw) = line(cy);
    ui.cv.fill(R::new(0, h / 2 - lw / 2, w, lw), c);
}

impl State {
    /// доля секунды с последнего замера датчиков — для бегущих графиков
    pub fn sys_phase(&self) -> f32 {
        self.sys.at.map(|a| a.elapsed().as_secs_f32().min(1.0)).unwrap_or(0.0)
    }
}

impl App {
    /// какие виджеты без подложки стоят на светлых обоях: замер по готовой картинке обоев под
    /// каждым (после новых обоев, перестановки, смены настроек). Порог с запасом в обе стороны,
    /// чтобы виджет на границе не мигал темой при каждом пересчёте
    pub fn widget_contrast(&mut self) {
        let out = self.home_out();
        let (ow, oh) = self.output_size(&out);
        let mut res = std::collections::HashMap::new();
        for s in self.surfs.values() {
            let SKind::Widget(id) = s.kind else { continue };
            let r = R::new(s.margin.0, s.margin.1, s.w, s.h);
            let luma = match crate::wall::shown(&self.st, &out) {
                Some(img) => wall_luma(img, ow, oh, r),
                None => Some(if self.st.t.light { 0.9 } else { 0.1 }),
            };
            let Some(l) = luma else { continue };
            let was = self.st.widget_bg.get(&id).copied();
            let light = match was {
                Some(true) => l > 0.45,
                Some(false) => l > 0.58,
                None => l > 0.52,
            };
            res.insert(id, light);
        }
        if res != self.st.widget_bg {
            self.st.widget_bg = res;
            self.dirty_where(|k| matches!(k, SKind::Widget(_)));
        }
    }

    /// поверхности виджетов — по списку из настроек
    pub fn sync_widgets(&mut self) {
        let out = self.home_out();
        if out.is_empty() {
            return;
        }
        let want: Vec<Widget> = self.st.set.widgets.iter().filter(|w| w.on && !self.st.locked).cloned().collect();
        let want_scene = crate::scene::placed(&self.st);
        // лишние — закрыть
        let have: Vec<(u32, u32)> = self.surfs.iter().filter_map(|(sid, s)| if let SKind::Widget(id) = s.kind { if s.closing { None } else { Some((*sid, id)) } } else { None }).collect();
        for (sid, id) in &have {
            if !want.iter().any(|w| w.id == *id) {
                self.close(*sid);
            }
        }
        // экраны переставили или левый вернулся: виджеты — на него
        let (have, away): (Vec<_>, Vec<_>) = have.into_iter().partition(|(sid, _)| self.surfs.get(sid).is_some_and(|s| s.output == out));
        for (sid, _) in away {
            self.destroy(sid);
        }
        let (top, _, _, left) = self.bar_reserve(&out);
        let mut auto_y = top + 40;
        for w in want {
            let (ww, wh) = size_of(&w);
            let (mut x, mut y) = (w.x, w.y);
            if x < 0 || y < 0 {
                if w.kind == "clock" && w.depth_behind && self.st.cut.data.is_some() {
                    let (ow, oh) = self.output_size(&out);
                    (x, y) = crate::wallobj::place(&self.st, ow, oh, ww, wh, top);
                } else {
                    // место по умолчанию — у левого края, за боковым баром, если он там
                    x = left + 48;
                    y = auto_y;
                    auto_y += wh + 16;
                }
            }
            let (x0, x1, y0, y1) = self.widget_bounds(&out, ww, wh);
            x = x.clamp(x0.min(x1), x1.max(x0));
            y = y.clamp(y0.min(y1), y1.max(y0));
            let raised = self.st.editing;
            let depth = w.kind == "clock" && w.depth_behind && !raised;
            let layer = if raised { Layer::Top } else if depth { Layer::Background } else { Layer::Bottom };
            let sid = have.iter().find(|(_, id)| *id == w.id).map(|(s, _)| *s);
            match sid {
                None => {
                    let s = self.mk(SKind::Widget(w.id), &out, layer, "yami-widget", Anchor::TOP | Anchor::LEFT, (ww, wh), (y, 0, 0, x), -1, KeyboardInteractivity::None);
                    if let Some(s) = self.surfs.get_mut(&s) {
                        s.margin = (x, y);
                        s.applied = (x, y);
                    }
                }
                Some(sid) => {
                    // этот виджет сейчас тащат — его ведёт on_drag
                    let dragged = self.press.as_ref().map(|p| p.sid == sid && p.moved).unwrap_or(false);
                    if !dragged {
                        self.move_surface(sid, x, y);
                    }
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        if s.w != ww || s.h != wh {
                            s.layer.set_size(ww as u32, wh as u32);
                        }
                        s.layer.set_layer(layer);
                        s.layer.commit();
                        s.dirty = true;
                    }
                }
            }
        }
        if want_scene != self.st.scene_on {
            // сцену поставили или убрали: ей нужны обложка, текст и звук
            self.st.scene_on = want_scene;
            self.scene_sync(false);
            self.lyrics_want();
            self.viz_sync();
        }
        self.widget_contrast();
        self.sync_cut();
        self.sync_wall_obj();
        // при выходе из режима расстановки пересоздаём оверлей переднего плана поверх опущенных часов
        if !self.st.editing && crate::wallobj::on(&self.st) && self.st.wall_obj.is_some() {
            self.mount_wall_obj();
        }
    }

    /// где может стоять поверхность виджета ww×wh на out: видимая часть — между барами и внутри
    /// монитора (запас под всплытие может уйти под верхний бар; выше края — нет: y < 0 значит «ещё не ставили»)
    pub fn widget_bounds(&self, out: &str, ww: i32, wh: i32) -> (i32, i32, i32, i32) {
        let (ow, oh) = self.output_size(out);
        let (bt, br, bb, bl) = self.bar_reserve(out);
        let top = (bt - RISE).max(0);
        (bl, (ow - br - ww + SHADOW).max(bl), top, (oh - bb - wh + SHADOW).max(top))
    }

    pub fn set_editing(&mut self, on: bool) {
        self.st.editing = on;
        if on {
            let out = self.home_out();
            if self.find(&SKind::EditGrid).is_empty() {
                // над обоями, под окнами и под поднятыми виджетами; мышь проходит насквозь
                let id = self.mk(SKind::EditGrid, &out, Layer::Bottom, "yami-grid", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
                if let Some(s) = self.surfs.get_mut(&id) {
                    s.input = Some(vec![]);
                }
            }
            if self.find(&SKind::EditBar).is_empty() {
                let top = self.bar_bottom(&out) + 12;
                self.mk(SKind::EditBar, &out, Layer::Overlay, "yami-menu", Anchor::TOP, (EDITBAR_W, 52), (top, 0, 0, 0), -1, KeyboardInteractivity::Exclusive);
            }
        } else {
            self.close_kind(&SKind::EditBar);
            self.close_kind(&SKind::EditGrid);
            self.st.snap_cross = (false, false);
        }
        self.sync_widgets();
        self.dirty_where(|k| matches!(k, SKind::Widget(_)));
    }

    pub fn open_widget_menu(&mut self, id: u32) {
        let Some(w) = self.st.set.widgets.iter().find(|w| w.id == id).cloned() else { return };
        let (x, y) = self.surfs.values().find(|s| s.kind == SKind::Widget(id)).map(|s| s.margin).unwrap_or((100, 100));
        let (ww, _) = size_of(&w);
        let out = self.home_out();
        let title = crate::tf!("виджет: {}", "widget: {}", "widget: {}", crate::i18n::tr(name_of(KINDS, &w.kind)));
        let mut m = MenuState::new(&out, x + ww - 30, y + 30, &title, widget_menu(&w));
        m.widget = Some(id);
        self.open_menu(m);
    }

    pub fn widget_key(&mut self, e: &KeyEvent) {
        if e.keysym == Keysym::Escape && self.st.editing {
            self.set_editing(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_stick_to_edges_neighbours_cross_and_grid() {
        let (ow, oh) = (1920, 1080);
        // у левого края — к краю; правым краем — к правому краю монитора
        assert_eq!(snap(9, 300, 200, 100, ow, oh, &[], &[], &[]).0, 0);
        assert_eq!(snap(1715, 300, 200, 100, ow, oh, &[], &[], &[]).0, 1720);
        // серединой к кресту — и он горит
        let (x, _, cross) = snap(855, 300, 200, 100, ow, oh, &[], &[], &[]);
        assert_eq!((x, cross.0), (860, true));
        // встык справа к соседу и вровень с его верхом
        let n = R::new(400, 300, 200, 100);
        assert_eq!(snap(607, 500, 100, 100, ow, oh, &[], &[], &[n]).0, 600);
        assert_eq!(snap(700, 306, 100, 100, ow, oh, &[], &[], &[n]).1, 300);
        // к нижней кромке бара сверху
        assert_eq!(snap(300, 40, 100, 100, ow, oh, &[36], &[], &[]).1, 36);
        // к кромке бокового бара слева
        assert_eq!(snap(41, 300, 100, 100, ow, oh, &[], &[36], &[]).0, 36);
        // в стороне от всего — линия сетки (от середины: 960 + клетки), далеко от неё — как есть
        assert_eq!(snap(990, 701, 100, 100, ow, oh, &[], &[], &[]).0, 992);
        assert_eq!(snap(1010, 701, 100, 100, ow, oh, &[], &[], &[]).0, 1010);
        assert_eq!(snap(300, 703, 100, 100, ow, oh, &[], &[], &[]).1, 700);
    }

    #[test]
    fn visible_part_leaves_rise_and_shadow() {
        let v = visible(48, 100, 364, 132);
        assert_eq!((v.x, v.y, v.w, v.h), (48, 116, 360, 112));
    }
}
