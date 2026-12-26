// Всплывашки бара (ЛКМ по модулю): календарь + история уведомлений, звук (выход, микрофон,
// громкость программ), музыка (обложка, кнопки, перемотка, эквалайзер), сеть (график ↓↑, Wi-Fi),
// bluetooth, система, трей (trayMode = arrow: значки программ списком).
// Клик мимо — закрыть (ловец кликов в app.rs), Esc — тоже.

use crate::app::{App, SKind, State};
use crate::font::{self, PX};
use crate::gfx::{BoxStyle, R};
use crate::ui::{Act, Cur, Tone, Ui};
use crate::widgets;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};

/// виды всплывашек: `popup KIND`, `yami open KIND`, shot
pub const KINDS: &[&str] = &["cal", "sound", "media", "net", "vpn", "bt", "sys", "profile", "tray", "weather", "privacy", "control", "phone", "bright"];

impl State {
    /// открыта всплывашка этого вида
    pub fn popup_is(&self, kind: &str) -> bool {
        self.popup.as_ref().is_some_and(|p| p.kind == kind)
    }
}

/// открытая всплывашка рисует плеер (время, полоса позиции)
pub fn shows_player(st: &State) -> bool {
    st.popup_is("media") || (st.popup_is("sound") && sound_media(st))
}

/// открытая всплывашка рисует эквалайзер (ему нужен захват звука)
pub fn shows_viz(st: &State) -> bool {
    st.set.media_viz != "off" && ((st.popup_is("media") && media_view(st) == "cover") || (st.popup_is("sound") && sound_media(st)))
}

/// вид всплывашки музыки (#13); текста у трека нет — обложка
pub fn media_view(st: &State) -> &str {
    let v = st.set.media_view.as_str();
    match v {
        "lyrics" | "both" if lyrics_none(st) => "cover",
        "lyrics" | "both" | "minimal" => v,
        _ => "cover",
    }
}

/// текст хотели показать, искали и не нашли
fn lyrics_none(st: &State) -> bool {
    matches!(st.set.media_view.as_str(), "lyrics" | "both") && st.lyrics.done && st.lyrics.lines.is_empty() && !st.media.title.is_empty()
}

/// высота строк текста песни: в виде «текст» и в виде «обложка и текст»
const LYR_TALL: i32 = 232;
const LYR_SHORT: i32 = 160;

pub fn size(kind: &str, st: &State) -> (i32, i32) {
    let (w, h) = match kind {
        "cal" => (660, 372),
        "sound" => {
            let apps = st.audio.streams.len().min(6) as i32;
            let list = |n: usize| if n > 1 { n.min(5) as i32 * 26 + 30 } else { 0 };
            let media = if sound_media(st) { 170 } else { 0 };
            let ports = sink_ports(st).map_or(0, |s| list(s.ports.len()));
            let profs = st.audio.card().map_or(0, |c| list(c.profiles.len()));
            (420, 44 + 56 + list(st.audio.sinks.len()) + ports + profs + 60 + list(st.audio.sources.len()) + if apps > 0 { 30 + apps * 46 } else { 0 } + media + 50)
        }
        "media" => {
            let time = if st.media.length > 0.0 { 24 } else { 0 };
            let card = match media_view(st) {
                "cover" if st.set.media_viz != "off" => 156,
                _ => 70,
            };
            let rest = match media_view(st) {
                "lyrics" => LYR_TALL,
                "both" => LYR_SHORT,
                _ if lyrics_none(st) => 22,
                _ => 0,
            };
            (420, 44 + 36 + card + time + rest + 4)
        }
        "net" => {
            let msg = if st.net.msg.is_empty() { 0 } else { 24 };
            let wifi = if st.net.wifi_present { 40 + msg + if st.net.wifi_on { st.net.nets.len().min(8) as i32 * 28 + if st.wifi_target.is_empty() { 0 } else { 44 } } else { 0 } } else { 0 };
            (420, 44 + 24 + st.net.active.len().max(1) as i32 * 22 + 130 + wifi + crate::qr::height(st) + 50)
        }
        "vpn" => (360, 44 + 24 + if st.net.msg.is_empty() { 0 } else { 24 } + crate::net::vpns(&st.net).count().clamp(1, 10) as i32 * 30 + 44),
        "privacy" => (380, crate::privacy::popup_h(st)),
        "control" => crate::control::size(st),
        "bright" => crate::control::bright_size(st),
        "phone" => crate::phone::popup_size(st),
        "bt" => (380, 44 + 40 + if st.bt.msg.is_empty() { 0 } else { 24 } + if st.bt.powered { st.bt.devices.len().clamp(1, 8) as i32 * 34 } else { 30 } + 50),
        "sys" => (440, 44 + (4 + if st.sys.swap_total > 0.0 || st.sys.zram_total > 0.0 { 1 } else { 0 }) * 74 + 40 + 50),
        "tray" => (300, 66 + tray_items(st).count().clamp(1, 12) as i32 * 32),
        // погода: шапка с кнопками, поиск города (если открыт или города нет), сейчас, почасовой, 5 дней
        "weather" => {
            let picker = st.weather_ui.picker || crate::weather::key(&st.set).is_empty();
            let search_h = if picker {
                44 + if !st.weather_ui.search_err.is_empty() { 22 } else { 0 } + st.weather_ui.hits.len().min(5) as i32 * 30
            } else {
                0
            };
            match crate::weather::ready(st) {
                Some(w) => (
                    400,
                    44 + 36
                        + search_h
                        + 84
                        + if w.hours.is_empty() { 0 } else { 70 }
                        + if w.days.is_empty() { 0 } else { 82 }
                        + 22,
                ),
                None => (380, 44 + 36 + search_h + 44),
            }
        }
        "profile" => {
            let has_bat = st.sys.bat.is_some();
            let lim = st.sys.bat.and_then(|b| b.charge_limit).is_some();
            let health = st.sys.bat.and_then(|b| b.health).is_some();
            (416, 44
                + if has_bat { 34 } else { 0 }
                + if health { 20 } else { 0 }
                + if st.prof.present { 38 + if st.prof.degraded.is_empty() { 0 } else { 22 } } else if !has_bat { 60 } else { 0 }
                + if lim { 54 } else { 0 }
                + if has_bat { 154 } else { 0 }
                + 24)
        }
        _ => (300, 200),
    };
    let has_rail = kind == "control" || st.popup.as_ref().is_some_and(|p| p.back.is_some());
    if has_rail { (w + crate::control::RAIL, h.max(crate::control::rail_min_h(st))) } else { (w, h) }
}

pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32) {
    let Some(p) = &st.popup else { return };
    let fr = R::new(0, 0, w - 6, h - 6);
    ui.frame(fr, true);
    // «язычок» к модулю бара
    let t = ui.t;
    ui.cv.fill(R::new(2, 0, fr.w - 4, 2), t.red);
    let has_rail = p.kind == "control" || p.back.is_some();
    let body = if has_rail {
        let rr = R::new(10, 12, crate::control::RAIL - 10, fr.h - 24);
        crate::control::rail(ui, st, p.kind, rr);
        R::new(16 + crate::control::RAIL, 12, fr.w - 32 - crate::control::RAIL, fr.h - 24)
    } else {
        R::new(16, 12, fr.w - 32, fr.h - 24)
    };
    match p.kind {
        "cal" => cal(ui, st, body),
        "sound" => sound(ui, st, body),
        "media" => media(ui, st, body),
        "net" => net(ui, st, body),
        "vpn" => vpn(ui, st, body),
        "bt" => bt(ui, st, body),
        "privacy" => crate::privacy::popup(ui, st, body),
        "control" => crate::control::draw(ui, st, body),
        "bright" => crate::control::bright(ui, st, body),
        "phone" => crate::phone::popup(ui, st, body),
        "sys" => sys(ui, st, body),
        "profile" => profile(ui, st, body),
        "tray" => tray(ui, st, body),
        "weather" => weather(ui, st, body),
        _ => {}
    }
}

pub(crate) fn head(ui: &mut Ui, r: R, icon: &str, title: &str, sub: &str) -> i32 {
    head_reserved(ui, r, icon, title, sub, 0)
}

pub(crate) fn head_reserved(ui: &mut Ui, r: R, icon: &str, title: &str, sub: &str, reserve: i32) -> i32 {
    let t = ui.t;
    ui.cv.icon(icon, r.x, r.y + 3, 2, t.red);
    let title_w = (r.w - 22 - reserve).max(24);
    let w = ui.text_in(PX, R::new(r.x + 22, r.y, title_w, 20), title, t.text);
    let sub_w = r.w - 38 - w - reserve;
    if !sub.is_empty() && sub_w > 16 {
        ui.text_in(PX, R::new(r.x + 30 + w, r.y, sub_w, 20), sub, t.text_faint);
    }
    ui.cv.fill(R::new(r.x, r.y + 26, r.w, 1), t.border);
    r.y + 36
}

// ── погода (#6) ─────────────────────────────────────────────────────────────
fn weather(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let w_opt = crate::weather::ready(st);
    let place = w_opt.map(|w| w.place.as_str()).unwrap_or("");
    let mut y = head_reserved(ui, b, "cloud", "погода", place, 120);
    // кнопки управления прямо в шапке всплывашки: авто-гео, поиск города, °C/°F, обновить
    let unit_lbl = if st.set.weather_units == "f" { "°F" } else { "°C" };
    let mut rx = b.right();
    rx -= 24;
    ui.button(R::new(rx, b.y - 2, 24, 22), "", "reload", Tone::Ghost, st.weather_busy, !st.weather_busy && !crate::weather::key(&st.set).is_empty(), Act::WeatherOp("refresh"));
    rx -= 34;
    ui.button(R::new(rx, b.y - 2, 30, 22), unit_lbl, "", Tone::Ghost, false, true, Act::WeatherOp("units"));
    rx -= 28;
    ui.button(R::new(rx, b.y - 2, 24, 22), "", "search", Tone::Ghost, st.weather_ui.picker, true, Act::WeatherOp("picker"));
    rx -= 28;
    ui.button(R::new(rx, b.y - 2, 24, 22), "", "locate", Tone::Ghost, st.weather_ui.locating, !st.weather_ui.locating, Act::WeatherOp("locate"));

    // встроенный поиск города прямо во всплывашке
    let picker = st.weather_ui.picker || crate::weather::key(&st.set).is_empty();
    if picker {
        let focused = st.field_focus == Some("weather_city");
        let bw = 72;
        ui.field(R::new(b.x, y, b.w - bw - 34, 28), &st.weather_field, "введите город…", focused, false, Act::SField("weather_city"));
        ui.button(R::new(b.right() - bw - 30, y + 1, bw, 26), if st.weather_ui.searching { "…" } else { "найти" }, "", Tone::Primary, false, !st.weather_ui.searching, Act::WeatherOp("search"));
        ui.button(R::new(b.right() - 26, y + 1, 26, 26), "", "locate", Tone::Plain, st.weather_ui.locating, !st.weather_ui.locating, Act::WeatherOp("locate"));
        y += 34;
        if !st.weather_ui.search_err.is_empty() {
            ui.text_in(PX, R::new(b.x, y, b.w, 18), &st.weather_ui.search_err, t.ember);
            y += 22;
        }
        for (i, hit) in st.weather_ui.hits.iter().take(5).enumerate() {
            let hr = R::new(b.x, y, b.w, 26);
            ui.button(hr, "", "", Tone::Ghost, false, true, Act::WeatherHit(i));
            let nw = ui.text_in(PX, R::new(hr.x + 8, hr.y, (hr.w / 2).max(90), hr.h), &hit.name, t.text_hi);
            ui.text_in(PX, R::new(hr.x + 14 + nw, hr.y, (hr.w - 20 - nw).max(0), hr.h), &hit.sub(), t.text_faint);
            y += 30;
        }
        y += 6;
    }

    let Some(w) = w_opt else {
        let msg = crate::weather::status(st, "введите город выше или нажмите значок гео");
        ui.wrap(PX, R::new(b.x, y, b.w, 40), &msg, if st.weather.err.is_empty() { t.text_dim } else { t.ember }, 2);
        return;
    };
    ui.cv.icon(crate::weather::icon(w.code, w.day), b.x, y + 6, 6, t.red);
    let face = crate::font::px(48);
    let tw = ui.cv.text(ui.f, face, b.x + 56, y, &crate::weather::deg(w.temp), t.text_hi);
    let tx = b.x + 56 + tw + 14;
    let rw = (b.right() - tx).max(60);
    ui.text_in(PX, R::new(tx, y, rw, 16), crate::weather::text(w.code), t.text);
    let unit = if st.set.weather_units == "f" { "mph" } else { crate::i18n::tr("км/ч") };
    let mut lines = vec![
        crate::tf!("ощущается {}", "feels like {}", "sensação térmica {}", crate::weather::deg(w.feels)),
        crate::tf!("влажность {}% · осадки {}%", "humidity {}% · rain {}%", "umidade {}% · chuva {}%", w.hum.round() as i32, w.precip),
        crate::tf!("ветер {} {}", "wind {} {}", "vento {} {}", w.wind.round() as i32, unit),
    ];
    if w.pressure > 500.0 {
        let mmhg = (w.pressure * 0.75006).round() as i32;
        lines.push(crate::tf!("давление {} мм", "pressure {} hPa", "pressão {} hPa", if crate::i18n::en() || crate::i18n::pt_br() { w.pressure.round() as i32 } else { mmhg }));
    }
    for (i, l) in lines.iter().enumerate() {
        ui.cv.text_in(ui.f, PX, R::new(tx, y + 17 + i as i32 * 16, rw, 16), l, if i == 0 { t.text_dim } else { t.text_faint });
    }
    y += 82;
    // почасовой прогноз (6 слотов с шагом 3 ч)
    if !w.hours.is_empty() {
        ui.cv.fill(R::new(b.x, y, b.w, 1), t.border);
        y += 6;
        let cw = b.w / w.hours.len() as i32;
        for (i, hr) in w.hours.iter().enumerate() {
            let c = R::new(b.x + i as i32 * cw, y, cw, 58);
            ui.cv.text_center(ui.f, PX, R::new(c.x, c.y, c.w, 16), &hr.label, t.text_faint);
            ui.cv.icon(crate::weather::icon(hr.code, hr.day), c.x + c.w / 2 - 7, c.y + 20, 2, t.red);
            ui.cv.text_center(ui.f, PX, R::new(c.x, c.y + 38, c.w, 16), &crate::weather::deg(hr.temp), t.text);
        }
        y += 64;
    }
    // 5-дневный прогноз
    if !w.days.is_empty() {
        ui.cv.fill(R::new(b.x, y, b.w, 1), t.border);
        y += 8;
        let cw = b.w / w.days.len() as i32;
        for (i, d) in w.days.iter().enumerate() {
            let c = R::new(b.x + i as i32 * cw, y, cw, 70);
            ui.text_center(PX, R::new(c.x, c.y, c.w, 16), crate::weather::day_name(i, d), if i == 0 { t.text } else { t.text_dim });
            ui.cv.icon(crate::weather::icon(d.code, true), c.x + c.w / 2 - 7, c.y + 20, 2, t.red);
            let hl = format!("{} {}", crate::weather::deg(d.hi), crate::weather::deg(d.lo));
            ui.cv.text_center(ui.f, PX, R::new(c.x, c.y + 38, c.w, 16), &hl, t.text_dim);
            if d.precip > 0 {
                ui.cv.text_center(ui.f, PX, R::new(c.x, c.y + 54, c.w, 14), &format!("{}%", d.precip), t.text_faint);
            }
        }
        y += 74;
    }
    let age = (crate::clock::unix_now().saturating_sub(w.at) / 60) as i32;
    let foot = if !st.weather.err.is_empty() {
        st.weather.err.clone()
    } else if st.weather_busy {
        crate::i18n::tr("обновляю…").to_string()
    } else {
        crate::tf!("open-meteo.com · {} мин назад", "open-meteo.com · {} min ago", "open-meteo.com · há {} min", age)
    };
    ui.cv.text_in(ui.f, PX, R::new(b.x, y, b.w, 18), &foot, if st.weather.err.is_empty() { t.text_faint } else { t.ember });
}

// ── календарь ───────────────────────────────────────────────────────────────
fn cal(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let now = crate::clock::local_now();
    let face = font::px(32);
    ui.text(face, b.x, b.y - 2, &format!("{:02}:{:02}", now.hour, now.min), t.text);
    let date = yami_px::i18n::long_date(crate::i18n::tr(crate::clock::RU_DAY_FULL[now.wday as usize]), now.day as u32, (now.mon - 1) as usize, crate::i18n::tr(crate::clock::RU_MON[(now.mon - 1) as usize]));
    ui.text_in(PX, R::new(b.x, b.y + 34, 300, 20), &date, t.text_dim);
    let cr = R::new(b.x, b.y + 66, 290, b.h - 66);
    widgets::calendar(ui, st, cr, st.cal_month, t.red, true);
    // уведомления
    let nx = b.x + 310;
    ui.cv.fill(R::new(nx - 10, b.y, 1, b.h), t.border);
    let nr = R::new(nx, b.y, b.right() - nx, b.h);
    let n = st.notifs.history.len();
    let sub = if n == 0 { String::new() } else { format!("{n}") };
    ui.cv.icon(if st.set.dnd { "bellx" } else { "bell" }, nr.x, nr.y + 3, 2, t.red);
    // кнопки по ширине своих надписей (в других языках они длиннее), заголовок — в остатке;
    // не влез — остаётся одно число: колокольчик и так говорит, что это уведомления
    let (cw, dw) = (ui.w(PX, "очистить") + 16, ui.w(PX, "не беспокоить") + 16);
    let (cx, dx) = (nr.right() - cw, nr.right() - cw - 4 - dw);
    let title = crate::tf!("уведомления {sub}", "notifications {sub}", "notificações {sub}").trim_end().to_string();
    let tw = dx - 6 - (nr.x + 22);
    let title = if ui.w(PX, &title) <= tw { title } else { sub };
    ui.text_in(PX, R::new(nr.x + 22, nr.y, tw.max(0), 20), &title, t.text);
    ui.button(R::new(dx, nr.y - 2, dw, 24), "не беспокоить", "", Tone::Ghost, st.set.dnd, true, Act::Dnd);
    ui.button(R::new(cx, nr.y - 2, cw, 24), "очистить", "", Tone::Ghost, false, n > 0, Act::NotifClear);
    ui.cv.fill(R::new(nr.x, nr.y + 26, nr.w, 1), t.border);
    let mut y = nr.y + 34;
    if n == 0 {
        ui.text_center(PX, R::new(nr.x, y + 60, nr.w, 20), "тихо. ничего нового", t.text_faint);
        ui.cv.icon_in("bell", R::new(nr.x, y + 20, nr.w, 30), 3, t.border);
        return;
    }
    ui.cv.push_clip(R::new(nr.x, y, nr.w, nr.bottom() - y));
    for note in &st.notifs.history {
        if y > nr.bottom() {
            break;
        }
        let ch = if note.body.is_empty() { 52 } else { 70 };
        let r = R::new(nr.x, y, nr.w, ch);
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if note.critical { t.ember } else { t.border }));
        ui.zone(r, Act::NotifClick(note.id), Cur::Pointer);
        let mut x = r.x + 8;
        if !note.icon.is_empty() {
            let icon = note.icon.clone();
            ui.app_icon(&icon, x, r.y + 6, 16, 1.0);
            x += 22;
        }
        let app = if note.app.is_empty() { "система".to_string() } else { note.app.to_lowercase() };
        let aw = ui.text_in(PX, R::new(x, r.y + 4, r.w / 2, 18), &app, t.red);
        ui.text_in(PX, R::new(x + aw + 8, r.y + 4, 60, 18), &note.time, t.text_faint);
        ui.ghost(R::new(r.right() - 24, r.y + 4, 20, 18), "close", Act::NotifDel(note.id));
        ui.text_in(PX, R::new(r.x + 8, r.y + 26, r.w - 16, 18), &note.summary, t.text);
        if !note.body.is_empty() {
            ui.text_in(PX, R::new(r.x + 8, r.y + 46, r.w - 16, 18), &note.body.replace('\n', " "), t.text_dim);
        }
        y += ch + 6;
    }
    ui.cv.pop_clip();
}

// ── звук ────────────────────────────────────────────────────────────────────
fn sound(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let a = &st.audio;
    let sink = a.sinks.iter().find(|s| s.name == a.sink).map(|s| crate::audio::label(&st.set, s)).unwrap_or_default();
    let mut y = head(ui, b, "speaker", "звук", &sink);
    // выход
    let vmax = if st.set.vol_boost { 1.5 } else { 1.0 };
    ui.button(R::new(b.x, y + 18, 26, 22), "", if a.muted { "mute" } else { "speaker" }, Tone::Ghost, a.muted, true, Act::VolMute);
    let v = if a.muted { "тишина".to_string() } else { format!("{:.0}%", a.volume * 100.0) };
    ui.slider(R::new(b.x + 34, y, b.w - 34, 40), "громкость", (a.volume / vmax).clamp(0.0, 1.0) as f32, &v, 20, Act::VolSlider);
    y += 50;
    y = devices(ui, st, b, y, "выход", &a.sinks, &a.sink, Act::Sink);
    // разъём того же выхода: колонки сзади или наушники спереди
    if let Some(s) = sink_ports(st) {
        let rows: Vec<(&str, String)> = s.ports.iter().map(|p| (p.name.as_str(), p.desc.clone())).collect();
        y = pick(ui, b, y, "разъём", &rows, &s.port, |p| Act::SinkPort(s.name.clone(), p));
    }
    // профиль карты этого выхода (A2DP / гарнитура, #73): первые пять, остальные карты и профили — в настройках
    if let Some(c) = a.card() {
        let rows: Vec<(&str, String)> = c.profiles.iter().map(|p| (p.name.as_str(), p.desc.clone())).collect();
        y = pick(ui, b, y, "профиль", &rows, &c.active, |p| Act::CardProfile(c.name.clone(), p));
    }
    // микрофон
    ui.button(R::new(b.x, y + 18, 26, 22), "", if a.mic_muted { "mute" } else { "mic" }, Tone::Ghost, a.mic_muted, true, Act::MicMute);
    let mv = if a.mic_muted { "выкл".to_string() } else { format!("{:.0}%", a.mic * 100.0) };
    ui.slider(R::new(b.x + 34, y, b.w - 34, 40), "микрофон", a.mic.min(1.0) as f32, &mv, 20, Act::MicSlider);
    y += 54;
    y = devices(ui, st, b, y, "вход", &a.sources, &a.source, Act::Source);
    // программы
    if !a.streams.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "программы", t.text_dim);
        y += 26;
        for s in a.streams.iter().take(6) {
            let icon = crate::icons::icon_for(&st.apps, &s.icon.to_lowercase());
            ui.app_icon(&icon, b.x + 4, y + 20, 16, if s.muted { 0.4 } else { 1.0 });
            let label = if s.title.is_empty() || s.title == s.app { s.app.clone() } else { format!("{} — {}", s.app, s.title) };
            let v = if s.muted { "тихо".to_string() } else { format!("{:.0}%", s.vol * 100.0) };
            ui.slider(R::new(b.x + 34, y, b.w - 34 - 30, 40), &label, s.vol.min(1.0) as f32, &v, 20, Act::AppVol(s.idx));
            ui.ghost(R::new(b.right() - 24, y + 18, 24, 22), if s.muted { "mute" } else { "speaker" }, Act::AppMute(s.idx));
            y += 46;
        }
    }
    // музыка — здесь, только если ей больше негде быть (бар по умолчанию без `media`)
    if sound_media(st) {
        ui.cv.fill(R::new(b.x, y, b.w, 1), t.border);
        y += 10;
        widgets::media_card(ui, st, R::new(b.x, y, b.w, 150), &st.set.media_viz, t.red, true, true);
    }
    ui.button(R::new(b.x, b.bottom() - 28, b.w, 28), "настройки звука", "speaker", Tone::Plain, false, true, Act::OpenTab("sound"));
}

/// выбор устройства (выход или микрофон), когда их больше одного
#[allow(clippy::too_many_arguments)]
fn devices(ui: &mut Ui, st: &State, b: R, y: i32, title: &str, list: &[crate::audio::Dev], cur: &str, act: fn(String) -> Act) -> i32 {
    let rows: Vec<(&str, String)> = list.iter().map(|d| (d.name.as_str(), crate::audio::label(&st.set, d))).collect();
    pick(ui, b, y, title, &rows, cur, act)
}

/// выход по умолчанию, когда у него есть из чего выбрать разъём
fn sink_ports(st: &State) -> Option<&crate::audio::Dev> {
    st.audio.sinks.iter().find(|s| s.name == st.audio.sink).filter(|s| s.ports.len() > 1)
}

/// список «одно из» (имя, подпись), когда строк больше одной: не больше пяти
fn pick(ui: &mut Ui, b: R, mut y: i32, title: &str, rows: &[(&str, String)], cur: &str, act: impl Fn(String) -> Act) -> i32 {
    if rows.len() < 2 {
        return y;
    }
    let t = ui.t;
    ui.text_in(PX, R::new(b.x, y, b.w, 20), title, t.text_dim);
    y += 24;
    let on_fg = yami_px::theme::contrast_fg(t.blood);
    for (name, label) in rows.iter().take(5) {
        let on = *name == cur;
        let r = R::new(b.x, y, b.w, 24);
        ui.button(r, "", "", Tone::Ghost, on, true, act(name.to_string()));
        ui.cv.fill(R::new(r.x + 8, r.cy() - 3, 6, 6), if on { on_fg } else { t.border });
        ui.text_in(PX, R::new(r.x + 22, r.y, r.w - 26, r.h), label, if on { on_fg } else { t.text });
        y += 26;
    }
    y + 6
}

/// плеер во всплывашке звука: что-то играет, а модуля `media` в баре и виджета музыки нет (#10
/// развёл их, но у бара по умолчанию плеер был только здесь)
pub fn sound_media(st: &State) -> bool {
    !st.media.title.is_empty() && !st.set.media_placed()
}

// ── музыка ──────────────────────────────────────────────────────────────────
// модуль `media`: только плеер; громкость — у модуля звука (#10)
fn media(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let m = &st.media;
    let view = media_view(st);
    // шапка: справа — какой вид (щелчок — следующий), между — имя плеера
    let name = crate::widgets::name_of(crate::config::MEDIA_VIEWS, &st.set.media_view);
    let bw = ui.w(PX, name) + 20;
    let mut y = head(ui, b, "music", "музыка", "");
    let tw = ui.w(PX, "музыка");
    let nr = R::new(b.x + 30 + tw, b.y, b.w - bw - 40 - tw, 20);
    let n = st.players.len();
    if n > 1 {
        // плееров несколько: имя — переключатель (ЛКМ — следующий, ПКМ — прошлый), «2/3» — который (#24)
        let k = st.players.iter().position(|p| p.inst == m.inst).map_or(1, |i| i + 1);
        let label = format!("{} {k}/{n}", m.player);
        let lw = (ui.w(PX, &label) + 16).min(nr.w);
        ui.button(R::new(nr.x - 8, b.y - 2, lw, 22), &label, "", Tone::Ghost, false, true, Act::MediaPlayer);
    } else {
        ui.cv.text_in(ui.f, PX, nr, &m.player, t.text_faint);
    }
    ui.button(R::new(b.right() - bw, b.y - 2, bw, 22), name, "", Tone::Ghost, false, true, Act::MediaView);
    // обложка с эквалайзером; без эквалайзера и в остальных видах — строка плеера высотой в обложку
    let viz = if view == "cover" { st.set.media_viz.as_str() } else { "off" };
    let art = matches!(view, "cover" | "both");
    if viz != "off" {
        widgets::media_card(ui, st, R::new(b.x, y, b.w, 150), viz, t.red, true, art);
        y += 156;
    } else {
        widgets::media_card(ui, st, R::new(b.x, y, b.w, 94), "off", t.red, true, art);
        y += 70;
    }
    if m.length > 0.0 {
        // время: где сейчас (или куда тянут) и сколько всего
        let at = st.seek.map(|f| f as f64 * m.length).unwrap_or(m.now_pos());
        ui.cv.text_in(ui.f, PX, R::new(b.x, y, b.w / 2, 20), &yami_px::clock(at), if st.seek.is_some() { t.red } else { t.text_dim });
        ui.cv.text_right(ui.f, PX, R::new(b.x, y, b.w, 20), &yami_px::clock(m.length), t.text_faint);
        y += 24;
    }
    match view {
        "lyrics" => lyrics(ui, st, R::new(b.x, y, b.w, LYR_TALL)),
        "both" => lyrics(ui, st, R::new(b.x, y, b.w, LYR_SHORT)),
        _ if lyrics_none(st) => {
            ui.text_in(PX, R::new(b.x, y, b.w, 20), "текста не нашлось", t.text_faint);
        }
        _ => {}
    }
}

/// текст песни: с метками времени — звучащая строка в акценте и держится на трети высоты,
/// спетые — тусклее; простой текст листается вместе с треком
fn lyrics(ui: &mut Ui, st: &State, r: R) {
    let t = ui.t;
    let ly = &st.lyrics;
    ui.cv.fill(R::new(r.x, r.y, r.w, 1), t.border);
    let r = R::new(r.x, r.y + 8, r.w, r.h - 12);
    if !ly.done {
        ui.text_in(PX, R::new(r.x, r.y, r.w, 20), "ищу текст…", t.text_faint);
        return;
    }
    // строки по ширине: (номер строки текста, кусок); текст — как есть, без перевода
    let lh = ui.f.line(PX) + 6;
    let mut rows: Vec<(usize, String)> = vec![];
    for (i, l) in ly.lines.iter().enumerate() {
        // пустая строка (проигрыш) — один пустой ряд: wrap("") сам отдаёт [""]
        for part in ui.f.wrap(PX, &l.text, r.w - 8, 3) {
            rows.push((i, part));
        }
    }
    let vis = (r.h / lh).max(1) as usize;
    let pos = st.media.now_pos();
    let cur = ly.now(pos);
    let first = match cur {
        Some(c) => rows.iter().position(|(i, _)| *i == c).unwrap_or(0).saturating_sub(vis / 3),
        None if ly.synced => 0,
        None => {
            let k = if st.media.length > 0.0 { (pos / st.media.length).clamp(0.0, 1.0) } else { 0.0 };
            (rows.len().saturating_sub(vis) as f64 * k) as usize
        }
    };
    let first = first.min(rows.len().saturating_sub(vis));
    ui.cv.push_clip(r);
    for (k, (i, s)) in rows.iter().skip(first).take(vis).enumerate() {
        let c = match cur {
            Some(c) if *i == c => t.red,
            Some(c) if *i < c => t.text_faint,
            _ => t.text_dim,
        };
        // звучит проигрыш: на месте строки — многоточие
        let s = if s.is_empty() && cur == Some(*i) { "…" } else { s.as_str() };
        ui.cv.text_in(ui.f, PX, R::new(r.x + 4, r.y + k as i32 * lh, r.w - 8, lh), s, c);
    }
    ui.cv.pop_clip();
}

// ── трей ────────────────────────────────────────────────────────────────────
// trayMode = arrow: в баре одна стрелка, программы — здесь. ЛКМ, ПКМ, СКМ и колесо — как у значка
// в баре; меню программы открывается под её строкой
pub fn tray_items(st: &State) -> impl Iterator<Item = &crate::dbus::TrayItem> {
    // сеть показывает модуль `net`: апплет сети в трее её повторял бы (#16)
    let net = st.set.on_bar("net");
    st.tray.iter().filter(move |i| i.status != "Passive" && !(net && i.net_applet()))
}

fn tray(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let n = tray_items(st).count();
    let mut y = head(ui, b, "menu", "трей", &n.to_string());
    if n == 0 {
        ui.text_in(PX, R::new(b.x, y, b.w, 28), "в трее никого", t.text_faint);
        return;
    }
    for it in tray_items(st).take(12) {
        let r = R::new(b.x, y, b.w, 28);
        ui.button(r, "", "", Tone::Ghost, false, true, Act::Tray(it.service.clone()));
        crate::bar::tray_icon(ui, it, r.x + 6, r.cy() - 8, st.set.tray_pixel);
        // имя даёт сама программа: как есть, без перевода
        let name = if it.title.is_empty() { it.icon.as_str() } else { it.title.as_str() };
        let name = if name.is_empty() { it.service.as_str() } else { name };
        let hov = ui.hover(r);
        ui.cv.text_in(ui.f, PX, R::new(r.x + 30, r.y, r.w - 46, r.h), name, if hov { t.text_hi } else { t.text });
        if it.status == "NeedsAttention" {
            ui.cv.fill(R::new(r.right() - 12, r.cy() - 2, 4, 4), t.ember);
        }
        y += 32;
    }
}

// ── сеть ────────────────────────────────────────────────────────────────────
/// VPN и WireGuard из NetworkManager (#78): щелчок подключает или отключает
fn vpn(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let on = crate::net::vpns(&st.net).any(|c| c.active);
    let mut y = head(ui, b, "shield", "vpn", if on { "защищено" } else { "отключено" });
    if !st.net.msg.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), &st.net.msg, if st.net.busy { t.text_dim } else { t.warn });
        y += 24;
    }
    if crate::net::vpns(&st.net).next().is_none() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), if st.net.loaded { "профилей vpn нет: добавь в NetworkManager" } else { "смотрю…" }, t.text_faint);
    }
    let on_fg = yami_px::theme::contrast_fg(t.blood);
    for c in crate::net::vpns(&st.net).take(10) {
        let r = R::new(b.x, y, b.w, 26);
        ui.button(r, "", "", Tone::Ghost, c.active, !st.net.busy, Act::NetConn(c.uuid.clone(), c.active));
        ui.cv.fill(R::new(r.x + 8, r.cy() - 3, 6, 6), if c.active { on_fg } else { t.border });
        ui.text_in(PX, R::new(r.x + 22, r.y, r.w - 30, r.h), &c.name, if c.active { on_fg } else { t.text });
        y += 30;
    }
    ui.button(R::new(b.x, b.bottom() - 28, b.w, 28), "все подключения", "gear", Tone::Plain, false, true, Act::OpenTab("net"));
}

fn net(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.sys;
    let sub = if s.online { s.ip.clone() } else { "нет сети".to_string() };
    let mut y = head(ui, b, "net", "сеть", &sub);
    if st.net.active.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), if st.net.loaded { "не подключено" } else { "смотрю…" }, t.text_faint);
        y += 22;
    }
    for (name, kind, dev) in &st.net.active {
        ui.cv.fill(R::new(b.x, y + 7, 6, 6), t.ok);
        ui.text_in(PX, R::new(b.x + 14, y, b.w - 120, 20), name, t.text);
        ui.text_right(PX, R::new(b.x, y, b.w, 20), &format!("{kind} · {dev}"), t.text_faint);
        y += 22;
    }
    y += 6;
    // ↓↑ график
    let full = s.h_rx.max().max(s.h_tx.max()).max(64.0 * 1024.0);
    let rx: Vec<f32> = s.h_rx.tail(120).iter().map(|v| v / full).collect();
    let tx: Vec<f32> = s.h_tx.tail(120).iter().map(|v| v / full).collect();
    let w1 = ui.text_in(PX, R::new(b.x, y, 160, 20), &crate::tf!("↓ {}/с", "↓ {}/s", "↓ {}/s", crate::sys::rate(s.rx)), t.red);
    ui.text_in(PX, R::new(b.x + w1 + 16, y, 160, 20), &crate::tf!("↑ {}/с", "↑ {}/s", "↑ {}/s", crate::sys::rate(s.tx)), t.text_dim);
    ui.text_right(PX, R::new(b.x, y, b.w, 20), &crate::tf!("пик {}/с", "peak {}/s", "pico {}/s", crate::sys::rate(full as f64)), t.text_faint);
    y += 24;
    let gr = R::new(b.x, y, b.w, 90);
    ui.cv.pxbox(gr, &BoxStyle::new(t.code_bg, t.border));
    widgets::graph(ui, gr.inset(6), &rx, "line", "scroll", st.sys_phase(), t.red, Some((&tx, t.text_dim)));
    y += 100;
    // Wi-Fi
    if st.net.wifi_present {
        ui.toggle(R::new(b.x, y, 140, 26), "wi-fi", "", st.net.wifi_on, Act::Wifi(!st.net.wifi_on));
        if st.net.wifi_on {
            ui.button(R::new(b.right() - 110, y, 110, 24), "искать", "search", Tone::Ghost, false, !st.net.busy, Act::WifiRescan);
            // поделиться сетью: QR с паролем для камеры телефона (qr.rs)
            if crate::qr::target(st).is_some() {
                ui.button(R::new(b.right() - 182, y, 66, 24), "QR", "qr", Tone::Ghost, st.wifi_qr.is_some(), true, Act::WifiQr);
            }
        }
        y += 34;
        y = crate::qr::draw(ui, st, b, y);
        if !st.net.msg.is_empty() {
            let c = if st.net.busy { t.text_dim } else { t.warn };
            ui.text_in(PX, R::new(b.x, y - 4, b.w, 20), &st.net.msg, c);
            y += 24;
        }
        if st.net.wifi_on {
            let on_fg = yami_px::theme::contrast_fg(t.blood);
            for n in st.net.nets.iter().take(8) {
                let r = R::new(b.x, y, b.w, 26);
                ui.button(r, "", "", Tone::Ghost, n.active, !st.net.busy, Act::WifiNet(n.ssid.clone()));
                // сила сигнала — 4 столбика
                for k in 0..4 {
                    let on = n.signal as i32 > k * 25;
                    let col = if on {
                        if n.active { on_fg } else { t.red }
                    } else if n.active {
                        on_fg.fade(0.35)
                    } else {
                        t.border
                    };
                    ui.cv.fill(R::new(r.x + 6 + k * 4, r.y + 18 - k * 3, 3, 3 + k * 3), col);
                }
                ui.text_in(PX, R::new(r.x + 30, r.y, r.w - 90, r.h), &n.ssid, if n.active { on_fg } else { t.text });
                if n.secure {
                    let lock_c = if n.active { on_fg.fade(0.8) } else if n.known { t.text_dim } else { t.text_faint };
                    ui.cv.icon("lock", r.right() - 40, r.cy() - 7, 2, lock_c);
                }
                ui.text_right(PX, R::new(r.x, r.y, r.w - 4, r.h), &format!("{}", n.signal), if n.active { on_fg.fade(0.8) } else { t.text_faint });
                y += 28;
                if st.wifi_target == n.ssid {
                    let focused = st.field_focus == Some("wifi");
                    ui.secret(R::new(b.x + 30, y, b.w - 130, 30), &st.wifi_pass, "пароль", focused, st.caps, &st.niri.kb_hint(), Act::SField("wifi"));
                    ui.button(R::new(b.right() - 92, y + 2, 92, 26), "войти", "check", Tone::Primary, false, true, Act::WifiNet(n.ssid.clone()));
                    y += 44;
                }
            }
        }
    }
    ui.button(R::new(b.x, b.bottom() - 28, b.w, 28), "все подключения", "gear", Tone::Plain, false, true, Act::OpenTab("net"));
}

// ── bluetooth ───────────────────────────────────────────────────────────────
fn bt(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.bt;
    let conn = s.devices.iter().filter(|d| d.connected).count();
    let sub = if !s.present { "нет адаптера".to_string() } else if conn > 0 { crate::tf!("подключено {conn}", "{conn} connected", "{conn} conectados") } else { String::new() };
    let mut y = head(ui, b, "bt", "bluetooth", &sub);
    if !s.present {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "адаптер не найден (bluez не запущен?)", t.text_faint);
        return;
    }
    ui.toggle(R::new(b.x, y, 160, 26), "включён", "", s.powered, Act::BtPower(!s.powered));
    if s.powered {
        ui.button(R::new(b.right() - 110, y, 110, 24), if s.discovering { "ищу…" } else { "искать" }, "search", Tone::Ghost, s.discovering, !s.discovering, Act::BtScan);
    }
    y += 36;
    if !s.msg.is_empty() {
        ui.text_in(PX, R::new(b.x, y - 4, b.w, 20), &s.msg, t.warn);
        y += 24;
    }
    if !s.powered {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "выключен", t.text_faint);
    } else if s.devices.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "устройств нет — нажми «искать»", t.text_faint);
    }
    if s.powered {
        let on_fg = yami_px::theme::contrast_fg(t.blood);
        for d in s.devices.iter().take(8) {
            let r = R::new(b.x, y, b.w, 30);
            ui.button(r, "", "", Tone::Ghost, d.connected, true, Act::BtDev(d.path.clone()));
            ui.cv.icon(d.icon7(), r.x + 8, r.cy() - 7, 2, if d.connected { on_fg } else { t.text_dim });
            ui.text_in(PX, R::new(r.x + 30, r.y, r.w - 130, r.h), &d.name, if d.connected { on_fg } else { t.text });
            let st_txt = if s.busy == d.path { "подождите…".to_string() } else if d.connected { "подключено".to_string() } else if d.paired { "сопряжено".to_string() } else { "новое".to_string() };
            let st_txt = match d.battery {
                Some(p) => format!("{p}% · {}", crate::i18n::tr(&st_txt)),
                None => st_txt,
            };
            ui.text_right(PX, R::new(r.x, r.y, r.w - 8, r.h), &st_txt, if d.connected { on_fg.fade(0.8) } else { t.text_faint });
            y += 34;
        }
    }
    ui.button(R::new(b.x, b.bottom() - 28, b.w, 28), "все устройства", "gear", Tone::Plain, false, true, Act::BtSettings);
}

// ── батарея и профиль питания ───────────────────────────────────────────────
fn profile(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let p = &st.prof;
    let has_bat = st.sys.bat.is_some();
    let mut y = head(ui, b, if has_bat { "bolt" } else { p.icon() }, if has_bat { "батарея" } else { "профиль питания" }, "");
    if let Some(bat) = st.sys.bat {
        let col = if bat.charging || bat.plugged { t.ok } else if bat.pct <= 15 { t.ember } else { t.red };
        ui.cv.battery(b.x, y + 3, 2, bat.pct as f32 / 100.0, t.text_dim, col, t.surface_hi.lerp(t.border, 0.45));
        let state = if bat.charging { "заряжается" } else if bat.plugged { "от сети" } else { "от батареи" };
        let w = ui.text_in(PX, R::new(b.x + 30, y, 54, 20), &format!("{}%", bat.pct), t.text_hi);
        ui.text_in(PX, R::new(b.x + 30 + w + 8, y, b.w - 140, 20), state, t.text_dim);
        if let Some(m) = bat.mins {
            let left = if m >= 60 { crate::tf!("{} ч {} мин", "{} h {} min", "{} h {} min", m / 60, m % 60) } else { crate::tf!("{} мин", "{} min", "{} min", m) };
            ui.text_right(PX, R::new(b.x, y, b.w, 20), &left, t.text_dim);
        }
        y += 34;
        if let Some(h) = bat.health {
            let s = crate::tf!("состояние батареи: {}%", "battery health: {}%", "saúde da bateria: {}%", h);
            ui.text_in(PX, R::new(b.x, y - 4, b.w, 18), &s, if h < 80 { t.ember } else { t.text_faint });
            y += 20;
        }
    }
    // компактный горизонтальный ряд профилей питания: низкий / стандарт / максимум
    if p.present {
        const SHORT: &[(&str, &str)] = &[("power-saver", "низкий"), ("balanced", "стандарт"), ("performance", "максимум")];
        let gap = 6;
        let bw = (b.w - gap * 2) / 3;
        for (i, (k, label)) in SHORT.iter().enumerate() {
            let have = p.list.iter().any(|l| l == k);
            let on = p.active == *k;
            let r = R::new(b.x + i as i32 * (bw + gap), y, if i == 2 { b.w - 2 * (bw + gap) } else { bw }, 28);
            ui.button(r, label, "", if on { Tone::Primary } else { Tone::Plain }, on, have, Act::Prof((*k).to_string()));
        }
        y += 38;
        if !p.degraded.is_empty() {
            ui.text_in(PX, R::new(b.x, y - 4, b.w, 18), &crate::tf!("урезано: {}", "limited: {}", "limitado: {}", p.degraded), t.ember);
            y += 22;
        }
    } else if !has_bat {
        ui.wrap(PX, R::new(b.x, y, b.w, 60), "power-profiles-daemon не запущен: установи его и включи (systemctl enable --now power-profiles-daemon)", t.text_faint, 3);
        return;
    }
    if let Some(lim) = st.sys.bat.and_then(|bat| bat.charge_limit) {
        ui.text_in(PX, R::new(b.x, y, 180, 18), "предел заряда", t.text_dim);
        y += 22;
        let opts: [(u8, &str); 4] = [(60, "60%"), (80, "80%"), (90, "90%"), (100, "100%")];
        let gap = 5;
        let bw = (b.w - gap * 3) / 4;
        for (i, (v, label)) in opts.iter().enumerate() {
            let r = R::new(b.x + i as i32 * (bw + gap), y, if i == 3 { b.w - 3 * (bw + gap) } else { bw }, 24);
            ui.button(r, label, "", if *v == lim { Tone::Primary } else { Tone::Plain }, *v == lim, true, Act::BatLimit(*v));
        }
        y += 32;
    }
    // 24-часовой / 6-часовой график заряда (только на устройствах с батареей)
    if has_bat {
        draw_bat_graph(ui, st, R::new(b.x, y + 2, b.w, 148));
    }
}

/// график истории заряда батареи: 100/50/0%, раскраска по состоянию, разрывы на время сна, переключение 24ч/6ч и вида
fn draw_bat_graph(ui: &mut Ui, st: &State, r: R) {
    use crate::bathist::BatState;
    let t = ui.t;
    let hrs = st.bat_hist.window_hours();
    let title = if hrs == 6 { "заряд за 6 часов" } else { "заряд за 24 часа" };
    // кнопки настройки графика справа: диапазон (24 ч / 6 ч) и вид (линия / столбики)
    let style_r = R::new(r.right() - 24, r.y, 24, 18);
    let hrs_lbl = if hrs == 6 { "6 ч" } else { "24 ч" };
    let hrs_w = (ui.w(PX, hrs_lbl) + 12).max(40);
    let hrs_r = R::new(style_r.x - hrs_w - 4, r.y, hrs_w, 18);
    ui.text_in(PX, R::new(r.x, r.y, hrs_r.x - r.x - 4, 18), title, t.text);
    ui.button(hrs_r, hrs_lbl, "", Tone::Ghost, false, true, Act::BatGraph("hours"));
    ui.button(style_r, "", if st.bat_hist.bars { "chart" } else { "grid" }, Tone::Ghost, st.bat_hist.bars, true, Act::BatGraph("style"));

    let axis_w = 40;
    let plot = R::new(r.x + axis_w, r.y + 24, r.w - axis_w, 80);
    ui.cv.pxbox(plot, &BoxStyle::new(t.code_bg, t.border.fade(0.75)));
    // горизонтальные направляющие 100%, 50%, 0%
    for (frac, lbl) in [(0.0f32, "100%"), (0.5, "50%"), (1.0, "0%")] {
        let gy = plot.y + (frac * (plot.h - 2) as f32).round() as i32;
        if frac > 0.0 && frac < 1.0 {
            ui.cv.fill(R::new(plot.x + 1, gy, plot.w - 2, 1), t.border.fade(0.45));
        }
        ui.text_right(PX, R::new(r.x, gy - 7, axis_w - 6, 14), lbl, t.text_faint);
    }

    let inner = plot.inset(2);
    let bins = if st.bat_hist.bars { (inner.w / 5).max(12) as usize } else { (inner.w / 3).max(24) as usize };
    let now = if st.bat_hist.last_record > 0 && st.bat_hist.samples.last().is_some_and(|s| s.ts == st.bat_hist.last_record) {
        crate::bathist::now_unix().max(st.bat_hist.last_record)
    } else {
        crate::bathist::now_unix()
    };
    let pts = st.bat_hist.buckets(now, bins);
    let col_of = |s: BatState| match s {
        BatState::Charge => t.ok,
        BatState::Discharge => t.red,
        BatState::Pause => t.text_dim,
        BatState::Mixed => t.warn,
    };
    ui.cv.push_clip(inner);
    if st.bat_hist.bars {
        let step = inner.w as f32 / bins as f32;
        let bw = (step.floor() as i32 - 1).max(2);
        for (i, slot) in pts.iter().enumerate() {
            let Some((pct, state)) = *slot else { continue };
            let x = inner.x + (i as f32 * step).round() as i32;
            let h = ((pct / 100.0).clamp(0.0, 1.0) * inner.h as f32).round() as i32;
            if h > 0 {
                let c = col_of(state);
                ui.cv.fill(R::new(x, inner.bottom() - h, bw, h), c.fade(0.8));
                ui.cv.fill(R::new(x, inner.bottom() - h, bw, 2.min(h)), c);
            }
        }
    } else {
        let mut prev: Option<(i32, i32)> = None;
        for (i, slot) in pts.iter().enumerate() {
            let Some((pct, state)) = *slot else {
                prev = None;
                continue;
            };
            let x = inner.x + ((i as f32 / (bins.saturating_sub(1).max(1)) as f32) * (inner.w - 2).max(1) as f32).round() as i32;
            let y = inner.bottom() - 2 - ((pct / 100.0).clamp(0.0, 1.0) * (inner.h - 4).max(1) as f32).round() as i32;
            let c = col_of(state);
            if let Some((px, py)) = prev {
                // пошаговая пиксельная линия (Брезенхэм / интерполяция по X) толщиной 2 px
                let dx = (x - px).abs().max(1);
                for s in 0..=dx {
                    let frac = s as f32 / dx as f32;
                    let lx = px + s;
                    let ly = py + ((y - py) as f32 * frac).round() as i32;
                    ui.cv.fill(R::new(lx, ly, 2, 2), c);
                }
            } else {
                ui.cv.fill(R::new(x, y, 2, 2), c);
            }
            prev = Some((x, y));
        }
    }
    ui.cv.pop_clip();

    // ось X: -24 ч, -12 ч, сейчас (или -6 ч, -3 ч, сейчас)
    let xy = plot.bottom() + 4;
    let (l0, l1) = if hrs == 6 { ("−6 ч", "−3 ч") } else { ("−24 ч", "−12 ч") };
    ui.text_in(PX, R::new(plot.x, xy, 64, 16), l0, t.text_faint);
    ui.text_center(PX, R::new(plot.x, xy, plot.w, 16), l1, t.text_faint);
    ui.text_right(PX, R::new(plot.x, xy, plot.w, 16), "сейчас", t.text_faint);

    // легенда снизу
    let ly = xy + 20;
    let items: [(crate::gfx::C, &str); 4] = [(t.ok, "заряд"), (t.red, "разряд"), (t.text_dim, "пауза"), (t.warn, "смеш.")];
    let mut lx = plot.x;
    for (c, lbl) in items {
        ui.cv.fill(R::new(lx, ly + 6, 6, 3), c);
        let tw = ui.text_in(PX, R::new(lx + 9, ly, 80, 16), lbl, t.text_dim);
        lx += 9 + tw + 10;
    }
}

// ── система ─────────────────────────────────────────────────────────────────
fn sys(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.sys;
    let up = std::fs::read_to_string("/proc/uptime").ok().and_then(|x| x.split_whitespace().next().and_then(|v| v.parse::<f64>().ok())).unwrap_or(0.0) as u64;
    let mut y = head(ui, b, "cpu", "система", &crate::tf!("работает {} ч {} мин", "up {} h {} min", "em execução há {} h {} min", up / 3600, up / 60 % 60));
    let mut rows: Vec<(&str, &str, String, &str)> = vec![
        ("cpu", "процессор", format!("{:.0}%", s.cpu * 100.0), "cpu"),
        ("ram", "память", crate::tf!("{:.1} / {:.0} ГБ", "{:.1} / {:.0} GB", "{:.1} / {:.0} GB", s.mem_used, s.mem_total), "ram"),
        ("temp", "температура", format!("{:.0}°C", s.temp), "temp"),
        ("temp", "видеокарта", if s.gpu_sleep { "сон".into() } else if s.gpu_temp > 0.0 { format!("{:.0}°C  {:.0}%", s.gpu_temp, s.gpu_load * 100.0) } else { "—".into() }, "gpu"),
    ];
    if s.zram_total > 0.0 {
        rows.push(("ram", "zram", crate::tf!("{:.1} / {:.0} ГБ", "{:.1} / {:.0} GB", "{:.1} / {:.0} GB", s.zram_used, s.zram_total), "swap"));
    } else if s.swap_total > 0.0 {
        rows.push(("ram", "подкачка", crate::tf!("{:.1} / {:.0} ГБ", "{:.1} / {:.0} GB", "{:.1} / {:.0} GB", s.swap_used, s.swap_total), "swap"));
    }
    for (icon, label, val, src) in rows {
        ui.cv.icon(icon, b.x, y + 3, 2, t.red);
        ui.text_in(PX, R::new(b.x + 22, y, 200, 20), label, t.text_dim);
        ui.text_right(PX, R::new(b.x, y, b.w, 20), &val, t.text);
        let (ser, full) = s.series(src);
        let data: Vec<f32> = ser.tail(140).iter().map(|v| v / full).collect();
        let gr = R::new(b.x, y + 24, b.w, 42);
        widgets::graph(ui, gr, &data, "bars", "scroll", st.sys_phase(), if src == "temp" && s.temp > 80.0 { t.ember } else { t.red }, None);
        y += 74;
    }
    ui.text_in(PX, R::new(b.x, y, 140, 20), "диск /", t.text_dim);
    ui.cv.gauge(R::new(b.x + 90, y + 4, b.w - 150, 12), 24, s.disk, t.red, t.surface.lerp(t.border, 0.3), 2);
    ui.text_right(PX, R::new(b.x, y, b.w, 20), &format!("{:.0}%", s.disk * 100.0), t.text);
    ui.button(R::new(b.x, b.bottom() - 28, b.w, 28), "процессы", "cpu", Tone::Plain, false, true, Act::SysMon);
}

impl App {
    pub fn popup_key(&mut self, e: &KeyEvent) {
        if self.st.field_focus == Some("weather_city") {
            match e.keysym {
                Keysym::Escape => {
                    self.st.field_focus = None;
                    self.st.weather_ui.picker = false;
                    self.st.weather_ui.hits.clear();
                    self.resize_popup();
                }
                Keysym::Return | Keysym::KP_Enter => {
                    self.weather_search();
                }
                _ => {
                    let mods = self.mods;
                    App::edit_text(&mut self.st.weather_field, e, &mods);
                }
            }
            self.dirty(&SKind::Popup);
            return;
        }
        if self.st.field_focus == Some("wifi") {
            match e.keysym {
                Keysym::Escape => {
                    self.st.field_focus = None;
                    self.st.wifi_target.clear();
                    self.st.wifi_pass.wipe();
                    self.resize_popup();
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let ssid = self.st.wifi_target.clone();
                    self.wifi_connect(&ssid);
                }
                _ => {
                    let mods = self.mods;
                    App::edit_field(&mut self.st.wifi_pass, e, &mods);
                }
            }
            self.dirty(&SKind::Popup);
            return;
        }
        if e.keysym == Keysym::Escape {
            if self.st.popup.as_ref().is_some_and(|p| p.back.is_some()) {
                self.control_back();
            } else {
                self.close_popup();
            }
        }
    }

    /// щелчок по сети. Подключённая — отключить; новая с паролем — сначала поле; иначе пробуем,
    /// а если NetworkManager попросит пароль (не сохранён, лежал в KWallet живой сессии, сменили),
    /// поток вернёт `ask` и поле откроется само (app.rs, Msg::Net)
    pub fn wifi_connect(&mut self, ssid: &str) {
        if self.st.net.busy {
            return;
        }
        let Some(n) = self.st.net.nets.iter().find(|n| n.ssid == ssid).cloned() else { return };
        if n.active {
            let by = if n.uuid.is_empty() { ["id".to_string(), n.ssid.clone()] } else { ["uuid".to_string(), n.uuid.clone()] };
            crate::net::wifi_cmd(vec!["connection".into(), "down".into(), by[0].clone(), by[1].clone()], self.tx.clone(), self.st.net.clone());
            return;
        }
        let typed = self.st.wifi_target == ssid && !self.st.wifi_pass.text.is_empty();
        if !n.known && n.secure && !typed && !n.sec.contains("802.1X") {
            self.st.wifi_target = ssid.to_string();
            self.st.wifi_pass.wipe();
            self.st.field_focus = Some("wifi");
            self.resize_popup();
            self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Modal));
            return;
        }
        let pass = typed.then(|| std::mem::take(&mut self.st.wifi_pass.text));
        self.st.wifi_target.clear();
        self.st.wifi_pass.wipe();
        self.st.field_focus = None;
        crate::net::wifi_connect(n, pass, self.tx.clone(), self.st.net.clone());
        self.resize_popup();
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Modal));
    }
}
