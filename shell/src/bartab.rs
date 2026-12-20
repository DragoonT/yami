// Настройки → бар: модули фишками в три ряда (слева, по центру, справа), перетаскивание между
// рядами и из списка «добавить» (встроенные модули и скрипты бара), отступы и вид разделителей.

use crate::app::{App, SKind, State};
use crate::config::ALL_MODULES;
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::*;
use crate::ui::{Act, Cur, Tone, Ui};

/// имя группы модулей: у бокового бара левая — сверху, правая — снизу
pub(crate) fn side_name(i: usize, vert: bool) -> &'static str {
    if vert {
        ["сверху", "по центру", "снизу"][i]
    } else {
        ["слева", "по центру", "справа"][i]
    }
}

/// перетаскивание модулей бара во вкладке «бар»
#[derive(Default)]
pub struct BarEd {
    pub drag: Option<BDrag>,
    /// места фишек без перетаскиваемой: (сторона, индекс, прямоугольник) — для попадания
    pub rects: std::cell::RefCell<Vec<(usize, usize, R)>>,
    /// ряды сторон (куда можно бросить)
    pub areas: std::cell::Cell<[R; 3]>,
    /// раздел вкладки: 0 — модули, 1 — вид (форма, отступы, разделители), 2 — рабочие столы
    pub page: u8,
    /// раздел «столы»: чей набор правим ("" — композитора этого сеанса), поле своих подписей
    pub comp: &'static str,
    pub labels: crate::ui::Field,
}

pub struct BDrag {
    /// откуда: сторона и индекс, или новый модуль из «добавить»
    pub from: Option<(usize, usize)>,
    pub name: String,
    pub x: i32,
    pub y: i32,
    /// где схватили фишку
    pub off: (i32, i32),
    pub target: Option<(usize, usize)>,
    /// когда сменилось место — раскрываем щель
    pub at: std::time::Instant,
}

pub(crate) fn mod_name(m: &str) -> &str {
    // модуль-скрипт — по имени файла
    if let Some(n) = m.strip_prefix("x:") {
        return n;
    }
    ALL_MODULES.iter().find(|x| x.0 == m).map(|x| x.1).unwrap_or(m)
}

pub(crate) fn chip_w(ui: &mut Ui, m: &str) -> i32 {
    // ручка 16 + содержимое + крестик 20
    if m == "sep" {
        16 + 12 + 20
    } else {
        16 + ui.w(PX, mod_name(m)) + 4 + 20
    }
}

/// фишки строками в area (перенос по ширине); высота ряда 24, шаг 28
pub(crate) fn flow(ws: &[i32], area: R) -> Vec<R> {
    let (mut x, mut y) = (area.x + 4, area.y + 4);
    ws.iter()
        .map(|&w| {
            if x + w > area.right() - 4 && x > area.x + 4 {
                x = area.x + 4;
                y += 28;
            }
            let r = R::new(x, y, w, 24);
            x += w + 6;
            r
        })
        .collect()
}

pub(crate) fn chip(ui: &mut Ui, r: R, m: &str, lifted: bool) {
    let t = ui.t;
    let hov = ui.hover(r) && !lifted;
    let st = BoxStyle::new(if lifted || hov { t.surface_hi } else { t.surface }, if lifted { t.ember } else if hov { t.red } else { t.border }).bevel(true);
    ui.cv.pxbox(r, &if lifted { st.shadow(4) } else { st });
    // ручка: 2×3 точки
    let gc = if hov || lifted { t.red } else { t.text_faint };
    for i in 0..3 {
        for j in 0..2 {
            ui.cv.fill(R::new(r.x + 5 + j * 4, r.cy() - 5 + i * 4, 2, 2), gc);
        }
    }
    if m == "sep" {
        ui.cv.sep(r.x + 20, r.cy(), t.text_dim);
    } else {
        ui.text_in(PX, R::new(r.x + 16, r.y, r.w - 36, r.h), mod_name(m), t.text);
    }
}

pub(crate) fn tab_bar(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let ed = &st.bar_ed;
    let drag = ed.drag.as_ref();
    // три раздела: модули (перетаскивание), вид (форма бара, отступы, разделители), рабочие столы;
    // кнопки — по ширине надписи на языке интерфейса, заголовку раздела — что осталось
    let pages = [("модули", "menu", "bar_page_mods"), ("вид", "eye", "bar_page_look"), ("столы", "grid", "bar_page_ws")];
    let ws: Vec<i32> = pages.iter().map(|p| (ui.w(PX, p.0) + 14 + 7 + 20).max(72)).collect();
    let total = ws.iter().sum::<i32>() + 6 * (pages.len() as i32 - 1);
    let mut x = b.right() - total;
    for (i, ((label, icon, act), w)) in pages.iter().zip(&ws).enumerate() {
        ui.button(R::new(x, b.y - 3, *w, 22), label, icon, Tone::Ghost, ed.page as usize == i, true, Act::SCycle(act));
        x += w + 6;
    }
    let tw = b.w - total - 12;
    match ed.page {
        1 => return tab_bar_look(ui, st, b, tw),
        2 => return crate::workspaces::tab(ui, st, b, tw),
        _ => {}
    }
    let mut y = title(ui, b.x, b.y, tw, "модули бара");
    // живое мини-превью бара прямо над зонами (как в Hikari)
    y = bar_preview(ui, st, R::new(b.x, y, b.w, 46));
    // подсказка — строкой ниже: рядом с кнопками разделов ей тесно на любом языке
    ui.text_in(PX, R::new(b.x, y, b.w, 20), "тащи мышкой между рядами, × убирает", t.text_faint);
    y += 22;
    let sides = [&s.bar_left, &s.bar_center, &s.bar_right];
    let mut areas = [R::new(0, 0, 0, 0); 3];
    let mut hit = vec![];
    let lw = 96;
    for (si, list) in sides.iter().enumerate() {
        ui.text_in(PX, R::new(b.x, y + 4, lw - 6, 20), side_name(si, crate::bar::vert(&st.set)), t.red);
        // без перетаскиваемой фишки
        let items: Vec<(usize, &String)> = list.iter().enumerate().filter(|(i, _)| drag.and_then(|d| d.from) != Some((si, *i))).collect();
        let ws: Vec<i32> = items.iter().map(|(_, m)| chip_w(ui, m)).collect();
        let mut area = R::new(b.x + lw, y, b.w - lw, 32);
        let base = flow(&ws, area);
        // щель под фишку там, куда её несут: раскрывается ступенями по 2 px
        let mut shown_ws = ws.clone();
        let mut gap_at = None;
        if let Some(d) = drag {
            if let Some((ts, ti)) = d.target {
                if ts == si {
                    let full = chip_w(ui, &d.name);
                    let dur = if s.anim() { 110.0 * s.anim_speed.max(0.1) } else { 0.0 };
                    let k = if dur <= 0.0 { 1.0 } else { (d.at.elapsed().as_millis() as f32 / dur).min(1.0) };
                    if k < 1.0 {
                        ui.anim = true;
                    }
                    let w = (((full as f32 * (1.0 - (1.0 - k) * (1.0 - k))) / 2.0).round() as i32 * 2).max(2);
                    let ti = ti.min(shown_ws.len());
                    shown_ws.insert(ti, w);
                    gap_at = Some(ti);
                }
            }
        }
        let shown = flow(&shown_ws, area);
        let rows_h = shown.iter().chain(base.iter()).map(|r| r.bottom()).max().unwrap_or(area.y + 28) - area.y + 4;
        area.h = rows_h.max(32);
        let target_here = drag.and_then(|d| d.target).map(|t| t.0 == si).unwrap_or(false);
        ui.cv.pxbox(area, &BoxStyle::new(t.code_bg, if target_here { t.red } else { t.border }));
        let mut k = 0;
        for (j, r) in shown.iter().enumerate() {
            if Some(j) == gap_at {
                ui.cv.ants(*r, t.ember, 2, 0);
                continue;
            }
            let (i, m) = items[k];
            k += 1;
            chip(ui, *r, m, false);
            ui.zone(*r, Act::SModDrag(si, i), Cur::Grab);
            if drag.is_none() {
                ui.ghost(R::new(r.right() - 20, r.y + 2, 18, 20), "close", Act::SModDel(si, i));
            }
        }
        for (j, r) in base.iter().enumerate() {
            hit.push((si, j, *r));
        }
        areas[si] = area;
        y += area.h + 6;
    }
    *ed.rects.borrow_mut() = hit;
    ed.areas.set(areas);
    // добавить: всё, чего нет в баре, и разделитель (их можно сколько угодно)
    y += 4;
    ui.text_in(PX, R::new(b.x, y, b.w - 190, 20), "добавить — тащи в бар или кликни:", t.text_dim);
    // заметный вход для своих скрипт-модулей (#52)
    ui.button(R::new(b.right() - 180, y - 4, 180, 24), "папка скриптов", "folder", Tone::Ghost, false, true, Act::SCycle("scripts_open"));
    y += 24;
    let all: Vec<&String> = s.bar_left.iter().chain(&s.bar_center).chain(&s.bar_right).collect();
    // и модули-скрипты из ~/.config/yami/scripts
    let plugs = crate::plugins::available();
    let free: Vec<&str> = ALL_MODULES.iter().map(|m| m.0).chain(plugs.iter().map(|p| p.as_str())).filter(|id| *id == "sep" || !all.iter().any(|m| m == id)).collect();
    let ws: Vec<i32> = free.iter().map(|m| chip_w(ui, m)).collect();
    let rs = flow(&ws, R::new(b.x - 4, y - 4, b.w + 8, 0));
    for (r, id) in rs.iter().zip(&free) {
        chip(ui, *r, id, false);
        ui.cv.icon("plus", r.right() - 17, r.cy() - 7, 2, t.text_faint);
        ui.zone(*r, Act::SModNew(id.to_string()), Cur::Grab);
    }
    // фишка в руке — поверх всего
    if let Some(d) = drag {
        yami_px::gfx::text_layer();
        let w = chip_w(ui, &d.name);
        chip(ui, R::new(d.x - d.off.0, d.y - d.off.1 - 2, w, 24), &d.name, true);
    }
}

/// живое мини-превью бара с текущими цветами, формой и модулями
fn bar_preview(ui: &mut Ui, st: &State, r: R) -> i32 {
    let t = ui.t;
    let s = &st.set;
    ui.cv.pxbox(r, &BoxStyle::new(t.bg, t.border));
    let inner = r.inset(4);
    ui.cv.push_clip(inner);
    if let Some(img) = &st.wall {
        let k = (inner.w as f32 / img.w.max(1) as f32).max(inner.h as f32 / img.h.max(1) as f32);
        let (dw, dh) = ((img.w as f32 * k).ceil() as i32, (img.h as f32 * k).ceil() as i32);
        ui.cv.image_scaled(img, R::new(inner.x + (inner.w - dw) / 2, inner.y + (inner.h - dh) / 2, dw, dh), 1.0);
    }
    let bh = 22;
    let pad = if s.bar_float || s.bar_islands { 6 } else { 0 };
    let bar = R::new(inner.x + pad, inner.y + (inner.h - bh) / 2, inner.w - pad * 2, bh);
    let draw_pill = |ui: &mut Ui, pr: R| {
        ui.cv.pxbox(pr, &BoxStyle::new(t.glass_panel(), t.border).shadow(if s.bar_float || s.bar_islands { 2 } else { 0 }));
    };
    if !s.bar_islands {
        draw_pill(ui, bar);
    }
    let chip_len = |m: &str| match m {
        "sep" => 5,
        "workspaces" => 36,
        "tasks" => 54,
        "clock" => 36,
        "media" => 44,
        _ => 18,
    };
    let draw_mod = |ui: &mut Ui, x: i32, m: &str| -> i32 {
        let w = chip_len(m);
        if m == "sep" {
            ui.cv.fill(R::new(x + 2, bar.y + 6, 1, bar.h - 12), t.border);
            return w + 3;
        }
        let mr = R::new(x, bar.y + 3, w, bar.h - 6);
        if s.bar_islands {
            draw_pill(ui, R::new(x - 2, bar.y, w + 4, bar.h));
        }
        let col = match m {
            "launcher" | "workspaces" | "clock" => t.red,
            "tasks" | "media" => t.surface_hi,
            _ => t.text_faint.alpha(0.65),
        };
        if m == "workspaces" {
            for i in 0..3 {
                ui.cv.fill(R::new(mr.x + i * 11, mr.y + 4, 8, 8), if i == 0 { t.red } else { t.border });
            }
        } else if m == "clock" {
            ui.cv.fill(R::new(mr.x + 2, mr.y + 5, mr.w - 4, 6), t.text_dim);
        } else {
            ui.cv.fill(R::new(mr.x + 2, mr.y + 4, mr.w - 4, 8), col);
        }
        w + if s.bar_islands { 8 } else { 4 }
    };
    // слева
    let mut lx = bar.x + 6;
    for m in &s.bar_left {
        if lx > bar.x + bar.w / 2 - 20 {
            break;
        }
        lx += draw_mod(ui, lx, m);
    }
    // справа
    let rtot: i32 = s.bar_right.iter().map(|m| chip_len(m) + if s.bar_islands { 8 } else { 4 }).sum();
    let mut rx = (bar.right() - 6 - rtot).max(lx + 10);
    for m in &s.bar_right {
        if rx + chip_len(m) > bar.right() - 4 {
            break;
        }
        rx += draw_mod(ui, rx, m);
    }
    // по центру
    let ctot: i32 = s.bar_center.iter().map(|m| chip_len(m) + if s.bar_islands { 8 } else { 4 }).sum();
    let mut cx = (bar.x + (bar.w - ctot) / 2).max(lx + 6);
    for m in &s.bar_center {
        if cx + chip_len(m) > rx - 6 {
            break;
        }
        cx += draw_mod(ui, cx, m);
    }
    ui.cv.pop_clip();
    r.bottom() + 8
}

/// вкладка «бар» → вид: форма бара, отступы, разделители, вид часов и процессора
fn tab_bar_look(ui: &mut Ui, st: &State, b: R, tw: i32) {
    let t = ui.t;
    let s = &st.set;
    // где и какой: слева схема экрана (край — щелчком прямо по ней), справа форма
    let mut y = title(ui, b.x, b.y, tw, "где бар и какой");
    let cw = (b.w - 24) / 3;
    let col = |i: i32| b.x + i * (cw + 12);
    let mw = cw + 12 + cw / 2;
    let mh = crate::screenmap::draw(ui, st, R::new(b.x + 4, y + 4, mw - 8, 200), crate::screenmap::Pick::Bar);
    let rx = b.x + mw + 12;
    let rw = b.right() - rx;
    let edge = crate::widgets::name_of(crate::bar::EDGES, &s.bar_pos);
    opt_btn(ui, R::new(rx, y + 4, rw, 26), "край экрана", edge, Act::SCycle("bar_pos"));
    ui.toggle(R::new(rx, y + 38, rw, 40), "плавает", "отступ от краёв, тень", s.bar_float, Act::SBool("bar_float"));
    ui.toggle(R::new(rx, y + 84, rw, 40), "островки", "каждый модуль — своя плашка", s.bar_islands, Act::SBool("bar_islands"));
    ui.toggle(R::new(rx, y + 130, rw, 40), "раздельный", "три плашки: начало, центр, конец", s.bar_split, Act::SBool("bar_split"));
    let len = if crate::bar::vert(s) { "высота, %" } else { "ширина, %" };
    num_btn(ui, R::new(rx, y + 176, rw, 26), len, s.num("bar_width_pc"), "bar_width_pc");
    num_btn(ui, R::new(rx, y + 208, rw, 26), "отступ от краёв", s.num("bar_margin"), "bar_margin");
    let align = if s.bar_center_align != "after-left" { "по центру" } else if crate::bar::vert(s) { "под верхними" } else { "за левыми" };
    opt_btn(ui, R::new(rx, y + 240, rw, 26), "модули середины", align, Act::SCycle("bar_center_align"));
    let shape = if s.bar_islands {
        "островки модулей"
    } else if s.bar_split {
        "раздельный (3 плашки)"
    } else if crate::bar::strip(s) {
        if crate::bar::vert(s) { "столбец во всю высоту" } else { "полоса во всю ширину" }
    } else if s.bar_float {
        "плашка с отступом"
    } else {
        "плашка у края"
    };
    ui.text_in(PX, R::new(rx + 4, y + 272, rw - 4, 20), shape, t.text_faint);
    let mut bot = y + 292;
    if crate::bar::vert(s) {
        bot += ui.wrap(PX, R::new(rx + 4, y + 292, rw - 4, 40), "сбоку: левые модули сверху, правые снизу", t.text_faint, 2);
    }
    ui.wrap(PX, R::new(b.x + 4, y + mh + 4, mw - 8, 40), "щёлкни край на схеме — бар переедет туда", t.text_faint, 2);
    y = bot.max(y + mh + 24) + 10;
    y += 40;
    y = title(ui, b.x, y, b.w, "отступы и разделители");
    let style = match s.bar_sep.as_str() {
        "line" => "черта",
        "blocks" => "клетки",
        "gap" => "пусто",
        _ => "точки",
    };
    let color = match s.bar_sep_color.as_str() {
        "accent" => "акцент",
        "dim" => "тусклый",
        _ => "рамка",
    };
    let cpu = match s.cpu_style.as_str() {
        "graph" => "график",
        "number" => "число",
        _ => "шкала",
    };
    // два столбца: подписи на любом из восьми языков влезают целиком; числа — стрелками или колесом
    let hw = (b.w - 12) / 2;
    let mut i = 0;
    let mut cell = |y: &mut i32| {
        let r = R::new(b.x + (i % 2) * (hw + 12), *y, hw, 26);
        i += 1;
        if i % 2 == 0 {
            *y += 32;
        }
        r
    };
    opt_btn(ui, cell(&mut y), "разделитель", style, Act::SCycle("bar_sep"));
    opt_btn(ui, cell(&mut y), "цвет", color, Act::SCycle("bar_sep_color"));
    num_btn(ui, cell(&mut y), "ширина", s.num("bar_sep_w"), "bar_sep_w");
    num_btn(ui, cell(&mut y), "промежуток", s.num("bar_gap"), "bar_gap");
    let (pl, pr) = if crate::bar::vert(s) { ("край сверху", "край снизу") } else { ("край слева", "край справа") };
    num_btn(ui, cell(&mut y), pl, s.num("bar_pad_l"), "bar_pad_l");
    num_btn(ui, cell(&mut y), pr, s.num("bar_pad_r"), "bar_pad_r");
    num_btn(ui, cell(&mut y), "до окон", s.num("bar_mid"), "bar_mid");
    num_btn(ui, cell(&mut y), "зазор окон", s.num("bar_task_gap"), "bar_task_gap");
    num_btn(ui, cell(&mut y), "кнопка окна", s.num("task_width"), "task_width");
    opt_btn(ui, cell(&mut y), "цп/память", cpu, Act::SCycle("cpu_style"));
    // #11: трей одной стрелкой, температура столбиком
    opt_btn(ui, cell(&mut y), "трей", if s.tray_mode == "arrow" { "стрелкой" } else { "значки" }, Act::SCycle("tray_mode"));
    opt_btn(ui, cell(&mut y), "температура", if s.temp_style == "compact" { "коротко" } else { "как цп" }, Act::SCycle("temp_style"));
    // #13: эквалайзер модуля и всплывашки музыки, что всплывашка показывает
    let eq = if s.media_viz == "off" { "выкл" } else { crate::widgets::name_of(crate::widgets::STYLES, &s.media_viz) };
    opt_btn(ui, cell(&mut y), "эквалайзер", eq, Act::SCycle("media_viz"));
    opt_btn(ui, cell(&mut y), "всплывашка музыки", crate::widgets::name_of(crate::config::MEDIA_VIEWS, &s.media_view), Act::SCycle("media_view"));
    y += 6;
    // переключатели — в три столбца, они короче
    let toggles: [(&str, bool, &'static str); 8] = [
        ("часы с секундами", s.clock_seconds, "clock_seconds"),
        ("дата в часах", s.clock_date, "clock_date"),
        ("трей клетками", s.tray_pixel, "tray_pixel"),
        // #21: ноутбук от сети — заряженная батарея в баре не нужна
        ("прятать полную батарею", s.bat_hide_full, "bat_hide_full"),
        ("приватность: микрофон", s.privacy_mic, "privacy_mic"),
        ("камера", s.privacy_cam, "privacy_cam"),
        ("показ экрана", s.privacy_screen, "privacy_screen"),
        ("12-часовой формат", s.clock_12, "clock_12"),
    ];
    for (j, (label, on, k)) in toggles.into_iter().enumerate() {
        if !k.is_empty() {
            ui.toggle(R::new(b.x + (j as i32 % 2) * (hw + 12), y + (j as i32 / 2) * 32, hw, 26), label, "", on, Act::SBool(k));
        }
    }
    y += 4 * 32 + 8;
    // панель управления (control.rs): какие плитки в её ряду, по порядку включения
    y = title(ui, b.x, y, b.w, "панель управления — ПКМ по пустому месту бара");
    let n = s.control_tiles.len();
    for (i, (k, label, _)) in crate::control::TILES.iter().enumerate() {
        let on = s.control_tiles.iter().any(|x| x == k);
        // ряд полон — новые не включаются
        let can = on || n < crate::control::MAX;
        let r = R::new(col(i as i32 % 3), y + (i as i32 / 3) * 32, cw, 26);
        if can {
            ui.toggle(r, label, "", on, Act::SCtlTile(k));
        } else {
            ui.toggle(r, label, "", false, Act::Block);
        }
    }
    y += crate::control::TILES.len().div_ceil(3) as i32 * 32;
    ui.text_in(PX, R::new(b.x, y, b.w, 20), &crate::tf!("в ряду до {} плиток", "up to {} tiles in the row", "até {} blocos na fileira", crate::control::MAX), t.text_faint);
}

impl App {
    /// тащим фишку модуля: место считаем по рядам последнего кадра
    pub fn bar_drag(&mut self, a: &Act, zone: R, press: (f64, f64), x: f64, y: f64) {
        let (x, y) = (x as i32, y as i32);
        if self.st.bar_ed.drag.is_none() {
            let (from, name) = match a {
                Act::SModDrag(si, i) => {
                    let l = [&self.st.set.bar_left, &self.st.set.bar_center, &self.st.set.bar_right][*si];
                    let Some(m) = l.get(*i) else { return };
                    (Some((*si, *i)), m.clone())
                }
                Act::SModNew(id) => (None, id.to_string()),
                _ => return,
            };
            let off = (press.0 as i32 - zone.x, press.1 as i32 - zone.y);
            self.st.bar_ed.drag = Some(BDrag { from, name, x, y, off, target: None, at: std::time::Instant::now() });
        }
        let areas = self.st.bar_ed.areas.get();
        let side = areas.iter().position(|r| R::new(r.x - 8, r.y - 8, r.w + 16, r.h + 16).contains(x as f64, y as f64));
        let target = side.map(|si| {
            let n = self.st.bar_ed.rects.borrow().iter().filter(|(s, _, r)| *s == si && (r.bottom() <= y || (r.y <= y + 2 && r.x + r.w / 2 < x))).count();
            (si, n)
        });
        let Some(d) = self.st.bar_ed.drag.as_mut() else { return };
        (d.x, d.y) = (x, y);
        if d.target != target {
            d.target = target;
            d.at = std::time::Instant::now();
        }
        self.dirty(&SKind::Modal);
    }

    /// отпустили: переставить (мимо рядов — фишка возвращается на место)
    pub fn bar_drop(&mut self) {
        let Some(d) = self.st.bar_ed.drag.take() else { return };
        if let Some((ts, ti)) = d.target {
            let s = &mut self.st.set;
            if let Some((fs, fi)) = d.from {
                let l = s.side_mut(fs);
                if fi < l.len() {
                    l.remove(fi);
                }
            }
            let l = s.side_mut(ts);
            let ti = ti.min(l.len());
            l.insert(ti, d.name);
            self.settings_changed();
        }
        self.dirty(&SKind::Modal);
    }
}
