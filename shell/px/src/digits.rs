// Цифры часов и образцы шрифтов любым установленным шрифтом. Основной шрифт (font.rs) подогнан под вёрстку панелей — сжат
// по ширине, прижат к высоте Tiny5, — и крупному циферблату это портит рисунок. Здесь шрифт рисуется
// как есть: меняется только кегль, чтобы цифры встали в ту же высоту, что у шелла.
//   пиксельный шрифт узнаётся не по имени, а по делу: есть кегль, на котором у цифр нет ни одного
//     полутона. Рисуется он только целыми клетками от этого кегля;
//   растровый (Terminus, Cozette) — своим крупнейшим размером, тоже целыми клетками;
//   остальные — сглаженно, штрихи прижаты к целым пикселям (ft.rs).
// Лицо FreeType своё и закрывается вместе с Digits: перебор сотни шрифтов в списке ничего не оставляет.

use crate::font::Glyph;
use crate::ft::Face;
use std::collections::HashMap;

/// высота цифр в долях кегля шелла — прописная Tiny5
const CAP: f32 = 0.625;
/// кегль, на котором снимаются мерки
const PROBE: f32 = 200.0;

enum Kind {
    /// верх цифр в долях кегля
    Smooth(f32),
    /// свой кегль в пикселях (0 — растровый размер шрифта) и высота цифр в клетках
    Pixel(f32, i32),
}

pub struct Digits {
    face: Face,
    kind: Kind,
    /// знаки по размеру (Digits::size) и букве
    cache: HashMap<(u32, char), Glyph>,
}

impl Digits {
    /// по имени: «Inter», «Inter:style=Bold»; None — такого нет или в нём нет цифр
    pub fn load(name: &str) -> Option<Digits> {
        let (family, style) = name.trim().split_once(":style=").unwrap_or((name.trim(), ""));
        if family.is_empty() {
            return None;
        }
        // «-» и «,» в шаблоне fontconfig — разделители
        let esc = |s: &str| s.chars().flat_map(|c| matches!(c, '-' | ',' | ':' | '\\').then_some('\\').into_iter().chain([c])).collect::<String>();
        let mut pat = format!("{}:charset=30", esc(family));
        if !style.is_empty() {
            pat += &format!(":style={}", esc(style));
        }
        // «sans» — что система за него считает, имя у найденного своё
        let generic = matches!(family, "sans" | "sans-serif" | "serif" | "monospace");
        let (file, index) = crate::font::fc_find(&pat, (!generic).then_some(family))?;
        Digits::open(&file, index)
    }

    /// из файла; index — как у fontconfig
    pub fn open(file: &str, index: u32) -> Option<Digits> {
        let face = Face::open(file, index)?;
        let top = |em: f32| ('0'..='9').filter_map(|c| face.plain(em, c)).filter(|g| g.h > 0).map(|g| -g.top).max().filter(|t| *t > 0);
        let kind = if face.strike() {
            Kind::Pixel(0.0, top(0.0)?)
        } else {
            match (5..=48).map(|n| n as f32).find(|em| crisp(&face, *em)) {
                Some(em) => Kind::Pixel(em, top(em)?),
                None => Kind::Smooth(top(PROBE)? as f32 / PROBE),
            }
        };
        Some(Digits { face, kind, cache: HashMap::new() })
    }

    /// размер под кегль шелла big: у пиксельного — сторона клетки, у обычного — кегль в 1/16 px
    fn size(&self, big: u16) -> u32 {
        let h = big as f32 * CAP;
        match self.kind {
            Kind::Smooth(top) => (h / top * 16.0).round().clamp(16.0, 16000.0) as u32,
            Kind::Pixel(_, cap) => ((h / cap.max(1) as f32 + 0.15).floor() as u32).max(1),
        }
    }

    pub fn is_pixel(&self) -> bool {
        matches!(self.kind, Kind::Pixel(..))
    }

    fn raster(&self, size: u32, ch: char) -> Glyph {
        let empty = |adv: i32| Glyph { w: 0, h: 0, left: 0, top: 0, adv, cov: vec![], rgba: vec![] };
        let (em, n) = match self.kind {
            Kind::Smooth(_) => (size as f32 / 16.0, 1),
            Kind::Pixel(em, _) => (em, size as i32),
        };
        let digit = |c: char| if n == 1 && !self.is_pixel() { self.face.glyph_mode(em, c, false).filter(|_| self.face.has_char(c)) } else { self.face.plain(em, c) };
        // шаг у всех цифр общий: часы не дёргаются, а узкая «1» стоит посередине
        let step = || ('0'..='9').filter_map(digit).map(|g| g.adv.max(g.left + g.w)).max().unwrap_or(1);
        let Some(mut g) = digit(ch) else {
            // двоеточия нет — два квадрата; прочего нет — пробел в полцифры
            let w = step();
            if ch != ':' {
                return empty((w / 2).max(1) * n);
            }
            let q = (w / 5).max(1);
            let (gw, gh) = (q * n, q * 4 * n);
            let cov = (0..gh).flat_map(|y| std::iter::repeat_n(if y < q * n || y >= gh - q * n { 255 } else { 0 }, gw as usize)).collect();
            return Glyph { w: gw, h: gh, left: q * n, top: -gh - q * n, adv: gw + 2 * q * n, cov, rgba: vec![] };
        };
        if ch.is_ascii_digit() {
            let w = step();
            g.left += (w - g.adv.max(g.left + g.w)) / 2;
            g.adv = w;
        }
        if n > 1 {
            let (w, h) = (g.w * n, g.h * n);
            let cov = (0..w * h).map(|i| g.cov[((i / w / n) * g.w + i % w / n) as usize]).collect();
            return Glyph { w, h, left: g.left * n, top: g.top * n, adv: g.adv * n, cov, rgba: vec![] };
        }
        g
    }

    pub(crate) fn glyph(&mut self, big: u16, ch: char) -> &Glyph {
        self.cached(self.size(big), ch)
    }

    /// та же цифра для экрана с масштабом k, сразу в его пикселях (только не пиксельный шрифт)
    pub(crate) fn glyph_at(&mut self, big: u16, k: f32, ch: char) -> &Glyph {
        self.cached((self.size(big) as f32 * k).round().min(32000.0) as u32, ch)
    }

    fn cached(&mut self, size: u32, ch: char) -> &Glyph {
        let key = (size, ch);
        if !self.cache.contains_key(&key) {
            // двенадцать знаков на размер: столько размеров разом бывает только при подгонке кегля
            if self.cache.len() >= 96 {
                self.cache.clear();
            }
            let g = self.raster(key.0, ch);
            self.cache.insert(key, g);
        }
        &self.cache[&key]
    }

    pub fn width(&mut self, big: u16, s: &str) -> i32 {
        s.chars().map(|c| self.glyph(big, c).adv).sum()
    }
}

/// на этом кегле цифры без полутонов: он родной для пиксельного рисунка
fn crisp(face: &Face, em: f32) -> bool {
    "80235".chars().all(|c| face.plain(em, c).is_some_and(|g| g.w >= 2 && g.h >= 4 && g.cov.iter().all(|v| *v <= 8 || *v >= 247)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> Option<Digits> {
        Digits::open(concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/Tiny5.ttf"), 0)
    }

    #[test]
    fn a_pixel_font_is_found_by_its_grid_and_drawn_in_whole_cells() {
        let Some(mut d) = tiny() else { return };
        assert!(d.is_pixel());
        let n = d.size(64) as i32;
        assert_eq!(n, 8);
        let g = d.glyph(64, '8');
        assert!(g.w % n == 0 && g.h % n == 0 && g.cov.iter().all(|v| *v == 0 || *v == 255 || *v <= 8 || *v >= 247));
        assert_eq!(-g.top, 40);
    }

    #[test]
    fn digits_keep_one_step_and_a_missing_colon_is_drawn() {
        let Some(mut d) = tiny() else { return };
        let w = d.width(48, "8");
        assert!(('0'..='9').all(|c| d.width(48, &c.to_string()) == w));
        assert_eq!(d.width(48, "11:11"), d.width(48, "88:88"));
        assert!(d.width(48, "\u{2603}") > 0);
    }

    #[test]
    fn an_unknown_font_is_not_replaced_by_another() {
        assert!(Digits::load("Нет Такого Шрифта 9000").is_none()); // i18n-ok
        assert!(Digits::load("").is_none());
    }
}
