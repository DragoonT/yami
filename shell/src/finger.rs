// Отпечатки пальцев (#55): разблокировка экрана касанием и нативная вкладка настроек с картой
// двух рук через fprintd по системной шине D-Bus (net.reactivated.Fprint). Без новых крейтов и
// внешних окон; без сканера или fprintd вкладка честно сообщает об этом, а замок остаётся прежним.

use crate::app::{App, Msg, SKind, State};
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::{num_btn, title};
use crate::ui::{Act, Cur, Tone, Ui};
use calloop::channel::Sender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zbus::blocking::{MessageIterator, Proxy};
use zbus::zvariant::OwnedObjectPath;

/// десять пальцев по именам fprintd: id, короткая русская подпись, (рука 0=левая/1=правая, индекс 0..5 слева направо)
pub const FINGERS: &[(&str, &str, u8, usize)] = &[
    ("left-little-finger", "левый мизинец", 0, 0),
    ("left-ring-finger", "левый безымянный", 0, 1),
    ("left-middle-finger", "левый средний", 0, 2),
    ("left-index-finger", "левый указательный", 0, 3),
    ("left-thumb", "левый большой", 0, 4),
    ("right-thumb", "правый большой", 1, 0),
    ("right-index-finger", "правый указательный", 1, 1),
    ("right-middle-finger", "правый средний", 1, 2),
    ("right-ring-finger", "правый безымянный", 1, 3),
    ("right-little-finger", "правый мизинец", 1, 4),
];

/// состояние подсистемы отпечатков
#[derive(Clone, Debug, Default)]
pub struct FState {
    pub probed: bool,
    pub present: bool,
    pub device_name: String,
    pub stages: u32,
    pub enrolled: Vec<String>,
    /// read-only проверка pam_fprintd.so в /etc/pam.d/{greetd,sudo,polkit-1}
    pub pam_greetd: bool,
    pub pam_sudo: bool,
    pub pam_polkit: bool,
    /// выбранный палец в настройках
    pub selected: String,
    /// идёт запись этого пальца: (имя, выполнено шагов, всего шагов, подсказка)
    pub enrolling: Option<(String, u32, u32, String)>,
    /// двойное подтверждение удаления (имя пальца, момент первого клика)
    pub confirm_del: Option<(String, Instant)>,
    pub msg: String,
    /// статус сканера на экране блокировки (пусто — не активен)
    pub lock_hint: String,
}

#[derive(Debug)]
pub enum FEv {
    Probed {
        present: bool,
        device_name: String,
        stages: u32,
        enrolled: Vec<String>,
        pam: (bool, bool, bool),
    },
    EnrollProgress {
        finger: String,
        stage: u32,
        total: u32,
        hint: String,
    },
    EnrollDone {
        finger: String,
        ok: bool,
        msg: String,
    },
    Deleted {
        ok: bool,
        msg: String,
    },
    /// событие проверки на экране блокировки (поколение замка)
    LockMatch(u64),
    LockStatus(u64, String, bool),
}

fn pam_has_fprintd(service: &str) -> bool {
    let p = format!("/etc/pam.d/{service}");
    let Ok(t) = std::fs::read_to_string(p) else { return false };
    pam_text_has_fprintd(&t)
}

fn pam_text_has_fprintd(text: &str) -> bool {
    text.lines().any(|l| {
        let s = l.trim();
        !s.is_empty() && !s.starts_with('#') && s.contains("pam_fprintd.so")
    })
}

fn device_path(c: &zbus::blocking::Connection) -> Option<OwnedObjectPath> {
    let m = Proxy::new(c, "net.reactivated.Fprint", "/net/reactivated/Fprint/Manager", "net.reactivated.Fprint.Manager").ok()?;
    let r = m.call_method("GetDefaultDevice", &()).ok()?;
    r.body().deserialize::<OwnedObjectPath>().ok()
}

/// перевести код ответа fprintd в понятную подсказку
fn hint_of(code: &str) -> &'static str {
    match code {
        "enroll-stage-passed" => "приложи палец ещё раз",
        "enroll-completed" => "отпечаток записан",
        "enroll-retry-scan" | "verify-retry-scan" => "приложи ещё раз",
        "enroll-swipe-too-short" | "verify-swipe-too-short" => "слишком быстро — задержи палец",
        "enroll-finger-not-centered" | "verify-finger-not-centered" => "положи палец по центру",
        "enroll-remove-and-retry" | "verify-remove-and-retry" => "подними палец и приложи снова",
        "enroll-data-full" => "память сканера заполнена",
        "verify-no-match" => "отпечаток не совпал",
        "verify-disconnected" | "enroll-disconnected" => "сканер отключён",
        _ => "приложи палец к сканеру",
    }
}

/// опрос сканера, записанных пальцев и PAM (в фоновой нити)
pub fn probe(tx: Sender<Msg>) {
    std::thread::Builder::new()
        .name("fprint-probe".into())
        .spawn(move || {
            let pam = (pam_has_fprintd("greetd"), pam_has_fprintd("sudo"), pam_has_fprintd("polkit-1"));
            let Some(c) = crate::net::system() else {
                let _ = tx.send(Msg::Finger(FEv::Probed { present: false, device_name: String::new(), stages: 5, enrolled: vec![], pam }));
                return;
            };
            let Some(path) = device_path(&c) else {
                let _ = tx.send(Msg::Finger(FEv::Probed { present: false, device_name: String::new(), stages: 5, enrolled: vec![], pam }));
                return;
            };
            let Ok(dev) = Proxy::new(&c, "net.reactivated.Fprint", path.as_str(), "net.reactivated.Fprint.Device") else {
                let _ = tx.send(Msg::Finger(FEv::Probed { present: false, device_name: String::new(), stages: 5, enrolled: vec![], pam }));
                return;
            };
            let device_name: String = dev.get_property("name").unwrap_or_else(|_| "fprintd".into());
            let stages: u32 = dev.get_property::<i32>("num-enroll-stages").map(|n| n.clamp(1, 30) as u32).unwrap_or(5);
            let enrolled: Vec<String> = dev.call_method("ListEnrolledFingers", &("",)).ok().and_then(|r| r.body().deserialize().ok()).unwrap_or_default();
            let _ = tx.send(Msg::Finger(FEv::Probed { present: true, device_name, stages, enrolled, pam }));
        })
        .ok();
}

/// уникальное имя владельца сервиса на системной шине: в zbus 5 MatchRule с well-known sender
/// пропускает unicast-сигналы от любого процесса, поэтому sender проверяем явно по GetNameOwner
fn fprint_owner(c: &zbus::blocking::Connection) -> Option<String> {
    let p = Proxy::new(c, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus").ok()?;
    let m = p.call_method("GetNameOwner", &("net.reactivated.Fprint",)).ok()?;
    m.body().deserialize::<String>().ok().filter(|s| s.starts_with(':'))
}

fn sender_is_owner(c: &zbus::blocking::Connection, owner: &mut Option<String>, msg_sender: Option<&str>) -> bool {
    let Some(s) = msg_sender.filter(|s| s.starts_with(':')) else { return false };
    if owner.as_deref() == Some(s) {
        return true;
    }
    // сервис мог перезапуститься с новым unique name: переспрашиваем у брокера D-Bus (fail-closed)
    *owner = fprint_owner(c);
    owner.as_deref() == Some(s)
}

/// запись выбранного пальца (в фоновой нити, с отменой по флагу)
pub fn enroll_start(finger: String, total: u32, tx: Sender<Msg>, cancel: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("fprint-enroll".into())
        .spawn(move || {
            let fail = |msg: &str| {
                let _ = tx.send(Msg::Finger(FEv::EnrollDone { finger: finger.clone(), ok: false, msg: msg.to_string() }));
            };
            let Some(c) = crate::net::system() else { return fail("нет доступа к системной шине D-Bus") };
            let Some(path) = device_path(&c) else { return fail("сканер отпечатков не найден") };
            let Ok(dev) = Proxy::new(&c, "net.reactivated.Fprint", path.as_str(), "net.reactivated.Fprint.Device") else { return fail("ошибка подключения к fprintd") };
            let mut owner = fprint_owner(&c);
            if owner.is_none() {
                return fail("ошибка подключения к fprintd");
            }
            let Ok(rule) = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender("net.reactivated.Fprint")
                .and_then(|b| b.path(path.as_str()))
                .and_then(|b| b.interface("net.reactivated.Fprint.Device"))
                .and_then(|b| b.member("EnrollStatus"))
                .map(|b| b.build())
            else {
                return fail("ошибка подписки на fprintd");
            };
            let Ok(it) = MessageIterator::for_match_rule(rule, &c, Some(16)) else { return fail("ошибка подписки на fprintd") };
            if dev.call_method("Claim", &("",)).is_err() {
                return fail("сканер занят другой программой");
            }
            if dev.call_method("EnrollStart", &(finger.as_str(),)).is_err() {
                let _ = dev.call_method("Release", &());
                return fail("не удалось начать запись отпечатка");
            }
            let mut stage = 0u32;
            let _ = tx.send(Msg::Finger(FEv::EnrollProgress { finger: finger.clone(), stage, total, hint: "приложи палец к сканеру".into() }));
            let mut ok = false;
            let mut final_msg = String::new();
            for m in it {
                if cancel.load(Ordering::Relaxed) {
                    final_msg = "запись отменена".into();
                    break;
                }
                let Ok(m) = m else { continue };
                if !sender_is_owner(&c, &mut owner, m.header().sender().map(|s| s.as_str())) {
                    continue;
                }
                let Ok((res, done)) = m.body().deserialize::<(String, bool)>() else { continue };
                if res == "enroll-stage-passed" {
                    stage = (stage + 1).min(total);
                } else if res == "enroll-completed" {
                    stage = total;
                    ok = true;
                }
                let hint = hint_of(&res).to_string();
                if done {
                    final_msg = hint;
                    break;
                }
                let _ = tx.send(Msg::Finger(FEv::EnrollProgress { finger: finger.clone(), stage, total, hint }));
            }
            let _ = dev.call_method("EnrollStop", &());
            let _ = dev.call_method("Release", &());
            let _ = tx.send(Msg::Finger(FEv::EnrollDone { finger, ok, msg: final_msg }));
        })
        .ok();
}

/// удалить один записанный отпечаток
pub fn delete_finger(finger: String, tx: Sender<Msg>) {
    std::thread::Builder::new()
        .name("fprint-del".into())
        .spawn(move || {
            let Some(c) = crate::net::system() else { return };
            let Some(path) = device_path(&c) else { return };
            let Ok(dev) = Proxy::new(&c, "net.reactivated.Fprint", path.as_str(), "net.reactivated.Fprint.Device") else { return };
            if dev.call_method("Claim", &("",)).is_err() {
                let _ = tx.send(Msg::Finger(FEv::Deleted { ok: false, msg: "сканер занят другой программой".into() }));
                return;
            }
            let ok = dev.call_method("DeleteEnrolledFinger", &(finger.as_str(),)).is_ok();
            let _ = dev.call_method("Release", &());
            let _ = tx.send(Msg::Finger(FEv::Deleted { ok, msg: if ok { "отпечаток удалён".into() } else { "не удалось удалить отпечаток".into() } }));
        })
        .ok();
}

/// проверка отпечатка на экране блокировки: работает в фоне до совпадения, отмены или исчерпания попыток
pub fn verify_lock(gen: u64, max_tries: i32, tx: Sender<Msg>, cancel: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("fprint-lock".into())
        .spawn(move || {
            let Some(c) = crate::net::system() else { return };
            let Some(path) = device_path(&c) else { return };
            let Ok(dev) = Proxy::new(&c, "net.reactivated.Fprint", path.as_str(), "net.reactivated.Fprint.Device") else { return };
            let enrolled: Vec<String> = dev.call_method("ListEnrolledFingers", &("",)).ok().and_then(|r| r.body().deserialize().ok()).unwrap_or_default();
            if enrolled.is_empty() || cancel.load(Ordering::Relaxed) {
                return;
            }
            let mut owner = fprint_owner(&c);
            if owner.is_none() {
                return;
            }
            let Ok(rule) = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender("net.reactivated.Fprint")
                .and_then(|b| b.path(path.as_str()))
                .and_then(|b| b.interface("net.reactivated.Fprint.Device"))
                .and_then(|b| b.member("VerifyStatus"))
                .map(|b| b.build())
            else {
                return;
            };
            let Ok(mut it) = MessageIterator::for_match_rule(rule, &c, Some(16)) else { return };
            if dev.call_method("Claim", &("",)).is_err() {
                return;
            }
            let mut tries = 0i32;
            let _ = tx.send(Msg::Finger(FEv::LockStatus(gen, "или приложи палец".into(), false)));
            'outer: while tries < max_tries && !cancel.load(Ordering::Relaxed) {
                if dev.call_method("VerifyStart", &("any",)).is_err() {
                    break;
                }
                for m in it.by_ref() {
                    if cancel.load(Ordering::Relaxed) {
                        break 'outer;
                    }
                    let Ok(m) = m else { continue };
                    // защита от подделки VerifyStatus локальным процессом на system bus
                    if !sender_is_owner(&c, &mut owner, m.header().sender().map(|s| s.as_str())) {
                        continue;
                    }
                    let Ok((res, done)) = m.body().deserialize::<(String, bool)>() else { continue };
                    if res == "verify-match" {
                        let _ = dev.call_method("VerifyStop", &());
                        let _ = dev.call_method("Release", &());
                        if !cancel.load(Ordering::Relaxed) {
                            let _ = tx.send(Msg::Finger(FEv::LockMatch(gen)));
                        }
                        return;
                    }
                    if res == "verify-no-match" {
                        tries += 1;
                        let left = max_tries - tries;
                        let hint = if left > 0 { "отпечаток не совпал" } else { "попытки отпечатка кончились — введи пароль" };
                        let _ = tx.send(Msg::Finger(FEv::LockStatus(gen, hint.into(), true)));
                        let _ = dev.call_method("VerifyStop", &());
                        if left <= 0 {
                            break 'outer;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                        continue 'outer;
                    }
                    if done {
                        let _ = tx.send(Msg::Finger(FEv::LockStatus(gen, hint_of(&res).into(), true)));
                        let _ = dev.call_method("VerifyStop", &());
                        break 'outer;
                    }
                    let _ = tx.send(Msg::Finger(FEv::LockStatus(gen, hint_of(&res).into(), false)));
                }
            }
            let _ = dev.call_method("VerifyStop", &());
            let _ = dev.call_method("Release", &());
        })
        .ok();
}

/// пиксельная схема двух рук: клик по пальцу выбирает его (подсветка акцентом для записанных)
fn draw_hands(ui: &mut Ui, st: &State, area: R) {
    let t = ui.t;
    let f = &st.finger;
    ui.cv.pxbox(area, &BoxStyle::new(t.surface, t.border));
    let palm_w = 104;
    let palm_h = 64;
    let gap = 46;
    let total_w = palm_w * 2 + gap;
    let x0 = area.x + (area.w - total_w) / 2;
    let palm_y = area.y + 84;
    // длины 5 пальцев для левой руки (слева направо: мизинец → большой)
    let left_h = [40, 56, 62, 54, 34];
    for hand in 0..2u8 {
        let hx = x0 + hand as i32 * (palm_w + gap);
        // ладонь
        ui.cv.pxbox(R::new(hx, palm_y, palm_w, palm_h), &BoxStyle::new(t.panel, t.border));
        let label = if hand == 0 { "левая" } else { "правая" };
        ui.text_center(PX, R::new(hx, palm_y + palm_h - 24, palm_w, 18), label, t.text_faint);
        for (id, _, _, idx) in FINGERS.iter().filter(|x| x.2 == hand) {
            let i = *idx;
            let h = if hand == 0 { left_h[i] } else { left_h[4 - i] };
            let fw = 16;
            let fx = hx + 4 + i as i32 * 20;
            let fy = if (hand == 0 && i == 4) || (hand == 1 && i == 0) { palm_y + 12 } else { palm_y - h + 4 };
            let fr = R::new(fx, fy, fw, h);
            let enrolled = f.enrolled.iter().any(|e| e == id);
            let sel = f.selected == *id;
            let active = f.enrolling.as_ref().is_some_and(|e| e.0 == *id);
            let hov = ui.hover(fr);
            let bg = if active {
                t.ember
            } else if enrolled {
                t.red
            } else if sel || hov {
                t.surface_hi
            } else {
                t.bg.lerp(t.surface, 0.7)
            };
            let bd = if sel || active || hov { t.text_hi } else if enrolled { t.ember } else { t.border };
            ui.cv.pxbox(fr, &BoxStyle::new(bg, bd));
            // ноготь / подушечка
            ui.cv.fill(R::new(fr.x + 4, fr.y + 4, fr.w - 8, 6), if enrolled || active { t.on_accent.fade(0.45) } else { t.border.fade(0.5) });
            ui.zone(fr, Act::FingerPick(id), Cur::Pointer);
        }
    }
}

/// вкладка «настройки → отпечаток» (#55)
pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let f = &st.finger;
    let s = &st.set;
    let mut y = title(ui, b.x, b.y, b.w, "отпечаток пальца");
    if !f.probed {
        ui.text_in(PX, R::new(b.x, y, b.w, 22), "ищу сканер отпечатков…", t.text_dim);
        return;
    }
    if !f.present {
        let wh = ui.wrap(PX, R::new(b.x, y, b.w, 60), "сканер отпечатков не найден (или служба fprintd не запущена: установи fprintd)", t.text_faint, 3);
        y += wh + 12;
        let bw = (ui.w(PX, "проверить снова") + 38).max(168);
        ui.button(R::new(b.x, y, bw, 26), "проверить снова", "reload", Tone::Plain, false, true, Act::FingerOp("probe"));
        return;
    }
    let rw = (ui.w(PX, "обновить") + 36).max(112);
    ui.cv.icon("finger", b.x, y + 3, 2, t.red);
    ui.text_in(PX, R::new(b.x + 22, y, (b.w - rw - 32).max(80), 20), &f.device_name, t.text);
    ui.button(R::new(b.right() - rw, y - 2, rw, 24), "обновить", "reload", Tone::Plain, false, f.enrolling.is_none(), Act::FingerOp("probe"));
    y += 28;

    // карта двух рук
    let map = R::new(b.x, y, b.w, 164);
    draw_hands(ui, st, map);
    y += 174;

    // панель выбранного пальца или прогресс записи
    if let Some((ref fid, stage, total, ref hint)) = f.enrolling {
        let name = FINGERS.iter().find(|x| x.0 == fid).map(|x| x.1).unwrap_or(fid);
        ui.cv.pxbox(R::new(b.x, y, b.w, 72), &BoxStyle::new(t.surface, t.red));
        ui.text_in(PX, R::new(b.x + 12, y + 8, b.w - 130, 20), name, t.text_hi);
        ui.text_right(PX, R::new(b.x, y + 8, b.w - 12, 20), &format!("{stage}/{total}"), t.ember);
        ui.cv.gauge(R::new(b.x + 12, y + 32, b.w - 130, 8), total.clamp(3, 12) as i32, (stage as f32 / total.max(1) as f32).clamp(0.0, 1.0), t.red, t.border.fade(0.4), 2);
        ui.text_in(PX, R::new(b.x + 12, y + 46, b.w - 130, 18), hint, t.text_dim);
        ui.button(R::new(b.right() - 108, y + 26, 96, 28), "отмена", "close", Tone::Ghost, false, true, Act::FingerOp("cancel"));
        y += 82;
    } else {
        let sel_id = if f.selected.is_empty() { "right-index-finger" } else { f.selected.as_str() };
        let name = FINGERS.iter().find(|x| x.0 == sel_id).map(|x| x.1).unwrap_or(sel_id);
        let enrolled = f.enrolled.iter().any(|e| e == sel_id);
        let confirm = f.confirm_del.as_ref().is_some_and(|(id, at)| id == sel_id && at.elapsed() < Duration::from_secs(4));
        ui.cv.pxbox(R::new(b.x, y, b.w, 42), &BoxStyle::new(t.surface, t.border));
        if enrolled {
            let lbl = if confirm { "точно удалить?" } else { "удалить" };
            let rw = (ui.w(PX, "записать заново") + 36).max(114);
            let dw = (ui.w(PX, lbl) + 34).max(96);
            ui.text_in(PX, R::new(b.x + 12, y + 11, (b.w - rw - dw - 34).max(60), 20), name, t.text);
            ui.button(R::new(b.right() - rw - dw - 14, y + 7, dw, 28), lbl, "trash", if confirm { Tone::Danger } else { Tone::Ghost }, confirm, true, Act::FingerOp("delete"));
            ui.button(R::new(b.right() - rw - 8, y + 7, rw, 28), "записать заново", "finger", Tone::Primary, false, true, Act::FingerOp("enroll"));
        } else {
            let rw = (ui.w(PX, "записать") + 36).max(114);
            ui.text_in(PX, R::new(b.x + 12, y + 11, (b.w - rw - 28).max(60), 20), name, t.text);
            ui.button(R::new(b.right() - rw - 8, y + 7, rw, 28), "записать", "finger", Tone::Primary, false, true, Act::FingerOp("enroll"));
        }
        y += 50;
    }
    if !f.msg.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 18), &f.msg, t.text_dim);
        y += 24;
    }

    // настройки разблокировки замка
    y = title(ui, b.x, y, b.w, "экран блокировки");
    let half = (b.w - 20) / 2;
    ui.toggle(R::new(b.x, y, half, 40), "отпирать отпечатком", "пароль работает одновременно", s.finger_lock, Act::SBool("finger_lock"));
    num_btn(ui, R::new(b.x + half + 20, y + 7, half, 26), "попыток до пароля", s.num("finger_tries"), "finger_tries");
    y += 52;

    // read-only статус PAM
    y = title(ui, b.x, y, b.w, "системный PAM (только просмотр)");
    let row = |ui: &mut Ui, x: i32, y: i32, w: i32, name: &str, on: bool| {
        ui.cv.pxbox(R::new(x, y, w, 28), &BoxStyle::new(t.surface, if on { t.red } else { t.border }));
        ui.text_in(PX, R::new(x + 10, y + 4, w - 70, 20), name, t.text);
        ui.text_right(PX, R::new(x, y + 4, w - 10, 20), if on { "вкл" } else { "выкл" }, if on { t.ok } else { t.text_faint });
    };
    let cw = (b.w - 24) / 3;
    row(ui, b.x, y, cw, "sudo", f.pam_sudo);
    row(ui, b.x + cw + 12, y, cw, "polkit", f.pam_polkit);
    row(ui, b.x + 2 * (cw + 12), y, cw, "greetd", f.pam_greetd);
}

impl App {
    pub fn finger_probe(&mut self) {
        probe(self.tx.clone());
    }

    pub fn finger_click(&mut self, act: &Act) {
        match act {
            Act::FingerPick(id) => {
                if self.st.finger.enrolling.is_none() {
                    self.st.finger.selected = (*id).into();
                    self.st.finger.confirm_del = None;
                    self.st.finger.msg.clear();
                    self.dirty(&SKind::Modal);
                }
            }
            Act::FingerOp("probe") => {
                self.st.finger.msg.clear();
                self.finger_probe();
            }
            Act::FingerOp("enroll") => {
                if self.st.finger.enrolling.is_some() || !self.st.finger.present {
                    return;
                }
                let fid = if self.st.finger.selected.is_empty() { "right-index-finger".to_string() } else { self.st.finger.selected.clone() };
                let total = self.st.finger.stages.max(1);
                let cancel = Arc::new(AtomicBool::new(false));
                self.finger_cancel = Some(cancel.clone());
                self.st.finger.enrolling = Some((fid.clone(), 0, total, "приложи палец к сканеру".into()));
                self.st.finger.confirm_del = None;
                self.st.finger.msg.clear();
                enroll_start(fid, total, self.tx.clone(), cancel);
                self.dirty(&SKind::Modal);
            }
            Act::FingerOp("cancel") => {
                if let Some(c) = self.finger_cancel.take() {
                    c.store(true, Ordering::Relaxed);
                }
            }
            Act::FingerOp("delete") => {
                let fid = if self.st.finger.selected.is_empty() { "right-index-finger".to_string() } else { self.st.finger.selected.clone() };
                let confirmed = self.st.finger.confirm_del.as_ref().is_some_and(|(id, at)| *id == fid && at.elapsed() < Duration::from_secs(4));
                if confirmed {
                    self.st.finger.confirm_del = None;
                    delete_finger(fid, self.tx.clone());
                } else {
                    self.st.finger.confirm_del = Some((fid, Instant::now()));
                }
                self.dirty(&SKind::Modal);
            }
            _ => {}
        }
    }

    pub fn on_finger(&mut self, ev: FEv) {
        match ev {
            FEv::Probed { present, device_name, stages, enrolled, pam } => {
                let f = &mut self.st.finger;
                f.probed = true;
                f.present = present;
                f.device_name = device_name;
                f.stages = stages;
                f.enrolled = enrolled;
                (f.pam_greetd, f.pam_sudo, f.pam_polkit) = pam;
                if f.selected.is_empty() {
                    f.selected = f.enrolled.first().cloned().unwrap_or_else(|| "right-index-finger".into());
                }
                self.st.mods_here.hw.fingerprint = present;
                self.dirty(&SKind::Modal);
            }
            FEv::EnrollProgress { finger, stage, total, hint } => {
                self.st.finger.enrolling = Some((finger, stage, total, hint));
                self.dirty(&SKind::Modal);
            }
            FEv::EnrollDone { finger, ok, msg } => {
                self.st.finger.enrolling = None;
                self.finger_cancel = None;
                self.st.finger.msg = msg;
                if ok && !self.st.finger.enrolled.contains(&finger) {
                    self.st.finger.enrolled.push(finger);
                }
                self.finger_probe();
                self.dirty(&SKind::Modal);
            }
            FEv::Deleted { ok, msg } => {
                self.st.finger.msg = msg;
                if ok {
                    self.finger_probe();
                }
                self.dirty(&SKind::Modal);
            }
            FEv::LockMatch(g) => {
                if self.st.locked && g == self.finger_lock_gen {
                    self.st.lock_fails = 0;
                    self.st.lock_until = None;
                    self.unlock();
                    self.sync_desktop();
                    self.sync_widgets();
                    self.sync_titles();
                    self.sync_dock();
                }
            }
            FEv::LockStatus(g, hint, shake) => {
                if self.st.locked && g == self.finger_lock_gen {
                    self.st.finger.lock_hint = hint;
                    if shake {
                        self.st.lock_shake = Some(Instant::now());
                    }
                    for l in self.lock_surfs.iter_mut() {
                        l.dirty = true;
                    }
                }
            }
        }
    }

    /// запустить фоновую проверку отпечатка при запирании экрана
    pub fn finger_lock_start(&mut self) {
        self.finger_lock_stop();
        if !self.st.set.finger_lock {
            return;
        }
        self.finger_lock_gen = self.finger_lock_gen.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.finger_lock_cancel = Some(cancel.clone());
        verify_lock(self.finger_lock_gen, self.st.set.num("finger_tries"), self.tx.clone(), cancel);
    }

    /// остановить проверку отпечатка (разблокировали паролем или отменили)
    pub fn finger_lock_stop(&mut self) {
        self.finger_lock_gen = self.finger_lock_gen.wrapping_add(1);
        if let Some(c) = self.finger_lock_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.st.finger.lock_hint.clear();
    }
}

/// мок для `shot settings:finger` и `shot lock:finger`
pub fn mock() -> FState {
    FState {
        probed: true,
        present: true,
        device_name: "Synaptics WBDI (06cb:00bd)".into(),
        stages: 5,
        enrolled: vec!["right-index-finger".into(), "left-index-finger".into()],
        pam_greetd: false,
        pam_sudo: true,
        pam_polkit: true,
        selected: "right-index-finger".into(),
        enrolling: None,
        confirm_del: None,
        msg: String::new(),
        lock_hint: "или приложи палец".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pam_fprintd_detection_ignores_comments() {
        assert!(pam_text_has_fprintd("# comment\nauth sufficient pam_fprintd.so\n"));
        assert!(!pam_text_has_fprintd("# auth sufficient pam_fprintd.so\nauth required pam_unix.so\n"));
    }

    #[test]
    fn fprintd_hints_are_known() {
        assert_eq!(hint_of("verify-no-match"), "отпечаток не совпал");
        assert_eq!(hint_of("enroll-completed"), "отпечаток записан");
        assert_eq!(FINGERS.len(), 10);
    }
}
