// Настройки скриншотов: файл ~/.config/yami/shot.json принадлежит yami-shot, вкладка шелла правит его же.
// До 2.8 они лежали в настройках шелла: при первой загрузке переезжают оттуда.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// пункты панели оверлея: ключ, значок, имя (те же, что в yami-shot: panel.rs)
pub const ITEMS: [(&str, &str, &str); 17] = [
    ("pen", "pen", "перо"),
    ("rect", "rect", "рамка"),
    ("arrow", "arrow", "стрелка"),
    ("marker", "marker", "маркер"),
    ("mosaic", "mosaic", "мозаика"),
    ("count", "count", "номерок"),
    ("pick", "drop", "пипетка"),
    ("colors", "tile", "цвета"),
    ("sizes", "dots", "толщина"),
    ("undo", "left", "шаг назад"),
    ("ocr", "text", "чтение текста"),
    ("qr", "qr", "QR-код"),
    ("copy", "copy", "в буфер"),
    ("save", "download", "сохранить"),
    ("saveas", "folder", "сохранить как"),
    ("record", "rec", "запись"),
    ("close", "close", "закрыть"),
];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct ShotCfg {
    pub dir: String,
    pub copy: bool,
    pub save: bool,
    pub loupe: bool,
    pub notify: bool,
    pub delay: u32,
    pub confirm: String,
    pub prefix: String,
    /// чего нет на панели оверлея (ITEMS) и свои быстрые цвета, #rrggbb по местам
    pub hide: Vec<String>,
    pub colors: Vec<String>,
    // запись экрана: те же поля, что в yami-shot (cfg.rs), смысл — там
    pub rec_format: String,
    pub rec_fps: u32,
    pub gif_fps: u32,
    pub rec_quality: String,
    pub rec_sound: String,
    pub rec_cursor: bool,
    pub rec_count: u32,
    pub rec_now: bool,
    pub rec_frame: bool,
    pub rec_encoder: String,
    pub rec_limit: u32,
    pub gif_width: u32,
    pub gif_dither: String,
    pub rec_dir: String,
    /// когда файл прочитан: yami-shot правит его и сам (кнопка таймера), шелл перечитывает перед правкой
    #[serde(skip)]
    mtime: Option<std::time::SystemTime>,
}

impl Default for ShotCfg {
    fn default() -> ShotCfg {
        ShotCfg { dir: String::new(), copy: true, save: true, loupe: true, notify: true, delay: 3, confirm: "space".into(), prefix: "yami".into(), hide: vec![], colors: vec![], rec_format: "mp4".into(), rec_fps: 30, gif_fps: 15, rec_quality: "normal".into(), rec_sound: "off".into(), rec_cursor: true, rec_count: 3, rec_now: false, rec_frame: true, rec_encoder: "auto".into(), rec_limit: 0, gif_width: 800, gif_dither: "pixel".into(), rec_dir: String::new(), mtime: None }
    }
}

fn path() -> PathBuf {
    crate::config::config_dir().join("yami/shot.json")
}

fn mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

impl ShotCfg {
    pub fn load() -> ShotCfg {
        // файл есть — он главный: негодный ключ берётся по умолчанию, остальное остаётся, файл не переписывается
        if let Ok(t) = std::fs::read_to_string(path()) {
            let mut c: ShotCfg = yami_px::paths::lenient_json(&t);
            c.mtime = mtime();
            return c;
        }
        let old: Value = crate::config::layered_json_from(&crate::config::settings_path(), &crate::config::conf_dir())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let d = ShotCfg::default();
        let b = |k: &str, v: bool| old.get(k).and_then(Value::as_bool).unwrap_or(v);
        let mut c = ShotCfg {
            dir: old.get("shotDir").and_then(Value::as_str).unwrap_or("").into(),
            copy: b("shotCopy", d.copy),
            save: b("shotSave", d.save),
            loupe: b("shotLoupe", d.loupe),
            notify: b("shotNotify", d.notify),
            delay: old.get("shotDelay").and_then(Value::as_u64).map_or(d.delay, |v| v as u32),
            confirm: if old.get("shotConfirm").and_then(Value::as_str) == Some("instant") { "instant".into() } else { d.confirm.clone() },
            ..d
        };
        c.save();
        c
    }

    /// файл изменился с прошлого чтения (yami-shot, руками): прочитать заново; true — изменился
    pub fn fresh(&mut self) -> bool {
        if mtime() == self.mtime {
            return false;
        }
        *self = ShotCfg::load();
        true
    }

    pub fn save(&mut self) {
        let _ = crate::config::write_atomic(&path(), &(serde_json::to_string_pretty(self).unwrap_or_default() + "\n"));
        self.mtime = mtime();
    }

    /// куда лягут записи: для подсказки в поле
    pub fn rec_folder(&self) -> PathBuf {
        let d = self.rec_dir.trim();
        if d.is_empty() {
            yami_px::paths::xdg_dir("VIDEOS").unwrap_or_else(|| crate::config::home().join("Videos")).join("Recordings")
        } else {
            yami_px::paths::expand(d)
        }
    }

    /// куда лягут снимки: для подсказки в поле
    pub fn folder(&self) -> PathBuf {
        let d = self.dir.trim();
        if d.is_empty() {
            yami_px::paths::pictures().join("Screenshots")
        } else {
            yami_px::paths::expand(d)
        }
    }
}

impl crate::app::App {
    /// пункт панели скриншотов: есть — убрать, нет — вернуть
    pub fn shot_item_toggle(&mut self, key: &str) {
        let c = &mut self.st.shot_cfg;
        c.fresh();
        match c.hide.iter().position(|h| h == key) {
            Some(i) => drop(c.hide.remove(i)),
            None => c.hide.push(key.into()),
        }
        c.save();
        self.dirty(&crate::app::SKind::Modal);
    }
}
