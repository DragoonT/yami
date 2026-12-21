// Панель управления (центр управления #39): модуль бара `control`, Mod+A, ПКМ по пустому
// месту бара или `yami msg control`. Слева — вертикальная рейка вкладок (быстрый переход между
// главной панелью, звуком, сетью, bluetooth, музыкой, системой, батареей, погодой, календарём и
// яркостью). На главной — широкая карточка часов поверх обоев с аптаймом и кофеином, строка музыки
// (если играет), нижняя полоса с двумя горизонтальными ползунками (громкость и яркость) и плитками
// быстрых действий, и строка расположения бара внизу. Здесь же — всплывашка яркости (#38).

use crate::app::{App, SKind, State};
use crate::clock::{local_now, RU_DAY_FULL, RU_MON};
use crate::font::{self, PX};
use crate::gfx::{BoxStyle, R};
use crate::ui::{Act, Cur, Tone, Ui};

/// вкладки вертикальной рейки панели управления: вид всплывашки, значок, подпись
pub const RAIL_TABS: &[(&str, &str, &str)] = &[
    ("control", "grid", "панель"),
    ("sound", "speaker", "звук"),
    ("net", "wifi", "сеть"),
    ("bt", "bt", "Bluetooth"),
    ("media", "music", "музыка"),
    ("sys", "cpu", "система"),
    ("profile", "bolt", "батарея"),
    ("weather", "cloud", "погода"),
    ("cal", "cal", "календарь"),
    ("bright", "sun", "яркость"),
];

/// ширина вертикальной рейки вкладок с разделителем
pub const RAIL: i32 = 44;

/// доступные вкладки рейки с учётом железа (BT/батарея не мешаются, если их нет)
pub fn rail_tabs(st: &State) -> Vec<(&'static str, &'static str, &'static str)> {
    RAIL_TABS
        .iter()
        .copied()
        .filter(|(k, _, _)| match *k {
            "bt" => st.bt.present || st.set.show_all_tabs,
            "profile" => st.sys.bat.is_some() || st.prof.present || st.set.show_all_tabs,
            _ => true,
        })
        .collect()
}

/// соседняя вкладка рейки (колесо мыши над рейкой)
pub fn rail_step(st: &State, kind: &str, up: bool) -> &'static str {
    let v = rail_tabs(st);
    if v.is_empty() {
        return "control";
    }
    let i = v.iter().position(|t| t.0 == kind).unwrap_or(0);
    let n = v.len();
    v[if up { (i + n - 1) % n } else { (i + 1) % n }].0
}

/// минимальная высота окна под рейку, чтобы все иконки не сплющились
pub fn rail_min_h(st: &State) -> i32 {
    let n = rail_tabs(st).len() as i32;
    (n * 28 + (n - 1).max(0) * 3 + 24).max(260)
}

/// вертикальная рейка вкладок слева от содержимого панели управления
pub fn rail(ui: &mut Ui, st: &State, kind: &str, r: R) {
    let t = ui.t;
    let tabs = rail_tabs(st);
    let n = tabs.len() as i32;
    if n == 0 {
        return;
    }
    let gap = 4;
    let cell = ((r.h - (n - 1) * gap) / n).clamp(24, 34);
    let total = n * cell + (n - 1) * gap;
    let y0 = r.y + ((r.h - total) / 2).max(0);
    for (i, (k, icon, _)) in tabs.into_iter().enumerate() {
        let c = R::new(r.x, y0 + i as i32 * (cell + gap), r.w, cell);
        let on = k == kind;
        let hov = ui.hover(c);
        if on {
            ui.cv.pxbox(c, &BoxStyle::new(t.red, t.ember).bevel(true));
        } else if hov {
            ui.cv.pxbox(c, &BoxStyle::new(t.surface_hi, t.red.fade(0.6)));
        }
        let fg = if on { t.on_accent } else if hov { t.text_hi } else { t.text_dim };
        ui.cv.icon(icon, c.x + (c.w - 14) / 2, c.y + (c.h - 14) / 2, 2, fg);
        ui.zone(c, Act::CtlTab(k), Cur::Pointer);
    }
    ui.cv.fill(R::new(r.right() + 4, r.y, 1, r.h), t.border.fade(0.75));
}

/// плитки: ключ, подпись (подсказка при наведении), значок
pub const TILES: &[(&str, &str, &str)] = &[
    ("wifi", "Wi-Fi", "wifi"),
    ("bt", "Bluetooth", "bt"),
    ("dnd", "не беспокоить", "bellx"),
    ("night", "ночной свет", "moon"),
    ("caffeine", "не засыпать", "coffee"),
    ("rotate", "автоповорот", "rotate"),
    ("mic", "микрофон", "mic"),
    ("mute", "звук", "speaker"),
    ("theme", "светлая тема", "sun"),
    ("curtain", "шторка", "eye"),
    ("settings", "настройки", "gear"),
    ("lock", "заблокировать", "lock"),
    ("power", "питание", "power"),
];
/// плиток в ряду — сколько квадратов влезает в нижнюю полосу рядом с ползунками
pub const MAX: usize = 5;
/// высота карточки часов, строки музыки, нижней полосы (ползунки + плитки) и строки бара
const TOP_H: i32 = 152;
const MEDIA_H: i32 = 46;
const STRIP_H: i32 = 72;
const FOOT_H: i32 = 26;

/// размер содержимого главной панели (без рейки — её добавляет popups::size)
pub fn size(st: &State) -> (i32, i32) {
    let media = if st.media.title.is_empty() { 0 } else { MEDIA_H + 10 };
    (512, 24 + TOP_H + 10 + media + STRIP_H + 14 + FOOT_H + 4)
}

/// плитка горит
fn lit(st: &State, k: &str) -> bool {
    match k {
        "wifi" => st.net.wifi_present && st.net.wifi_on,
        "bt" => st.bt.powered,
        "dnd" => st.set.dnd,
        "night" => st.night.on,
        "caffeine" => st.caffeine,
        "rotate" => st.set.auto_rotate,
        "mic" => !st.audio.mic_muted,
        "mute" => !st.audio.muted,
        "theme" => st.set.light,
        "curtain" => st.curtain.is_some(),
        _ => false,
    }
}

/// что делает плитка: действие шелла, которое уже есть у его панелей
fn act_of(st: &State, k: &str) -> Act {
    match k {
        "wifi" => Act::Wifi(!st.net.wifi_on),
        "bt" => Act::BtPower(!st.bt.powered),
        "dnd" => Act::Dnd,
        "night" => Act::NightToggle,
        "caffeine" => Act::Caffeine,
        "rotate" => Act::SBool("auto_rotate"),
        "mic" => Act::MicMute,
        "mute" => Act::VolMute,
        "theme" => Act::SCycle(if st.set.light { "theme_dark" } else { "theme_light" }),
        "curtain" => Act::Curtain,
        "settings" => Act::Settings,
        "lock" => Act::LockNow,
        "power" => Act::Power,
        _ => Act::Block,
    }
}

/// страница плитки: подробности — всплывашка того же модуля бара
fn page_of(k: &str) -> Option<&'static str> {
    match k {
        "wifi" => Some("net"),
        "bt" => Some("bt"),
        "mute" | "mic" => Some("sound"),
        _ => None,
    }
}

/// значок по состоянию: колокольчик и звук — перечёркнуты
fn icon_of(st: &State, k: &str, icon: &'static str) -> &'static str {
    match k {
        "dnd" if !st.set.dnd => "bell",
        "mute" if st.audio.muted => "mute",
        _ => icon,
    }
}

/// время работы системы из /proc/uptime (читается при отрисовке панели — она открыта недолго)
fn uptime() -> String {
    let s = std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok()).unwrap_or(0.0) as u64;
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if d > 0 {
        crate::tf!("работает {} д {} ч {} мин", "up {} d {} h {} min", "ligado há {} d {} h {} min", d, h, m)
    } else {
        crate::tf!("работает {} ч {} мин", "up {} h {} min", "ligado há {} h {} min", h, m)
    }
}

/// ширина левой зоны значка внутри горизонтального ползунка
pub const HSLIDER_ICON_W: i32 = 28;

/// горизонтальный ползунок с заливкой от значка внутри и процентом справа
fn hslider(ui: &mut Ui, r: R, icon: &str, range: (f32, f32), off: bool, act: Act, page: &'static str) {
    let (v, max) = range;
    let t = ui.t;
    let hov = act != Act::Block && ui.hover(r);
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, if hov { t.red } else { t.border }).bevel(true));
    let inner = r.inset(2);
    let frac = if off { 0.0 } else { (v / max.max(1.0)).clamp(0.0, 1.0) };
    let over = !off && v > 1.005;
    let fw = if off { 0 } else { (HSLIDER_ICON_W + ((inner.w - HSLIDER_ICON_W) as f32 * frac).round() as i32).min(inner.w) };
    if fw > 0 {
        ui.cv.fill(R::new(inner.x, inner.y, fw, inner.h), if over { t.ember } else { t.red });
    }
    let lit = fw >= HSLIDER_ICON_W;
    let icon_col = if off { t.text_faint } else if lit { t.on_accent } else { t.red };
    ui.cv.icon(icon, inner.x + 7, inner.y + (inner.h - 14) / 2, 2, icon_col);
    let pct = if off { "—".to_string() } else { format!("{}%", (v * 100.0).round()) };
    let pw = ui.w(PX, &pct);
    let px = inner.right() - pw - 6;
    let over_txt = fw >= px - 2;
    ui.cv.text_in(ui.f, PX, R::new(px, inner.y, pw + 2, inner.h), &pct, if off { t.text_faint } else if over_txt { t.on_accent } else { t.text });
    if act != Act::Block {
        ui.zone(r, act, Cur::Pointer);
    }
    // клик по значку слева — открыть подробную вкладку (звук / яркость)
    let icon_r = R::new(r.x, r.y, HSLIDER_ICON_W + 2, r.h);
    ui.zone(icon_r, Act::CtlPage(page), Cur::Pointer);
}

pub fn draw(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    const GAP: i32 = 8;
    // широкая карточка часов поверх обоев под мягкой вуалью
    let card = R::new(b.x, b.y, b.w, TOP_H);
    ui.cv.pxbox(card, &BoxStyle::new(t.code_bg, t.border));
    let inner = card.inset(2);
    ui.cv.push_clip(inner);
    if let Some(img) = &st.wall {
        let k = (inner.w as f32 / img.w.max(1) as f32).max(inner.h as f32 / img.h.max(1) as f32);
        let (dw, dh) = ((img.w as f32 * k).ceil() as i32, (img.h as f32 * k).ceil() as i32);
        ui.cv.image_scaled(img, R::new(inner.x + (inner.w - dw) / 2, inner.y + (inner.h - dh) / 2, dw, dh), 1.0);
    }
    ui.cv.fill(inner, yami_px::face::veil(&t, Some(0.45)));
    ui.cv.pop_clip();
    let gear = R::new(card.right() - 36, card.y + 8, 28, 28);
    let cof_lbl = "кофеин";
    let cof_w = (ui.w(PX, cof_lbl) + 34).max(94);
    let coffee = R::new(card.right() - cof_w - 8, card.bottom() - 34, cof_w, 26);
    let on_btn = ui.hover(gear) || ui.hover(coffee);
    if ui.hover(card) && !on_btn {
        ui.cv.outline(card, t.red, 1);
    }
    ui.zone(card, Act::SWall("browse"), Cur::Pointer);
    let tm = local_now();
    let face = font::px(56);
    let time = crate::bar::format_time(tm.hour, tm.min, tm.sec, st.set.clock_seconds, st.set.clock_12);
    let (lx, ty) = (card.x + 16, card.y + 12);
    ui.text(face, lx, ty, &time, t.text_hi);
    let date = yami_px::i18n::long_date(crate::i18n::tr(RU_DAY_FULL[tm.wday as usize]), tm.day as u32, (tm.mon - 1) as usize, crate::i18n::tr(RU_MON[(tm.mon - 1) as usize]));
    let ly = ty + ui.f.line(face) + 2;
    ui.cv.text_in(ui.f, PX, R::new(lx, ly, card.w - 64, 18), &date, t.text);
    // кнопка «настройки» в углу карточки
    let gh = ui.hover(gear);
    if gh {
        ui.cv.pxbox(gear, &BoxStyle::new(t.surface_hi, t.red).bevel(true));
    }
    ui.cv.icon("gear", gear.x + (gear.w - 14) / 2, gear.y + (gear.h - 14) / 2, 2, if gh { t.text_hi } else { t.text });
    ui.zone(gear, Act::Settings, Cur::Pointer);
    // кнопка «кофеин» в правом нижнем углу карточки
    ui.button(coffee, cof_lbl, "coffee", if st.caffeine { Tone::Primary } else { Tone::Plain }, false, true, Act::Caffeine);

    let mut y = card.bottom() + 10;
    // что играет: обложка, трек, три кнопки
    if !st.media.title.is_empty() {
        media_row(ui, st, R::new(b.x, y, b.w, MEDIA_H));
        y += MEDIA_H + 10;
    }

    // нижняя полоса: слева два горизонтальных ползунка (звук и яркость), справа 5 плиток
    let strip = R::new(b.x, y, b.w, STRIP_H);
    ui.cv.pxbox(strip, &BoxStyle::new(t.surface, t.border));
    let tiles: Vec<&(&str, &str, &str)> = st.set.control_tiles.iter().filter_map(|k| TILES.iter().find(|x| x.0 == k)).take(MAX).collect();
    let tile_side = STRIP_H - 18;
    let nt = tiles.len() as i32;
    let tiles_area = MAX as i32 * tile_side + (MAX as i32 - 1) * 6;
    let sx = strip.x + 8;
    let sw = (strip.w - 16 - tiles_area - 17).max(120);
    let sh = (STRIP_H - 16 - 6) / 2;
    let a = &st.audio;
    let vmax = if st.set.vol_boost { 1.5f32 } else { 1.0f32 };
    hslider(ui, R::new(sx, strip.y + 8, sw, sh), if a.muted { "mute" } else { "speaker" }, (a.volume as f32, vmax), a.muted, Act::CtlVol, "sound");
    let lv = crate::ddc::level(st, "");
    hslider(ui, R::new(sx, strip.y + 8 + sh + 6, sw, sh), "sun", (lv.unwrap_or(0.0), 1.0), lv.is_none(), if lv.is_some() { Act::CtlBright } else { Act::Block }, "bright");
    ui.cv.fill(R::new(sx + sw + 8, strip.y + 10, 1, strip.h - 20), t.border);

    let tx0 = sx + sw + 17 + ((tiles_area - (nt * tile_side + (nt - 1).max(0) * 6)) / 2).max(0);
    let ty0 = strip.y + (strip.h - tile_side) / 2;
    let at = |i: usize| R::new(tx0 + i as i32 * (tile_side + 6), ty0, tile_side, tile_side);
    // подсказка на карточке часов: название плитки под мышью или аптайм
    let foot_w = (coffee.x - lx - 8).max(80);
    match (0..tiles.len()).find(|i| ui.hover(at(*i))) {
        Some(i) => ui.text_in(PX, R::new(lx, card.bottom() - 28, foot_w, 18), tiles[i].1, t.text_hi),
        None => ui.cv.text_in(ui.f, PX, R::new(lx, card.bottom() - 28, foot_w, 18), &uptime(), t.text_dim.lerp(t.text, 0.5)),
    };
    for (i, (k, _, icon)) in tiles.into_iter().enumerate() {
        let rr = at(i);
        let on = lit(st, k);
        let hov = ui.hover(rr);
        ui.cv.pxbox(rr, &BoxStyle::new(if on { t.red } else if hov { t.surface_hi } else { t.code_bg }, if on { t.ember } else if hov { t.red } else { t.border }).bevel(true));
        ui.cv.icon(icon_of(st, k, icon), rr.x + (rr.w - 21) / 2, rr.y + (rr.h - 21) / 2, 3, if on { t.on_accent } else { t.text });
        ui.zone(rr, act_of(st, k), Cur::Pointer);
        if let Some(pg) = page_of(k) {
            let c = R::new(rr.right() - 14, rr.bottom() - 14, 12, 12);
            let ch = ui.hover(c);
            ui.cv.fill(c, if ch { t.ember } else if on { t.ember.fade(0.5) } else { t.surface_hi.lerp(t.border, 0.5) });
            ui.cv.icon("right", c.x + 3, c.y + 2, 1, if on || ch { t.on_accent } else { t.text });
            ui.zone(c, Act::CtlPage(pg), Cur::Pointer);
        }
    }
    let _ = GAP;
    y += STRIP_H + 14;
    bar_row(ui, st, R::new(b.x, y, b.w, FOOT_H));
}

/// строка музыки: обложка (или эквалайзер), исполнитель и трек, назад · играть · дальше
fn media_row(ui: &mut Ui, st: &State, r: R) {
    let t = ui.t;
    let m = &st.media;
    ui.cv.pxbox(r, &BoxStyle::new(t.surface, t.border));
    let a = R::new(r.x + 4, r.y + 4, r.h - 8, r.h - 8);
    match st.art.get(&m.art).cloned().flatten() {
        Some(img) => {
            ui.cv.image_scaled(&img, a, 1.0);
            ui.cv.outline(a, t.border, 1);
        }
        None => {
            ui.cv.fill(a, t.code_bg);
            for i in 0..5 {
                let v = st.viz.get(i * 4 + 2).copied().unwrap_or(0.0);
                let hh = if m.playing() { (3.0 + v * 22.0).round() as i32 } else { 3 };
                ui.cv.fill(R::new(a.x + 6 + i as i32 * 5, a.bottom() - 6 - hh, 3, hh), t.red);
            }
        }
    }
    let bw = 26;
    let tx = a.right() + 10;
    let tw = r.right() - tx - 3 * (bw + 4) - 8;
    let text = R::new(tx, r.y + 4, tw, r.h - 8);
    let hov = ui.hover(text);
    ui.cv.text_in(ui.f, PX, R::new(tx, r.y + 5, tw, 18), &m.title, if hov { t.text_hi } else { t.text });
    let sub = if m.artist.is_empty() { crate::i18n::tr(if m.playing() { "играет" } else { "пауза" }).to_string() } else { m.artist.clone() };
    ui.cv.text_in(ui.f, PX, R::new(tx, r.y + 23, tw, 18), &sub, t.text_dim);
    // щелчок по треку — вся всплывашка музыки
    ui.zone(text, Act::Popup("media"), Cur::Pointer);
    let mut bx = r.right() - 3 * (bw + 4) - 4;
    for (icon, act) in [("prev", Act::MediaPrev), (if m.playing() { "pause" } else { "play" }, Act::MediaPlay), ("next", Act::MediaNext)] {
        let br = R::new(bx, r.y + (r.h - bw) / 2, bw, bw);
        let main = matches!(act, Act::MediaPlay);
        let h = ui.hover(br);
        ui.cv.pxbox(br, &BoxStyle::new(if main { t.red } else if h { t.surface_hi } else { t.panel }, if h { t.ember } else { t.border }).bevel(true));
        ui.cv.icon(icon, br.x + 6, br.y + 6, 2, if main { t.on_accent } else { t.text });
        ui.zone(br, act, Cur::Pointer);
        bx += bw + 4;
    }
}

/// строка бара: край экрана четырьмя стрелками и «настроить» — настройки → бар → вид
fn bar_row(ui: &mut Ui, st: &State, r: R) {
    let t = ui.t;
    ui.cv.fill(R::new(r.x, r.y - 7, r.w, 1), t.border.fade(0.6));
    let lw = ui.w(PX, "бар") + 10;
    ui.text_in(PX, R::new(r.x, r.y, lw, r.h), "бар", t.text_faint);
    let mut x = r.x + lw;
    for ((k, name), icon) in crate::bar::EDGES.iter().zip(["up", "down", "left", "right"]) {
        let br = R::new(x, r.y, 30, r.h);
        let on = st.set.bar_pos == *k;
        let h = ui.hover(br);
        ui.cv.pxbox(br, &BoxStyle::new(if on { t.red } else if h { t.surface_hi } else { t.surface }, if on { t.ember } else if h { t.red } else { t.border }));
        ui.cv.icon(icon, br.x + 8, br.y + (br.h - 14) / 2, 2, if on { t.on_accent } else { t.text });
        ui.zone(br, if on { Act::Block } else { Act::SPlace("bar_pos", k) }, Cur::Pointer);
        if h {
            ui.text_in(PX, R::new(r.x + lw + 4 * 34 + 4, r.y, 120, r.h), name, t.text_dim);
        }
        x += 34;
    }
    let label = "настроить бар";
    let bw = ui.w(PX, label) + 44;
    ui.button(R::new(r.right() - bw, r.y, bw, r.h), label, "gear", Tone::Ghost, false, true, Act::OpenTab("bar"));
}

// ── всплывашка яркости (#38): подсветка ноутбука и каждый монитор по DDC/CI ───────────────────
const ROW: i32 = 46;

/// подсказка вместо мониторов: ddcutil нет, шин нет, никто не ответил
fn bright_hint(st: &State) -> &'static str {
    if st.ddc.mons.is_empty() {
        crate::ddc::hint(st.ddc.why)
    } else {
        ""
    }
}

pub fn bright_size(st: &State) -> (i32, i32) {
    let rows = st.bright.is_some() as i32 + st.ddc.mons.len() as i32;
    let hint = if bright_hint(st).is_empty() { 0 } else { 44 };
    (400, 44 + 36 + rows * ROW + hint + if rows == 0 && hint == 0 { 30 } else { 0 } + 40)
}

pub fn bright(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let mut y = crate::popups::head(ui, b, "sun", "яркость", "");
    let pct = |v: f32| format!("{}%", (v * 100.0).round());
    if let Some(v) = st.bright {
        ui.slider(R::new(b.x, y, b.w, 40), "экран ноутбука", v, &pct(v), 20, Act::Bright(-1));
        y += ROW;
    }
    for (i, m) in st.ddc.mons.iter().enumerate() {
        let name = if m.out.is_empty() || m.name == m.out { m.name.clone() } else { format!("{} · {}", m.name, m.out) };
        ui.slider(R::new(b.x, y, b.w, 40), &name, m.val, &pct(m.val), 20, Act::Bright(i as i32));
        y += ROW;
    }
    let h = bright_hint(st);
    if !h.is_empty() {
        ui.wrap(PX, R::new(b.x, y + 2, b.w, 40), h, t.text_faint, 2);
        y += 44;
    } else if st.bright.is_none() && st.ddc.mons.is_empty() {
        ui.text_in(PX, R::new(b.x, y + 2, b.w, 20), "яркостью здесь управлять нечем", t.text_faint);
        y += 30;
    }
    // ночной свет — та же забота о глазах, рядом
    ui.cv.fill(R::new(b.x, y + 2, b.w, 1), t.border);
    ui.toggle(R::new(b.x, y + 8, b.w, 24), "ночной свет", "", st.night.on, Act::NightToggle);
}

impl App {
    /// ползунки панели: громкость — системе сразу (pactl), яркость — через logind (bright::set), без
    /// подсветки — всем мониторам по DDC/CI; на экране — тут же, не дожидаясь их событий
    pub fn control_drag(&mut self, act: &Act, frac: f32) {
        match act {
            Act::CtlVol => {
                let max = if self.st.set.vol_boost { 1.5 } else { 1.0 };
                let v = frac as f64 * max;
                self.st.audio.volume = v;
                crate::audio::set_volume(v);
            }
            Act::CtlBright if self.st.bright.is_some() => {
                self.st.bright = Some(frac.max(0.01));
                crate::bright::set(frac);
            }
            Act::CtlBright => self.ddc_all(frac),
            _ => return,
        }
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Bar));
    }

    /// страница панели (#39): та же всплывашка, другой вид на месте панели; «назад» вернёт панель
    pub fn control_page(&mut self, kind: &'static str) {
        let Some(p) = self.st.popup.as_mut() else { return };
        if !crate::popups::KINDS.contains(&kind) {
            return;
        }
        if kind == "control" {
            p.kind = "control";
            p.back = None;
            self.st.field_focus = None;
            self.st.wifi_target.clear();
            self.ddc_want(true);
            self.popup_moved();
            return;
        }
        let back = if p.kind == "control" { Some("control") } else { p.back };
        p.kind = kind;
        p.back = back;
        self.st.field_focus = None;
        self.st.wifi_target.clear();
        match kind {
            "net" => crate::net::refresh_wifi(self.tx.clone()),
            "bt" => crate::net::refresh_bt(self.tx.clone()),
            "profile" => {
                crate::profile::refresh(None, self.tx.clone());
                if self.st.sys.bat.is_some() && !self.st.bat_hist.loaded {
                    self.st.bat_hist.load_async(&self.tx);
                }
            }
            "cal" => self.st.cal_month = 0,
            "bright" => self.ddc_want(true),
            _ => {}
        }
        self.popup_moved();
    }

    /// вкладка с вертикальной рейки панели управления
    pub fn control_tab(&mut self, kind: &'static str) {
        self.control_page(kind);
    }

    /// со страницы — обратно в панель
    pub fn control_back(&mut self) {
        let Some(p) = self.st.popup.as_mut() else { return };
        let Some(back) = p.back.take() else { return };
        p.kind = back;
        self.st.field_focus = None;
        self.st.wifi_target.clear();
        self.ddc_want(true);
        self.popup_moved();
    }

    /// вид всплывашки сменился на месте: размер, плеер и эквалайзер, модули бара (рисуют, чья открыта)
    fn popup_moved(&mut self) {
        self.lyrics_want();
        self.viz_sync();
        self.resize_popup();
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Bar));
    }

    /// ПКМ по пустому месту бара: открыть панель (открыта она или её страница — закрыть)
    pub fn toggle_control(&mut self, out: &str, at: (i32, i32)) {
        if self.st.popup_is("control") || self.st.popup.as_ref().is_some_and(|p| p.back.is_some()) {
            self.close_popup();
        } else {
            self.open_popup("control", out, at);
        }
    }
}
