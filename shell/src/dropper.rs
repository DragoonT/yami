// Пипетка: цвет точки экрана — в буфер обмена. Прицел показывает композитор: niri умеет сам, под Hyprland и sway —
// hyprpicker, а без него slurp и grim.

use crate::app::{App, Msg};
use crate::dbus::Incoming;
use crate::gfx::Img;
use std::process::Command;

fn pick() -> Result<Option<[u8; 3]>, String> {
    if crate::comp::niri() {
        // ответ приходит, когда человек щёлкнул: ждём его, а не связь
        let v = crate::niri::ask(&serde_json::json!("PickColor"), 120).ok_or("niri")?;
        let c = &v["Ok"]["PickedColor"]["rgb"];
        let ch = |i: usize| c[i].as_f64().map(|x| (x * 255.0).round().clamp(0.0, 255.0) as u8);
        return Ok(ch(0).zip(ch(1)).zip(ch(2)).map(|((r, g), b)| [r, g, b]));
    }
    if crate::proc::have("hyprpicker") {
        let o = Command::new("hyprpicker").args(["-n", "-f", "hex"]).output().map_err(|e| e.to_string())?;
        let v = crate::theme::parse_hex(String::from_utf8_lossy(&o.stdout).trim());
        return Ok(v.map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8]));
    }
    if crate::proc::have("slurp") && crate::proc::have("grim") {
        let o = Command::new("slurp").arg("-p").output().map_err(|e| e.to_string())?;
        let at = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !o.status.success() || at.is_empty() {
            return Ok(None);
        }
        let o = Command::new("grim").args(["-g", &at, "-t", "ppm", "-"]).output().map_err(|e| e.to_string())?;
        return Ok(o.stdout.last_chunk::<3>().copied());
    }
    Err(crate::i18n::tr("нужен hyprpicker или grim и slurp").to_string())
}

impl App {
    pub fn dropper(&mut self) {
        self.close_popup();
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("dropper".into()).spawn(move || {
            // панель, из которой позвали, успевает исчезнуть
            std::thread::sleep(std::time::Duration::from_millis(150));
            let r = pick();
            if let Ok(Some([r, g, b])) = r {
                crate::launcher::wl_copy(format!("#{r:02x}{g:02x}{b:02x}").into_bytes(), "text/plain;charset=utf-8");
            }
            let _ = tx.send(Msg::Picked(r));
        });
    }

    pub fn dropped(&mut self, r: Result<Option<[u8; 3]>, String>) {
        match r {
            Ok(None) => {}
            Ok(Some([r, g, b])) => {
                let c = u32::from_be_bytes([255, r, g, b]);
                let image = Some(Img { w: 32, h: 32, px: vec![c; 32 * 32] });
                self.on_notif(Incoming { id: 9_390_000, app: "yami".into(), icon: String::new(), summary: format!("#{r:02x}{g:02x}{b:02x}"), body: crate::i18n::tr("цвет скопирован").into(), actions: vec![], urgency: 0, image, timeout: 4000 });
            }
            Err(e) => self.toast_note("пипетка не открылась", &e),
        }
    }
}
