// Настройки музыки (ключ `music` в yami-shell.json): визуализатор, обложка, модуль бара, всплывашка по
// наведению, текст песни. Здесь же — их значения по кругу, пределы и применение на лету.

use crate::app::{App, SKind};
use serde::{Deserialize, Serialize};

pub type List = &'static [(&'static str, &'static str)];

pub const BAR_TEXT: List = &[("title", "название"), ("lyrics", "строка песни"), ("none", "без надписи")];
pub const HOVER: List = &[("card", "карточка"), ("cover", "большая обложка"), ("viz", "визуализатор")];
pub const SEEK: List = &[("wave", "волна"), ("line", "линия"), ("dots", "клетки")];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Music {
    /// откуда цвета визуализатора: cover | theme | hue | mono
    pub color: String,
    /// клетка визуализатора, px
    pub cell: i32,
    pub gain: f32,
    /// плавность 0..1
    pub smooth: f32,
    /// кадров в секунду: 30 | 60
    pub fps: i32,
    pub peaks: bool,
    pub reflect: bool,
    /// вспышки на удар баса и искры
    pub beat: bool,
    pub sparks: bool,
    /// обложка: sharp | vinyl | disc | cubes
    pub cover: String,
    /// окна музыки в цветах обложки, свет от неё
    pub tint: bool,
    pub glow: bool,
    /// полоса позиции: wave | line | dots
    pub seek: String,
    pub bar_cover: bool,
    pub bar_width: i32,
    /// title | lyrics | none
    pub bar_text: String,
    pub bar_scroll: bool,
    pub bar_seek: bool,
    /// всплывашка по наведению на модуль бара
    pub hover: bool,
    pub hover_ms: i32,
    /// card | cover | viz
    pub hover_view: String,
    pub hover_lyrics: bool,
    /// шрифт текста песен: пусто — как у шелла
    pub lyr_font: String,
    pub lyr_size: i32,
    pub lyr_align: String,
    /// sweep | type | beat | line
    pub lyr_anim: String,
    /// bright | accent | text
    pub lyr_color: String,
    /// текст раньше (+) или позже (−) звука, мс
    pub lyr_shift: i32,
    /// насколько похожим должен быть найденный трек: strict | normal | loose
    pub lyr_match: String,
}

impl Default for Music {
    fn default() -> Self {
        Music {
            color: "cover".into(),
            cell: 2,
            gain: 1.0,
            smooth: 0.5,
            fps: 60,
            peaks: true,
            reflect: true,
            beat: true,
            sparks: true,
            cover: "sharp".into(),
            tint: true,
            glow: true,
            seek: "wave".into(),
            bar_cover: true,
            bar_width: 220,
            bar_text: "title".into(),
            bar_scroll: true,
            bar_seek: true,
            hover: true,
            hover_ms: 200,
            hover_view: "card".into(),
            hover_lyrics: true,
            lyr_font: String::new(),
            lyr_size: 16,
            lyr_align: "left".into(),
            lyr_anim: "sweep".into(),
            lyr_color: "bright".into(),
            lyr_shift: 0,
            lyr_match: "normal".into(),
        }
    }
}

/// ползунки: ключ, от, до, делений
pub const RANGES: &[(&str, f32, f32, i32)] = &[("mus_gain", 0.4, 2.0, 16), ("mus_smooth", 0.0, 1.0, 10), ("mus_hover_ms", 0.0, 1000.0, 20)];

impl Music {
    /// поле-выбор и его значения
    fn choice(&mut self, k: &str) -> Option<(&mut String, List)> {
        Some(match k {
            "mus_color" => (&mut self.color, crate::viz::COLORS),
            "mus_cover" => (&mut self.cover, crate::cover::STYLES),
            "mus_seek" => (&mut self.seek, SEEK),
            "mus_bar_text" => (&mut self.bar_text, BAR_TEXT),
            "mus_hover_view" => (&mut self.hover_view, HOVER),
            "mus_lyr_align" => (&mut self.lyr_align, crate::songtext::ALIGNS),
            "mus_lyr_anim" => (&mut self.lyr_anim, crate::songtext::ANIMS),
            "mus_lyr_color" => (&mut self.lyr_color, crate::songtext::COLORS),
            "mus_lyr_match" => (&mut self.lyr_match, crate::lyrfind::MATCH),
            _ => return None,
        })
    }

    /// следующее значение по кругу; false — ключ не наш
    pub fn cycle(&mut self, k: &str) -> bool {
        match k {
            "mus_fps" => self.fps = if self.fps <= 30 { 60 } else { 30 },
            "mus_lyr_size" => {
                let l = crate::songtext::SIZES;
                self.lyr_size = l[(l.iter().position(|s| *s == self.lyr_size).unwrap_or(0) + 1) % l.len()];
            }
            _ => {
                let Some((v, l)) = self.choice(k) else { return false };
                *v = crate::settings::cycle(l, v).into();
            }
        }
        true
    }

    /// поставить значение плиткой
    pub fn pick(&mut self, k: &str, to: &str) -> bool {
        let Some((v, l)) = self.choice(k) else { return false };
        if l.iter().any(|x| x.0 == to) {
            *v = to.into();
        }
        true
    }

    pub fn toggle(&mut self, k: &str) -> bool {
        let v = match k {
            "mus_peaks" => &mut self.peaks,
            "mus_reflect" => &mut self.reflect,
            "mus_beat" => &mut self.beat,
            "mus_sparks" => &mut self.sparks,
            "mus_tint" => &mut self.tint,
            "mus_glow" => &mut self.glow,
            "mus_bar_cover" => &mut self.bar_cover,
            "mus_bar_scroll" => &mut self.bar_scroll,
            "mus_bar_seek" => &mut self.bar_seek,
            "mus_hover" => &mut self.hover,
            "mus_hover_lyrics" => &mut self.hover_lyrics,
            _ => return false,
        };
        *v = !*v;
        true
    }

    pub fn get(&self, k: &str) -> f32 {
        match k {
            "mus_gain" => self.gain,
            "mus_smooth" => self.smooth,
            "mus_hover_ms" => self.hover_ms as f32,
            _ => 0.0,
        }
    }

    pub fn put(&mut self, k: &str, v: f32) {
        match k {
            "mus_gain" => self.gain = (v * 10.0).round() / 10.0,
            "mus_smooth" => self.smooth = (v * 10.0).round() / 10.0,
            "mus_hover_ms" => self.hover_ms = (v / 50.0).round() as i32 * 50,
            _ => {}
        }
    }

    pub fn sanitize(&mut self) {
        let base = Music::default();
        for (k, was) in [
            ("mus_color", &base.color),
            ("mus_cover", &base.cover),
            ("mus_seek", &base.seek),
            ("mus_bar_text", &base.bar_text),
            ("mus_hover_view", &base.hover_view),
            ("mus_lyr_align", &base.lyr_align),
            ("mus_lyr_anim", &base.lyr_anim),
            ("mus_lyr_color", &base.lyr_color),
            ("mus_lyr_match", &base.lyr_match),
        ] {
            if let Some((v, l)) = self.choice(k) {
                if !l.iter().any(|x| x.0 == v) {
                    v.clone_from(was);
                }
            }
        }
        let num = |v: f32, lo: f32, hi: f32, was: f32| if v.is_finite() { v.clamp(lo, hi) } else { was };
        self.gain = num(self.gain, 0.4, 2.0, base.gain);
        self.smooth = num(self.smooth, 0.0, 1.0, base.smooth);
        self.fps = if self.fps <= 30 { 30 } else { 60 };
        self.hover_ms = self.hover_ms.clamp(0, 1000);
        if !crate::songtext::SIZES.contains(&self.lyr_size) {
            self.lyr_size = base.lyr_size;
        }
    }
}

impl App {
    /// настройка музыки поменялась (панель, файл): подхватить на ходу, без пересборки темы
    pub fn music_changed(&mut self) {
        self.music_tune();
        self.lyrics_want();
        self.viz_sync();
        self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Popup | SKind::Modal | SKind::Widget(_)));
    }

    pub fn music_tune(&self) {
        let (s, m) = (&self.st.set, &self.st.set.music);
        crate::spectrum::tune(if s.lite { 30 } else { m.fps }, m.gain, m.smooth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_edits_come_back_in_range() {
        let mut m: Music = serde_json::from_str(r#"{"color":"zzz","gain":99,"fps":144,"lyrSize":17,"hoverMs":-5,"seek":"line"}"#).unwrap();
        m.sanitize();
        assert_eq!((m.color.as_str(), m.gain, m.fps, m.lyr_size, m.hover_ms, m.seek.as_str()), ("cover", 2.0, 60, 16, 0, "line"));
        let mut d = Music::default();
        d.sanitize();
        assert_eq!(d, Music::default());
    }

    #[test]
    fn every_choice_goes_round() {
        for k in ["mus_color", "mus_cover", "mus_seek", "mus_bar_text", "mus_hover_view", "mus_lyr_align", "mus_lyr_anim", "mus_lyr_color", "mus_lyr_match", "mus_fps", "mus_lyr_size"] {
            let mut m = Music::default();
            assert!(m.cycle(k), "{k}");
            assert_ne!(m, Music::default(), "{k}");
            for _ in 0..30 {
                m.cycle(k);
                if m == Music::default() {
                    break;
                }
            }
            assert_eq!(m, Music::default(), "{k}");
        }
        assert!(!Music::default().cycle("mus_nope") && !Music::default().toggle("peaks"));
    }
}
