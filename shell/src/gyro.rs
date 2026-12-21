// Автоповорот экрана для ноутбуков-трансформеров (#64): слушает iio-sensor-proxy
// (net.hadess.SensorProxy) по общей системной шине D-Bus и поворачивает встроенный экран
// (eDP/DSI/LVDS) на лету через IPC композитора (niri, Hyprland, sway). Без датчика или при
// выключенной настройке `autoRotate` не тратит ни нитей, ни пробуждений.

use crate::app::{App, Msg};
use crate::comp::Comp;
use calloop::channel::Sender;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use zbus::zvariant::OwnedValue;

const DEST: &str = "net.hadess.SensorProxy";
const PATH: &str = "/net/hadess/SensorProxy";
const IFACE: &str = "net.hadess.SensorProxy";
const PROPS: &str = "org.freedesktop.DBus.Properties";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ev {
    Available(bool),
    Orient(String),
}

/// ориентация iio-sensor-proxy → поворот композитора (niri/sway) и индекс Hyprland (0..3)
pub fn map_orientation(orient: &str) -> Option<(&'static str, u8)> {
    match orient.trim() {
        "normal" => Some(("normal", 0)),
        "left-up" => Some(("90", 1)),
        "bottom-up" => Some(("180", 2)),
        "right-up" => Some(("270", 3)),
        _ => None,
    }
}

/// встроенный экран ноутбука (eDP/DSI/LVDS); внешние мониторы не поворачиваем
pub fn pick_internal_output(outs: &[(String, bool)]) -> Option<String> {
    let is_builtin = |n: &str| {
        let low = n.to_ascii_lowercase();
        low.starts_with("edp") || low.starts_with("dsi") || low.starts_with("lvds")
    };
    outs.iter().find(|(n, on)| *on && is_builtin(n)).map(|(n, _)| n.clone())
}

/// применить поворот к встроенному экрану через IPC композитора, не переписывая outputs.kdl
pub fn apply_transform(output: &str, orient: &str) -> bool {
    let Some((name_t, hypr_t)) = map_orientation(orient) else { return false };
    if output.is_empty() || output.contains(['\n', '\r', '\0', ',']) {
        return false;
    }
    match crate::comp::running() {
        Comp::Niri => Command::new("niri")
            .args(["msg", "output", output, "transform", name_t])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success()),
        Comp::Hyprland => {
            // сохраняем текущие разрешение/частоту/позицию/масштаб из hyprctl monitors -j
            let rule = hypr_monitor_rule(output, hypr_t)
                .unwrap_or_else(|| format!("{output},preferred,auto,auto,transform,{hypr_t}"));
            Command::new("hyprctl")
                .args(["keyword", "monitor", &rule])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        }
        Comp::Sway => Command::new("swaymsg")
            .args(["output", output, "transform", name_t])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success()),
        _ => false,
    }
}

fn hypr_monitor_rule(output: &str, transform: u8) -> Option<String> {
    let out = Command::new("hyprctl").args(["monitors", "-j"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let list: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).ok()?;
    let m = list.iter().find(|m| m["name"].as_str() == Some(output))?;
    let w = m["width"].as_i64()?;
    let h = m["height"].as_i64()?;
    let hz = m["refreshRate"].as_f64().unwrap_or(60.0);
    let x = m["x"].as_i64().unwrap_or(0);
    let y = m["y"].as_i64().unwrap_or(0);
    let scale = m["scale"].as_f64().unwrap_or(1.0);
    Some(format!("{output},{w}x{h}@{hz:.2},{x}x{y},{scale:.2},transform,{transform}"))
}

/// есть ли у системы iio-sensor-proxy с акселерометром (короткая проверка в фоне)
pub fn probe(tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let ok = has_accel().unwrap_or(false);
        let _ = tx.send(Msg::Gyro(Ev::Available(ok)));
    });
}

fn has_accel() -> Option<bool> {
    let c = crate::net::system()?;
    let v: OwnedValue = c.call_method(Some(DEST), PATH, Some(PROPS), "Get", &(IFACE, "HasAccelerometer")).ok()?.body().deserialize().ok()?;
    bool::try_from(v).ok()
}

static WANTED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static CLAIMED: AtomicBool = AtomicBool::new(false);

fn claim_and_read(c: &zbus::blocking::Connection, tx: &Sender<Msg>) -> bool {
    if c.call_method(Some(DEST), PATH, Some(IFACE), "ClaimAccelerometer", &()).is_err() {
        return false;
    }
    CLAIMED.store(true, Ordering::SeqCst);
    if let Ok(m) = c.call_method(Some(DEST), PATH, Some(PROPS), "Get", &(IFACE, "AccelerometerOrientation")) {
        if let Ok(v) = m.body().deserialize::<OwnedValue>() {
            if let Ok(s) = String::try_from(v) {
                let _ = tx.send(Msg::Gyro(Ev::Orient(s)));
            }
        }
    }
    true
}

/// запустить единую подписку на датчик ориентации без накопления нитей и D-Bus match rules
pub fn spawn(tx: Sender<Msg>, _cancel: Arc<AtomicBool>) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        // нить и MatchRule уже активны: просто снова забираем датчик
        std::thread::spawn(move || {
            if let Some(c) = crate::net::system() {
                let _ = claim_and_read(&c, &tx);
            }
        });
        return;
    }
    let _ = std::thread::Builder::new().name("gyro".into()).spawn(move || {
        let Some(c) = crate::net::system() else {
            let _ = tx.send(Msg::Gyro(Ev::Available(false)));
            RUNNING.store(false, Ordering::SeqCst);
            return;
        };
        if !has_accel().unwrap_or(false) {
            let _ = tx.send(Msg::Gyro(Ev::Available(false)));
            RUNNING.store(false, Ordering::SeqCst);
            return;
        }
        let _ = tx.send(Msg::Gyro(Ev::Available(true)));
        if WANTED.load(Ordering::SeqCst) && !claim_and_read(&c, &tx) {
            RUNNING.store(false, Ordering::SeqCst);
            return;
        }
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(PROPS)
            .ok()
            .and_then(|b| b.member("PropertiesChanged").ok())
            .and_then(|b| b.path(PATH).ok())
            .map(|b| b.build());
        if let Some(rule) = rule {
            if let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, &c, Some(16)) {
                for msg in iter {
                    let Ok(msg) = msg else { continue };
                    if !WANTED.load(Ordering::SeqCst) {
                        continue;
                    }
                    let Ok((iface, changed, _)): Result<(String, HashMap<String, OwnedValue>, Vec<String>), _> = msg.body().deserialize() else { continue };
                    if iface != IFACE {
                        continue;
                    }
                    if let Some(v) = changed.get("AccelerometerOrientation") {
                        if let Ok(s) = String::try_from(v.clone()) {
                            let _ = tx.send(Msg::Gyro(Ev::Orient(s)));
                        }
                    }
                }
            }
        }
        if CLAIMED.swap(false, Ordering::SeqCst) {
            let _ = c.call_method(Some(DEST), PATH, Some(IFACE), "ReleaseAccelerometer", &());
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

impl App {
    /// синхронизировать подписку на акселерометр с настройкой `auto_rotate`
    pub fn sync_gyro(&mut self) {
        if self.st.set.auto_rotate {
            WANTED.store(true, Ordering::SeqCst);
            if self.gyro_cancel.is_none() {
                let c = Arc::new(AtomicBool::new(false));
                self.gyro_cancel = Some(c.clone());
                spawn(self.tx.clone(), c);
            }
        } else if let Some(c) = self.gyro_cancel.take() {
            WANTED.store(false, Ordering::SeqCst);
            c.store(true, Ordering::Relaxed);
            if CLAIMED.swap(false, Ordering::SeqCst) {
                std::thread::spawn(|| {
                    if let Some(conn) = crate::net::system() {
                        let _ = conn.call_method(Some(DEST), PATH, Some(IFACE), "ReleaseAccelerometer", &());
                    }
                });
            }
        }
    }

    pub fn on_gyro(&mut self, ev: Ev) {
        match ev {
            Ev::Available(ok) => {
                self.st.gyro_ok = ok;
                self.dirty(&crate::app::SKind::Modal);
            }
            Ev::Orient(o) => {
                if !self.st.set.auto_rotate {
                    return;
                }
                if self.st.locked {
                    self.gyro_pending = Some(o);
                    return;
                }
                if self.st.gyro_orient == o {
                    return;
                }
                self.st.gyro_orient = o.clone();
                let outs: Vec<(String, bool)> = if !self.st.disp.outs.is_empty() {
                    self.st.disp.outs.iter().map(|d| (d.name.clone(), d.live)).collect()
                } else {
                    self.outputs
                        .outputs()
                        .filter_map(|out| self.outputs.info(&out).and_then(|i| i.name.map(|n| (n, true))))
                        .collect()
                };
                if let Some(target) = pick_internal_output(&outs) {
                    static APPLY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
                    static APPLY_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                    let gen = APPLY_GEN.fetch_add(1, Ordering::SeqCst) + 1;
                    std::thread::spawn(move || {
                        let _g = APPLY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                        if APPLY_GEN.load(Ordering::SeqCst) == gen {
                            let _ = apply_transform(&target, &o);
                        }
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_sensor_orientations_to_compositor_transforms() {
        assert_eq!(map_orientation("normal"), Some(("normal", 0)));
        assert_eq!(map_orientation("left-up"), Some(("90", 1)));
        assert_eq!(map_orientation("bottom-up"), Some(("180", 2)));
        assert_eq!(map_orientation("right-up"), Some(("270", 3)));
        assert_eq!(map_orientation("undefined"), None);
    }

    #[test]
    fn picks_only_builtin_panel() {
        let outs = vec![("DP-1".into(), true), ("eDP-1".into(), true), ("HDMI-A-1".into(), true)];
        assert_eq!(pick_internal_output(&outs).as_deref(), Some("eDP-1"));
        let ext = vec![("DP-1".into(), false), ("HDMI-A-1".into(), true)];
        assert_eq!(pick_internal_output(&ext), None);
    }
}
