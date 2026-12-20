// Определение возможностей железа машины по sysfs/procfs (без тяжёлых вызовов и опросов):
// Wi-Fi, Bluetooth, батарея, встроенная подсветка, сканер отпечатков, акселерометр (автоповорот),
// тачпад и power-profiles-daemon. На чистой установке (`yami-shell config hw-auto` и первый запуск)
// шелл не показывает в баре, центре управления и настройках лишние модули отсутствующего железа,
// но пользователь в любой момент может включить любой из них сам (в «настройки → бар», через поиск
// в настройках или кнопку «все разделы»).

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hw {
    pub wifi: bool,
    pub bt: bool,
    pub battery: bool,
    pub backlight: bool,
    pub fingerprint: bool,
    pub gyro: bool,
    pub touchpad: bool,
    pub power_profiles: bool,
}

impl Hw {
    /// быстрый опрос по sysfs/procfs (~1 мс, без сети и без блокирующих вызовов D-Bus)
    pub fn probe() -> Self {
        Self {
            wifi: has_wifi(),
            bt: has_bt(),
            battery: has_battery(),
            backlight: has_backlight(),
            fingerprint: has_fprintd_binary() && has_fprintd_device_fast(),
            gyro: has_gyro(),
            touchpad: has_touchpad(),
            power_profiles: has_power_profiles(),
        }
    }

    /// быстрый опрос без D-Bus (для UI-нити при открытии настроек: сканер уточняет фоновая нить fprintd)
    pub fn probe_fast() -> Self {
        Self {
            wifi: has_wifi(),
            bt: has_bt(),
            battery: has_battery(),
            backlight: has_backlight(),
            fingerprint: has_fprintd_binary(),
            gyro: has_gyro(),
            touchpad: has_touchpad(),
            power_profiles: has_power_profiles(),
        }
    }

    /// всё на месте (для детерминированных офлайн-снимков `shot`)
    pub fn all() -> Self {
        Self { wifi: true, bt: true, battery: true, backlight: true, fingerprint: true, gyro: true, touchpad: true, power_profiles: true }
    }
}

/// есть ли беспроводной сетевой адаптер в ядре
pub fn has_wifi() -> bool {
    if std::fs::read_dir("/sys/class/ieee80211").is_ok_and(|mut d| d.next().is_some()) {
        return true;
    }
    std::fs::read_dir("/sys/class/net").is_ok_and(|d| {
        d.flatten().any(|e| {
            let p = e.path();
            p.join("wireless").is_dir() || p.join("phy80211").exists()
        })
    })
}

/// есть ли адаптер Bluetooth (hci*)
pub fn has_bt() -> bool {
    std::fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut d| d.next().is_some())
}

/// есть ли настоящая батарея устройства (не мышка/наушники со scope=Device)
pub fn has_battery() -> bool {
    let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") else { return false };
    for e in rd.flatten() {
        let p = e.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default();
        if read("type").trim() == "Battery" && read("scope").trim() != "Device" {
            return true;
        }
    }
    false
}

/// есть ли встроенная подсветка экрана
pub fn has_backlight() -> bool {
    std::fs::read_dir("/sys/class/backlight").is_ok_and(|mut d| d.next().is_some())
}

/// установлен ли fprintd в системе
pub fn has_fprintd_binary() -> bool {
    crate::proc::have("fprintd-list")
        || Path::new("/usr/lib/fprintd").is_file()
        || Path::new("/usr/libexec/fprintd").is_file()
        || Path::new("/usr/lib/fprintd/fprintd").is_file()
}

/// проверка наличия реального сканера через системный D-Bus (для CLI `config hw-auto`)
fn has_fprintd_device_fast() -> bool {
    let Some(c) = crate::net::system() else { return false };
    let Ok(m) = zbus::blocking::Proxy::new(&c, "net.reactivated.Fprint", "/net/reactivated/Fprint/Manager", "net.reactivated.Fprint.Manager") else {
        return false;
    };
    m.call_method("GetDefaultDevice", &()).is_ok()
}

/// есть ли акселерометр IIO (планшет / трансформер)
pub fn has_gyro() -> bool {
    let Ok(rd) = std::fs::read_dir("/sys/bus/iio/devices") else { return false };
    rd.flatten().any(|e| {
        let p = e.path();
        p.join("in_accel_x_raw").is_file() || p.join("in_accel_x_input").is_file()
    })
}

/// есть ли тачпад среди устройств ввода (/proc/bus/input/devices)
pub fn has_touchpad() -> bool {
    let Ok(t) = std::fs::read_to_string("/proc/bus/input/devices") else { return false };
    parse_input_has_touchpad(&t)
}

fn parse_input_has_touchpad(text: &str) -> bool {
    for block in text.split("\n\n") {
        let mut name = String::new();
        let mut has_mouse = false;
        for line in block.lines() {
            if let Some(rest) = line.strip_prefix("N: Name=") {
                name = rest.trim().trim_matches('"').to_ascii_lowercase();
            } else if let Some(rest) = line.strip_prefix("H: Handlers=") {
                if rest.split_whitespace().any(|w| w.starts_with("mouse")) {
                    has_mouse = true;
                }
            }
        }
        if has_mouse
            && ["touchpad", "trackpad", "synps/2", "synaptics", "bcm5974", "apple internal keyboard / trackpad", "elan0", "elan1", "elan2", "dll0", "msft0001"]
                .iter()
                .any(|k| name.contains(k))
        {
            return true;
        }
    }
    false
}

/// стоит ли power-profiles-daemon или совместимый tuned-ppd
pub fn has_power_profiles() -> bool {
    crate::proc::have("powerprofilesctl")
        || Path::new("/usr/libexec/power-profiles-daemon").is_file()
        || Path::new("/usr/lib/power-profiles-daemon").is_file()
        || crate::proc::have("tuned-ppd")
}

/// убрать лишние/двойные/крайние разделители `sep` после выкидывания модулей бара
pub fn tidy_seps(mods: &mut Vec<String>) {
    let mut out: Vec<String> = Vec::with_capacity(mods.len());
    for m in mods.drain(..) {
        if m == "sep" && (out.is_empty() || out.last().is_some_and(|x| x == "sep")) {
            continue;
        }
        out.push(m);
    }
    while out.last().is_some_and(|x| x == "sep") {
        out.pop();
    }
    *mods = out;
}

/// отфильтровать модули правой зоны бара под реальное железо машины
pub fn filter_bar_right(mut mods: Vec<String>, hw: &Hw, has_ddc: bool) -> Vec<String> {
    mods.retain(|m| match m.as_str() {
        "bat" => hw.battery,
        "bt" => hw.bt,
        "profile" => hw.battery || hw.power_profiles,
        "bright" => hw.backlight || has_ddc,
        _ => true,
    });
    tidy_seps(&mut mods);
    mods
}

/// отфильтровать плитки центра управления под реальное железо, дополнив до 6 полезными общими плитками
pub fn filter_control_tiles(mut tiles: Vec<String>, hw: &Hw) -> Vec<String> {
    tiles.retain(|k| match k.as_str() {
        "wifi" => hw.wifi,
        "bt" => hw.bt,
        "rotate" => hw.gyro,
        _ => true,
    });
    for fallback in ["caffeine", "mute", "settings", "lock"] {
        if tiles.len() >= crate::control::MAX {
            break;
        }
        if !tiles.iter().any(|t| t == fallback) {
            tiles.push(fallback.into());
        }
    }
    tiles
}

/// применить автоподбор под железо к свежесозданным настройкам (только при первом запуске без файла)
pub fn apply_fresh(s: &mut crate::config::Settings, hw: &Hw) {
    let has_ddc = crate::proc::have("ddcutil");
    s.bar_right = filter_bar_right(std::mem::take(&mut s.bar_right), hw, has_ddc);
    s.control_tiles = filter_control_tiles(std::mem::take(&mut s.control_tiles), hw);
    if !hw.fingerprint {
        s.finger_lock = false;
    }
    if !hw.bt {
        s.bt_reconnect = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_without_wireless_or_battery_drops_absent_modules_cleanly() {
        let desktop = Hw { wifi: false, bt: false, battery: false, backlight: false, fingerprint: false, gyro: false, touchpad: false, power_profiles: false };
        let bar = filter_bar_right(
            ["tray", "sep", "net", "kb", "cpu", "ram", "bat", "profile", "sep", "vol", "bright", "sep", "clock", "sep", "control", "settings", "power"]
                .map(String::from)
                .to_vec(),
            &desktop,
            false,
        );
        assert!(!bar.iter().any(|m| matches!(m.as_str(), "bat" | "profile" | "bright" | "bt")));
        assert!(!bar.windows(2).any(|w| w[0] == "sep" && w[1] == "sep"));
        assert_ne!(bar.first().map(String::as_str), Some("sep"));
        assert_ne!(bar.last().map(String::as_str), Some("sep"));

        let tiles = filter_control_tiles(["wifi", "bt", "dnd", "night", "mic", "theme"].map(String::from).to_vec(), &desktop);
        assert_eq!(tiles, vec!["dnd", "night", "mic", "theme", "caffeine", "mute"]);
    }

    #[test]
    fn parses_proc_bus_input_touchpad() {
        let mouse_only = "I: Bus=0003 Vendor=046d\nN: Name=\"Logitech G Pro\"\nH: Handlers=mouse0 event2\n\n";
        assert!(!parse_input_has_touchpad(mouse_only));
        let laptop = "I: Bus=0018 Vendor=06cb\nN: Name=\"SYNA329A:00 06CB:CE17 Touchpad\"\nH: Handlers=mouse1 event7\n\n";
        assert!(parse_input_has_touchpad(laptop));
    }
}
