// Экран запирается перед любым сном: крышка ноутбука, `systemctl suspend`, сон по таймеру системы, а
// не только из меню питания (lockSleep; идея из форка yami-lite). Шелл держит у logind «отложенную»
// блокировку сна (Inhibit "sleep" "delay"): собираясь спать, logind шлёт PrepareForSleep(true) и ждёт,
// пока её отпустят (не дольше InhibitDelayMaxSec, по умолчанию 5 с). Нить просит главную запереть
// экран и отпускает блокировку, когда niri подтвердил запирание (ext-session-lock «locked»), или сразу,
// если lockSleep выключен; после пробуждения (PrepareForSleep(false)) берёт её снова.
// Нет logind (elogind тоже его имя на шине) — нить просто выходит.

use crate::app::{App, Msg};
use calloop::channel::Sender;
use std::sync::mpsc;
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator, Proxy};

/// ждать подтверждения запирания не дольше: потом сон всё равно отпускается
const WAIT: Duration = Duration::from_secs(3);

fn inhibit(c: &Connection) -> Option<zbus::zvariant::OwnedFd> {
    let p = Proxy::new(c, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager").ok()?;
    let m = p.call_method("Inhibit", &("sleep", "yami", crate::i18n::tr("запереть экран перед сном"), "delay")).ok()?;
    m.body().deserialize::<zbus::zvariant::OwnedFd>().ok()
}

fn logind_owner(c: &Connection) -> Option<String> {
    let p = Proxy::new(c, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus").ok()?;
    let m = p.call_method("GetNameOwner", &("org.freedesktop.login1",)).ok()?;
    m.body().deserialize::<String>().ok().filter(|s| s.starts_with(':'))
}

fn from_logind(c: &Connection, owner: &mut Option<String>, msg_sender: Option<&str>) -> bool {
    let Some(s) = msg_sender.filter(|s| s.starts_with(':')) else { return false };
    if owner.as_deref() == Some(s) {
        return true;
    }
    *owner = logind_owner(c);
    owner.as_deref() == Some(s)
}

/// нить сна; возвращает, куда главная сообщит «заперто» (или «запирать не нужно»)
pub fn spawn(tx: Sender<Msg>) -> mpsc::Sender<()> {
    let (ack_tx, ack_rx) = mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("sleep".into())
        .spawn(move || {
            let Some(c) = crate::net::system() else { return };
            let mut owner = logind_owner(&c);
            if owner.is_none() {
                return;
            }
            // слушаем только настоящий logind на системной шине: чужой локальный процесс не подделает сон
            let rule = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender("org.freedesktop.login1")
                .and_then(|b| b.path("/org/freedesktop/login1"))
                .and_then(|b| b.interface("org.freedesktop.login1.Manager"))
                .and_then(|b| b.member("PrepareForSleep"))
                .map(|b| b.build());
            let Ok(rule) = rule else { return };
            let Ok(it) = MessageIterator::for_match_rule(rule, &c, Some(8)) else { return };
            let mut fd = inhibit(&c);
            if fd.is_none() {
                return;
            }
            for m in it {
                let Ok(m) = m else { continue };
                if !from_logind(&c, &mut owner, m.header().sender().map(|s| s.as_str())) {
                    continue;
                }
                let Ok(start) = m.body().deserialize::<bool>() else { continue };
                if start {
                    // подтверждения прошлых раз — мимо
                    while ack_rx.try_recv().is_ok() {}
                    if tx.send(Msg::PrepareSleep).is_err() {
                        return;
                    }
                    let _ = ack_rx.recv_timeout(WAIT);
                    // отпустить: logind продолжит засыпание
                    fd = None;
                } else if fd.is_none() {
                    fd = inhibit(&c);
                }
            }
            drop(fd);
        })
        .ok();
    ack_tx
}

impl App {
    /// система засыпает: запереть экран (если так настроено); уже заперт — сразу отпустить сон
    pub fn prepare_sleep(&mut self) {
        log_info!("going to sleep");
        if !self.st.set.lock_sleep || self.st.locked {
            self.sleep_locked();
            return;
        }
        self.lock_now();
        // запереть не вышло (другой экран блокировки уже держит сессию) — сну не мешать
        if !self.st.locked {
            self.sleep_locked();
        }
    }

    /// экран заперт (niri подтвердил) или запирания не будет: нить сна отпускает блокировку
    pub fn sleep_locked(&mut self) {
        if let Some(a) = &self.sleep_ack {
            let _ = a.send(());
        }
    }

    // ── «не засыпать» (caffeine, #52) ───────────────────────────────────────

    fn caffeine_mark() -> std::path::PathBuf {
        crate::config::state_dir().join("caffeine")
    }

    /// восстановить состояние caffeine после перезапуска шелла
    pub fn caffeine_init(&mut self) {
        if Self::caffeine_mark().exists() {
            self.caffeine_set(true, None);
        }
    }

    pub fn caffeine_set(&mut self, on: bool, mins: Option<u32>) {
        self.st.caffeine = on;
        self.st.caffeine_until = if on { mins.map(|m| std::time::Instant::now() + Duration::from_secs(m as u64 * 60)) } else { None };
        self.st.caffeine_gen = self.st.caffeine_gen.wrapping_add(1);
        let gen = self.st.caffeine_gen;
        let mark = Self::caffeine_mark();
        if on {
            let _ = yami_px::paths::write_atomic(&mark, "1\n");
            let tx = self.tx.clone();
            std::thread::Builder::new()
                .name("caffeine".into())
                .spawn(move || {
                    let fd = crate::net::system().and_then(|c| {
                        let p = Proxy::new(&c, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager").ok()?;
                        let m = p.call_method("Inhibit", &("idle:sleep", "yami", "caffeine", "block")).ok()?;
                        m.body().deserialize::<zbus::zvariant::OwnedFd>().ok()
                    });
                    let _ = tx.send(Msg::CaffeineFd(gen, fd));
                })
                .ok();
        } else {
            let _ = std::fs::remove_file(mark);
            self.caffeine_fd = None;
        }
        self.setup_idle();
        self.dirty(&crate::app::SKind::Bar);
        self.dirty(&crate::app::SKind::Popup);
    }

    pub fn on_caffeine_fd(&mut self, gen: u64, fd: Option<zbus::zvariant::OwnedFd>) {
        if self.st.caffeine && self.st.caffeine_gen == gen {
            self.caffeine_fd = fd;
        }
    }

    pub fn caffeine_toggle(&mut self) {
        self.caffeine_set(!self.st.caffeine, None);
    }

    /// ПКМ по модулю caffeine: цикл выкл → 30 мин → 60 мин → без таймера → выкл
    pub fn caffeine_cycle(&mut self) {
        if !self.st.caffeine {
            self.caffeine_set(true, Some(30));
        } else if let Some(u) = self.st.caffeine_until {
            let left = u.saturating_duration_since(std::time::Instant::now()).as_secs();
            if left <= 35 * 60 {
                self.caffeine_set(true, Some(60));
            } else {
                self.caffeine_set(true, None);
            }
        } else {
            self.caffeine_set(false, None);
        }
    }

    /// проверка истечения таймера caffeine (раз в секунду из tick.rs)
    pub fn caffeine_tick(&mut self) {
        if self.st.caffeine && self.st.caffeine_until.is_some_and(|u| std::time::Instant::now() >= u) {
            self.caffeine_set(false, None);
        }
    }
}
