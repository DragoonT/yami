// Настройки → док: живой образец сверху, готовые виды, плитки выбора с рисунком и ползунки.
// Плитки рисуются тем же кодом, что и сам док (dock.rs), — образец не врёт. Щелчки — здесь же (dock_pick).
// Устройство вкладки «плитка с образцом» — из Hikari (wioletowa).

use crate::app::{App, State};
use crate::config::Settings;
use crate::font::PX;
use crate::gfx::{BoxStyle, C, R};
use crate::settings::title;
use crate::theme::CLEAR;
use crate::ui::{Act, Cur, Ui};

type Choice = (&'static str, &'static str);

const LOOKS: [Choice; 4] = [("yami", "yami"), ("island", "остров"), ("bare", "без фона"), ("taskbar", "панель задач")];
const SIDES: [Choice; 4] = [("bottom", "снизу"), ("left", "слева"), ("right", "справа"), ("top", "сверху")];
const HIDES: [Choice; 3] = [("never", "никогда"), ("smart", "умно"), ("always", "всегда")];
const ANIMS: [Choice; 4] = [("wave", "волна"), ("grow", "рост"), ("lift", "подъём"), ("none", "нет")];
const SHAPES: [Choice; 5] = [("auto", "как в теме"), ("notch", "фаска"), ("steps", "ступени"), ("round", "гладкие"), ("square", "прямые")];
const FILLS: [Choice; 3] = [("glass", "стекло"), ("solid", "сплошной"), ("none", "без фона")];
const MARKS: [Choice; 4] = [("squares", "квадратики"), ("dot", "точка"), ("line", "полоска"), ("none", "без метки")];
const LABELS: [Choice; 3] = [("box", "плашка"), ("round", "облачко"), ("plain", "без плашки")];

/// готовый вид: сразу несколько настроек; размеры значков и закреплённое не трогает
fn apply_look(s: &mut Settings, look: &str) {
    let d = Settings::default();
    (s.dock_shape, s.dock_bg, s.dock_marks, s.dock_label_style, s.dock_anim) = (d.dock_shape, d.dock_bg, d.dock_marks, d.dock_label_style, d.dock_anim);
    (s.dock_radius, s.dock_gap, s.dock_pad, s.dock_margin, s.dock_opacity) = (d.dock_radius, d.dock_gap, d.dock_pad, d.dock_margin, d.dock_opacity);
    (s.dock_border, s.dock_shadow, s.dock_blur, s.dock_fill) = (true, true, true, false);
    match look {
        "island" => {
            (s.dock_shape, s.dock_marks, s.dock_label_style) = ("round".into(), "dot".into(), "round".into());
            (s.dock_radius, s.dock_gap, s.dock_pad, s.dock_margin) = (20, 10, 10, 12);
        }
        "bare" => {
            (s.dock_bg, s.dock_marks, s.dock_label_style) = ("none".into(), "line".into(), "plain".into());
            (s.dock_pad, s.dock_margin) = (8, 4);
        }
        "taskbar" => {
            (s.dock_shape, s.dock_marks, s.dock_anim, s.dock_side, s.dock_hide) = ("square".into(), "line".into(), "lift".into(), "bottom".into(), "never".into());
            (s.dock_gap, s.dock_pad, s.dock_margin, s.dock_shadow, s.dock_fill) = (10, 8, 0, false, true);
        }
        _ => {}
    }
}

/// значение настройки-списка по ключу
fn field<'a>(s: &'a mut Settings, key: &str) -> Option<&'a mut String> {
    Some(match key {
        "dock_side" => &mut s.dock_side,
        "dock_hide" => &mut s.dock_hide,
        "dock_anim" => &mut s.dock_anim,
        "dock_shape" => &mut s.dock_shape,
        "dock_bg" => &mut s.dock_bg,
        "dock_marks" => &mut s.dock_marks,
        "dock_label_style" => &mut s.dock_label_style,
        _ => return None,
    })
}

/// значок-заглушка для образцов: квадрат с бликом
fn chip(ui: &mut Ui, r: R, c: C) {
    ui.cv.pxbox(r, &BoxStyle::new(c, c.lerp(ui.t.bg, 0.5)).bevel(r.w >= 10));
}

/// рисунок плитки: что именно меняет этот выбор
fn sample(ui: &mut Ui, s: &Settings, r: R, key: &str, v: &str) {
    let t = ui.t;
    let screen = R::new(r.x + (r.w - 60) / 2, r.y + 5, 60, 36);
    let small = |side: &str| match side {
        "top" => R::new(screen.x + 14, screen.y + 3, 32, 5),
        "left" => R::new(screen.x + 3, screen.y + 7, 5, 22),
        "right" => R::new(screen.right() - 8, screen.y + 7, 5, 22),
        _ => R::new(screen.x + 14, screen.bottom() - 8, 32, 5),
    };
    let strip = R::new(r.x + 10, r.y + 14, r.w - 20, 24);
    let spots = |n: i32, p: R| (0..n).map(move |i| R::new(p.x + p.w * (2 * i + 1) / (2 * n) - 5, p.y + 7, 10, 10));
    match key {
        "dock_side" | "dock_hide" => {
            ui.cv.pxbox(screen, &BoxStyle::new(t.bg, t.border));
            let win = R::new(screen.x + 8, screen.y + 5, screen.w - 16, screen.h - 10);
            match (key, v) {
                ("dock_side", _) => ui.cv.fill(small(v), t.red),
                (_, "never") => {
                    ui.cv.fill(R::new(win.x, win.y, win.w, win.h - 7), t.surface_hi);
                    ui.cv.fill(small("bottom"), t.red);
                }
                (_, "always") => {
                    ui.cv.fill(win, t.surface_hi);
                    ui.cv.fill(R::new(screen.x + 14, screen.bottom() - 2, 32, 2), t.red);
                }
                _ => ui.cv.fill(small("bottom"), t.red),
            }
        }
        "dock_anim" => {
            // пять значков, средний под курсором
            let (n, base) = (5i32, r.y + 40);
            for i in 0..n {
                let d = (i - n / 2).abs();
                let (g, up) = match v {
                    "wave" => ([8, 5, 1][d as usize], 0),
                    "grow" if d == 0 => (8, 0),
                    "lift" if d == 0 => (0, 7),
                    _ => (0, 0),
                };
                let sz = 10 + g;
                let cx = r.x + r.w / 2 + (i - n / 2) * if v == "wave" { 18 } else { 16 };
                chip(ui, R::new(cx - sz / 2, base - sz - up, sz, sz), if d == 0 { t.red } else { t.dim });
            }
        }
        "dock_shape" => {
            // правый верхний угол панели крупно
            let p = R::new(r.x - 20, r.y + 12, r.w - 4, 60);
            ui.cv.push_clip(r);
            let mut one = Settings { dock_bg: "solid".into(), dock_border: true, dock_shadow: false, dock_blur: false, dock_opacity: 1.0, ..Settings::default() };
            one.dock_shape = v.into();
            crate::dock::panel_bg(&mut ui.cv, &t, &one, p, v, s.dock_radius.max(6));
            ui.cv.pop_clip();
        }
        "dock_bg" | "dock_look" => {
            let mut one = Settings { dock_shadow: false, dock_blur: false, ..Settings::default() };
            if key == "dock_look" {
                apply_look(&mut one, v);
            } else {
                one.dock_bg = v.into();
            }
            // под плашкой полосы «обоев»: стекло от сплошного отличает то, что сквозь него видно
            for i in 0..r.w / 12 {
                ui.cv.fill(R::new(r.x + i * 12, r.y, 6, r.h), t.surface);
            }
            let p = if one.dock_fill { R::new(r.x, r.bottom() - 24, r.w, 24) } else { strip };
            let shape = one.dock_shape.clone();
            crate::dock::panel_bg(&mut ui.cv, &t, &one, p, &shape, one.dock_radius.min(12));
            for (i, q) in spots(4, p).enumerate() {
                chip(ui, q, if i == 0 { t.red } else { t.dim });
            }
        }
        "dock_marks" => {
            let one = Settings { dock_marks: v.into(), dock_pad: 12, ..Settings::default() };
            let p = R::new(r.x, r.y + 2, r.w, r.h - 4);
            for (i, (n, f)) in [(1, 1.0), (3, 0.0)].into_iter().enumerate() {
                let mid = r.x + r.w * (2 * i as i32 + 1) / 4;
                chip(ui, R::new(mid - 9, r.y + 9, 18, 18), if i == 0 { t.red } else { t.dim });
                crate::dock::marks(&mut ui.cv, &t, &one, p, mid, n, f, false, false);
            }
        }
        "dock_label_style" => {
            let w = (ui.w(PX, "kitty") + 20).min(r.w - 8);
            crate::dock::label(ui, v, R::new(r.x + (r.w - w) / 2, r.y + (r.h - 22) / 2, w, 22), "kitty");
        }
        _ => {}
    }
}

/// ряд плиток: подпись, плитки с рисунком и названием; возвращает низ
fn pick_row(ui: &mut Ui, s: &Settings, b: R, y: i32, (caption, key, cur): (&str, &'static str, &str), all: &[Choice]) -> i32 {
    let t = ui.t;
    let y = if caption.is_empty() { y } else { ui.text_in(PX, R::new(b.x, y, b.w, 18), caption, t.text_dim); y + 22 };
    let n = all.len() as i32;
    let w = (b.w - (n - 1) * 8) / n;
    for (i, (v, name)) in all.iter().enumerate() {
        let r = R::new(b.x + i as i32 * (w + 8), y, w, 70);
        let (sel, hov) = (cur == *v, ui.hover(r));
        ui.cv.pxbox(r, &BoxStyle::new(if sel { t.selection } else { t.surface.alpha(0.5) }, if sel { t.ember } else if hov { t.red } else { t.border }));
        let inner = R::new(r.x + 2, r.y + 2, r.w - 4, 46);
        ui.cv.fill(inner, t.code_bg);
        ui.cv.push_clip(inner);
        sample(ui, s, inner, key, v);
        ui.cv.pop_clip();
        ui.text_center(PX, R::new(r.x + 2, r.y + 49, r.w - 4, 19), name, if sel { t.text_hi } else { t.text_dim });
        ui.zone(r, Act::SPick(key, v), Cur::Pointer);
    }
    y + 80
}

/// живой образец: настоящие значки ряда, метки, черта — по текущим настройкам, в натуральную величину
fn preview(ui: &mut Ui, st: &State, r: R) {
    let (t, s) = (ui.t, &st.set);
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, t.border));
    ui.cv.push_clip(r.inset(1));
    for i in 0..r.w / 24 {
        ui.cv.fill(R::new(r.x + i * 24, r.y + 1, 12, r.h - 2), t.surface.alpha(0.35));
    }
    let sz = s.dock_size.min(56);
    let (c, pad) = (sz + s.dock_gap, s.dock_pad);
    let n = ((r.w - 60 - 2 * pad) / c).clamp(1, 7);
    let th = sz + 2 * pad;
    let w = if s.dock_fill { r.w - 2 } else { n * c + 16 };
    let margin = if s.dock_fill { 1 } else { 10 };
    let p = R::new(r.x + (r.w - w) / 2, r.bottom() - th - margin, w, th);
    crate::dock::panel_bg(&mut ui.cv, &t, s, p, &s.dock_shape, s.dock_radius);
    // образец всегда лежит: метки рисуются как у нижнего края
    let flat = Settings { dock_side: "bottom".into(), dock_marks: s.dock_marks.clone(), dock_pad: pad, ..Settings::default() };
    let stock = ["system-file-manager", "utilities-terminal", "web-browser", "steam", "folder", "multimedia-video-player", "applications-games"];
    let x0 = r.x + (r.w - n * c) / 2;
    for i in 0..n {
        let mid = x0 + i * c + c / 2;
        let k = i as usize;
        let name = st.dock.items.get(k).map_or(stock[k], |i| i.icon.as_str());
        if k == 1 && s.dock_bg != "none" {
            ui.cv.pxbox(R::new(mid - sz / 2 - 4, p.y + 3, sz + 8, p.h - 6), &BoxStyle::new(t.selection.alpha(0.5), CLEAR));
        }
        let up = if s.dock_marks == "none" { 0 } else { 2 };
        ui.app_icon(name, mid - sz / 2, p.bottom() - pad - up - sz, sz, 1.0);
        if k < 3 {
            crate::dock::marks(&mut ui.cv, &t, &flat, p, mid, [1, 1, 3][k], if k == 1 { 1.0 } else { 0.0 }, false, false);
        }
    }
    ui.cv.blur.clear();
    ui.cv.pop_clip();
}

pub(crate) fn tab_dock(ui: &mut Ui, st: &State, b: R) {
    let (t, s) = (ui.t, &st.set);
    let half = (b.w - 20) / 2;
    let (lx, rx) = (b.x, b.x + half + 20);
    let mut y = title(ui, b.x, b.y, b.w, "док");
    let ph = (s.dock_size.min(56) + 2 * s.dock_pad + 34).max(96);
    preview(ui, st, R::new(b.x, y, b.w, ph));
    y += ph + 12;
    y = pick_row(ui, s, b, y, ("готовый вид — меняет всё разом, кроме размера значков", "dock_look", ""), &LOOKS);

    y = title(ui, b.x, y + 4, b.w, "что показывать");
    let mut pair = |ui: &mut Ui, a: (&str, &str, bool, &'static str), z: (&str, &str, bool, &'static str)| {
        ui.toggle(R::new(lx, y, half, 40), a.0, a.1, a.2, Act::SBool(a.3));
        ui.toggle(R::new(rx, y, half, 40), z.0, z.1, z.2, Act::SBool(z.3));
        y += 46;
    };
    pair(ui, ("показывать док", "закреплённое и открытые окна", s.dock, "dock"), ("открытые программы", "не только закреплённые", s.dock_running, "dock_running"));
    pair(ui, ("кнопка программ", "в начале дока", s.dock_launcher, "dock_launcher"), ("корзина", "в конце дока", s.dock_trash, "dock_trash"));
    pair(ui, ("подписи", "имя или заголовок окна", s.dock_labels, "dock_labels"), ("черта у закреплённых", "отделяет их от просто открытых", s.dock_sep, "dock_sep"));
    pair(ui, ("счётчики", "непрочитанное, ход загрузок", s.dock_badges, "dock_badges"), ("закрепить порядок", "значки не сдвинуть мышью", s.dock_locked, "dock_locked"));

    y = title(ui, b.x, y + 4, b.w, "место");
    y = pick_row(ui, s, b, y, ("край экрана", "dock_side", &s.dock_side), &SIDES);
    y = pick_row(ui, s, b, y, ("прятать", "dock_hide", &s.dock_hide), &HIDES);
    let slide = |ui: &mut Ui, x: i32, y: i32, name: &str, key: &'static str, v: i32, (from, to, step): (i32, i32, i32), text: String| {
        let seg = (to - from) / step;
        ui.slider(R::new(x, y, half, 40), name, (v - from) as f32 / (to - from) as f32, &text, seg, Act::SSlider(key, from as f32, to as f32, seg));
    };
    let px = |v: i32| format!("{v} px");
    slide(ui, lx, y, "отступ от края", "dock_margin", s.dock_margin, (0, 32, 2), px(s.dock_margin));
    ui.toggle(R::new(rx, y, half, 40), "во всю длину края", "как панель задач", s.dock_fill, Act::SBool("dock_fill"));
    y += 50;

    y = title(ui, b.x, y, b.w, "значки");
    slide(ui, lx, y, "размер значков", "dock_size", s.dock_size, (24, 64, 4), px(s.dock_size));
    slide(ui, rx, y, "под курсором", "dock_zoom", s.dock_zoom, (24, 128, 4), if matches!(s.dock_anim.as_str(), "wave" | "grow") { px(s.dock_zoom) } else { "—".into() });
    y += 46;
    slide(ui, lx, y, "промежуток", "dock_gap", s.dock_gap, (0, 32, 2), px(s.dock_gap));
    slide(ui, rx, y, "поля вокруг", "dock_pad", s.dock_pad, (4, 24, 2), px(s.dock_pad));
    y += 50;
    y = pick_row(ui, s, b, y, ("при наведении", "dock_anim", &s.dock_anim), &ANIMS);
    ui.toggle(R::new(lx, y, half, 40), "прыжок при запуске", "пока не появится окно", s.dock_bounce, Act::SBool("dock_bounce"));
    ui.toggle(R::new(rx, y, half, 40), "прыжок, когда зовут", "программа просит внимания", s.dock_urgent, Act::SBool("dock_urgent"));
    y += 50;
    y = pick_row(ui, s, b, y, ("метки окон", "dock_marks", &s.dock_marks), &MARKS);
    y = pick_row(ui, s, b, y, ("подпись под курсором", "dock_label_style", &s.dock_label_style), &LABELS);

    y = title(ui, b.x, y + 4, b.w, "панель");
    y = pick_row(ui, s, b, y, ("углы", "dock_shape", &s.dock_shape), &SHAPES);
    y = pick_row(ui, s, b, y, ("фон", "dock_bg", &s.dock_bg), &FILLS);
    slide(ui, lx, y, "радиус углов", "dock_radius", s.dock_radius, (0, 32, 2), px(s.dock_radius));
    let pct = (s.dock_opacity * 100.0).round() as i32;
    slide(ui, rx, y, "непрозрачность", "dock_opacity", pct, (10, 100, 5), format!("{pct}%"));
    y += 46;
    let third = (b.w - 40) / 3;
    for (i, (name, on, key)) in [("рамка", s.dock_border, "dock_border"), ("тень", s.dock_shadow, "dock_shadow"), ("размытие", s.dock_blur, "dock_blur")].into_iter().enumerate() {
        ui.toggle(R::new(b.x + i as i32 * (third + 20), y, third, 26), name, "", on, Act::SBool(key));
    }
    y += 36;

    y = title(ui, b.x, y, b.w, "закреплённые");
    let mut x = b.x;
    for id in s.dock_pins.iter() {
        let Some(a) = st.apps.iter().find(|a| &a.id == id) else { continue };
        if x + 30 > b.right() {
            (x, y) = (b.x, y + 36);
        }
        let r = R::new(x, y, 30, 30);
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if hov { t.red } else { t.border }));
        ui.app_icon(&a.icon, r.x + 3, r.y + 3, 24, 1.0);
        ui.zone(r, Act::DockPin(id.clone(), 0), Cur::Pointer);
        x += 36;
    }
    ui.text_in(PX, R::new(b.x, y + 36, b.w, 18), "щелчок — убрать · порядок меняют мышью прямо в доке", t.text_faint);
}

impl App {
    /// щелчок по плитке выбора
    pub(crate) fn dock_pick(&mut self, key: &str, v: &str) {
        let s = &mut self.st.set;
        if key == "dock_look" {
            apply_look(s, v);
        } else if let Some(f) = field(s, key) {
            *f = v.into();
        }
        self.settings_changed();
        self.sync_dock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tile_survives_sanitize() {
        for (key, all) in [("dock_side", &SIDES[..]), ("dock_hide", &HIDES), ("dock_anim", &ANIMS), ("dock_shape", &SHAPES), ("dock_bg", &FILLS), ("dock_marks", &MARKS), ("dock_label_style", &LABELS)] {
            for (v, _) in all {
                let mut s = Settings::default();
                *field(&mut s, key).unwrap() = v.to_string();
                s.sanitize();
                assert_eq!(field(&mut s, key).unwrap(), v, "{key}");
            }
        }
    }

    #[test]
    fn looks_are_valid_and_keep_icon_size_and_pins() {
        for (v, _) in LOOKS {
            let mut s = Settings { dock_size: 52, dock_pins: vec!["x".into()], ..Settings::default() };
            // у чистых настроек sanitize дописывает своё (плитки панели) — это не про вид дока
            s.sanitize();
            apply_look(&mut s, v);
            let mut clean = s.clone();
            clean.sanitize();
            assert!(s.to_json() == clean.to_json() && s.dock_size == 52 && s.dock_pins.len() == 1, "{v}");
        }
    }
}
