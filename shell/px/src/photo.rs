// Снимок, который остаётся чётким (обложка музыки): исходник в полном разрешении, под каждый размер на
// холсте — своя уменьшенная копия (Lanczos), она считается один раз. На экране с масштабом размер —
// сразу в его физических пикселях.

use crate::gfx::Img;
use std::cell::RefCell;
use std::rc::Rc;

/// сколько размеров помнить: бар, карточка, всплывашка, виджет, сцена — и второй экран со своим масштабом
const KEEP: usize = 6;

pub struct Photo {
    pub full: Img,
    sizes: RefCell<Vec<Rc<Img>>>,
}

impl Photo {
    pub fn new(full: Img) -> Rc<Photo> {
        Rc::new(Photo { full, sizes: Default::default() })
    }

    /// копия w×h; размеры, которые давно не просили, забываются
    pub fn at(&self, w: i32, h: i32) -> Rc<Img> {
        let mut l = self.sizes.borrow_mut();
        if let Some(i) = l.iter().position(|i| i.w == w && i.h == h) {
            let hit = l.remove(i);
            l.push(hit.clone());
            return hit;
        }
        let img = Rc::new(resize(&self.full, w, h));
        if l.len() >= KEEP {
            l.remove(0);
        }
        l.push(img.clone());
        img
    }

    /// снимок больше не на виду: оставить только исходник
    pub fn rest(&self) {
        self.sizes.borrow_mut().clear();
    }
}

/// непрозрачная картинка w×h: уменьшение и увеличение без клеток
pub fn resize(src: &Img, w: i32, h: i32) -> Img {
    let (w, h) = (w.max(1), h.max(1));
    if (src.w, src.h) == (w, h) {
        return src.clone();
    }
    let mut raw = Vec::with_capacity(src.px.len() * 3);
    for p in &src.px {
        raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
    }
    let Some(rgb) = image::RgbImage::from_raw(src.w.max(0) as u32, src.h.max(0) as u32, raw).filter(|i| !i.is_empty()) else {
        return Img { w, h, px: vec![0xff00_0000; w as usize * h as usize] };
    };
    let out = image::imageops::resize(&rgb, w as u32, h as u32, image::imageops::FilterType::Lanczos3);
    Img { w, h, px: out.pixels().map(|p| 0xff00_0000 | (p.0[0] as u32) << 16 | (p.0[1] as u32) << 8 | p.0[2] as u32).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{Canvas, C, R};

    fn stripes(n: i32) -> Img {
        Img { w: n, h: n, px: (0..n * n).map(|i| if i % n % 2 == 0 { 0xffff_ffff } else { 0xff00_0000 }).collect() }
    }

    #[test]
    fn keeps_detail_when_the_screen_is_scaled() {
        let photo = Photo::new(stripes(16));
        let mut hi = vec![0u32; 24 * 24];
        let mut cv = Canvas::scaled(&mut hi, (12, 12), (24, 24));
        cv.photo(&photo, R::new(2, 2, 8, 8));
        // поверх снимка — кнопка: она должна уцелеть
        cv.fill(R::new(4, 4, 2, 2), C(0xffff_0000));
        // полосы в один физический пиксель на месте, хотя логический холст их не вмещает
        assert_eq!((hi[4 * 24 + 4], hi[4 * 24 + 5]), (0xffff_ffff, 0xff00_0000));
        assert_eq!(hi[9 * 24 + 9], 0xffff_0000);
        assert_eq!(hi[0], 0);
    }

    #[test]
    fn remembers_few_sizes() {
        let p = Photo::new(stripes(8));
        for i in 1..40 {
            p.at(i, i);
        }
        assert_eq!(p.sizes.borrow().len(), KEEP);
        assert!(Rc::ptr_eq(&p.at(39, 39), &p.at(39, 39)));
        p.rest();
        assert!(p.sizes.borrow().is_empty());
        // битый исходник — чёрный квадрат, а не паника
        assert_eq!(resize(&Img { w: 9, h: 9, px: vec![] }, 2, 2).px, vec![0xff00_0000; 4]);
    }
}
