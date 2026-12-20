// Вырезание переднего плана обоев для часов «за объектом» (depth-clock).
// Чистый Rust, без внешних библиотек и нейросетей:
// 1) Своя PNG-маска (wallMask) — альфа-канал или яркость, с проверкой размера и типа файла.
// 2) Автовырезание — цветовая модель фона по периметру (k-means в YCbCr) + карта границ Собеля
//    + геодезическая заливка фона с краёв + морфология (grow) и сглаживание (feather).
// Результат кешируется на диск (~/.cache/yami/wallmask/) как компактный grayscale PNG.

use crate::config::Settings;
use crate::gfx::Img;
use std::collections::BinaryHeap;
use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};

/// максимальная сторона рабочей сетки для автовырезания (~15–35 мс, ~1 МБ временно)
const WORK_MAX: usize = 480;
/// максимальный размер пользовательского файла маски (32 МБ)
const MAX_MASK_BYTES: u64 = 32 * 1024 * 1024;
/// максимальные габариты пользовательской маски
const MAX_MASK_DIM: u32 = 8192;

#[derive(Clone, Debug)]
pub struct MaskParams {
    pub custom_mask: String,
    pub thresh: f32,
    pub grow: i32,
    pub feather: i32,
    pub invert: bool,
}

impl MaskParams {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            custom_mask: s.wall_mask.trim().to_string(),
            thresh: s.wall_mask_thresh.clamp(0.05, 0.95),
            grow: s.wall_mask_grow.clamp(-8, 8),
            feather: s.wall_mask_feather.clamp(0, 6),
            invert: s.wall_mask_invert,
        }
    }

    pub fn key(&self, wall_key: &str) -> String {
        format!("{wall_key}|{}|{:.3}|{}|{}|{}", self.custom_mask, self.thresh, self.grow, self.feather, self.invert as u8)
    }
}

/// построить изображение переднего плана (ARGB, где фон = прозрачный) и превью-маску 256×144
pub fn build_foreground(wall: &Img, p: &MaskParams, cache_key: &str) -> Option<(Img, Img)> {
    if wall.w <= 0 || wall.h <= 0 || wall.px.len() < (wall.w * wall.h) as usize {
        return None;
    }
    let (w, h) = (wall.w as usize, wall.h as usize);
    let mask_work = if !p.custom_mask.is_empty() {
        load_custom_mask(&yami_px::paths::expand(&p.custom_mask), p.grow, p.feather, p.invert)?
    } else if let Some(cached) = load_cache(cache_key) {
        cached
    } else {
        let m = auto_mask(wall, p.thresh, p.grow, p.feather, p.invert);
        save_cache(cache_key, &m);
        m
    };

    // масштабируем маску к размеру обоев билинейно и накладываем альфу
    let fg = apply_mask(wall, &mask_work);
    let prev = make_preview(wall, &mask_work, 256, 144);
    let _ = (w, h);
    Some((fg, prev))
}

#[derive(Clone)]
pub struct GrayMask {
    pub w: usize,
    pub h: usize,
    pub a: Vec<u8>,
}

/// загрузить пользовательскую PNG-маску (безопасно: только обычный файл, лимит байт и размеров)
fn load_custom_mask(path: &Path, grow: i32, feather: i32, invert: bool) -> Option<GrayMask> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > MAX_MASK_BYTES {
        return None;
    }
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?.to_rgba8();
    let (sw, sh) = img.dimensions();
    if sw == 0 || sh == 0 || sw > MAX_MASK_DIM || sh > MAX_MASK_DIM {
        return None;
    }
    // сжимаем до WORK_MAX по длинной стороне — достаточно чётко и дёшево по RAM
    let scale = (WORK_MAX as f32 / sw.max(sh) as f32).min(1.0);
    let (mw, mh) = (((sw as f32 * scale).round() as u32).max(1), ((sh as f32 * scale).round() as u32).max(1));
    let small = if mw == sw && mh == sh { img } else { image::imageops::resize(&img, mw, mh, image::imageops::FilterType::Triangle) };
    let has_alpha = small.pixels().any(|p| p.0[3] < 250);
    let mut a = Vec::with_capacity((mw * mh) as usize);
    for p in small.pixels() {
        let v = if has_alpha {
            p.0[3]
        } else {
            ((0.299 * p.0[0] as f32 + 0.587 * p.0[1] as f32 + 0.114 * p.0[2] as f32).round()).clamp(0.0, 255.0) as u8
        };
        a.push(if invert { 255 - v } else { v });
    }
    let mut m = GrayMask { w: mw as usize, h: mh as usize, a };
    if grow != 0 {
        morph(&mut m, grow);
    }
    if feather > 0 {
        blur(&mut m, feather as usize);
    }
    Some(m)
}

/// автовырезание переднего плана на чистом Rust:
/// 1. Даунсэмпл обоев до WORK_MAX.
/// 2. Кластеризация цветов фона вдоль верхней и боковых границ (k-means в YCbCr).
/// 3. Карта границ Собеля + цветовая близость к фону.
/// 4. Геодезическая заливка фона с периметра (Dijkstra): не протекает внутрь персонажа сквозь контур.
/// 5. Морфологическая очистка + grow + feather + invert.
pub fn auto_mask(wall: &Img, thresh: f32, grow: i32, feather: i32, invert: bool) -> GrayMask {
    let (sw, sh) = (wall.w as usize, wall.h as usize);
    let scale = (WORK_MAX as f32 / sw.max(sh).max(1) as f32).min(1.0);
    let w = ((sw as f32 * scale).round() as usize).max(1);
    let h = ((sh as f32 * scale).round() as usize).max(1);
    let n = w * h;

    // 1. Даунсэмпл в YCbCr (0..1)
    let mut ycbcr = vec![[0.0f32; 3]; n];
    for yy in 0..h {
        let sy = (yy * sh / h).min(sh - 1);
        for xx in 0..w {
            let sx = (xx * sw / w).min(sw - 1);
            let p = wall.px[sy * sw + sx];
            let r = ((p >> 16) & 255) as f32 / 255.0;
            let g = ((p >> 8) & 255) as f32 / 255.0;
            let b = (p & 255) as f32 / 255.0;
            let y = 0.299 * r + 0.587 * g + 0.114 * b;
            let cb = (b - y) * 0.564 + 0.5;
            let cr = (r - y) * 0.713 + 0.5;
            ycbcr[yy * w + xx] = [y, cb, cr];
        }
    }

    // 2. Сэмплы фона с верхней, левой и правой кромки (верхние 65%, где фон/небо)
    let mut border = Vec::with_capacity(w * 2 + h * 2);
    for x in 0..w {
        border.push(ycbcr[x]);
        if h > 2 {
            border.push(ycbcr[w + x]);
        }
    }
    let side_h = (h * 65 / 100).max(1);
    for y in 0..side_h {
        border.push(ycbcr[y * w]);
        if w > 1 {
            border.push(ycbcr[y * w + (w - 1)]);
        }
    }
    let clusters = kmeans6(&border);

    // 3. Карта границ Собеля по яркости + цвету
    let mut edge = vec![0.0f32; n];
    if w >= 3 && h >= 3 {
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let mut gx = 0.0f32;
                let mut gy = 0.0f32;
                for (c, wt) in [(0usize, 1.0f32), (1, 1.3), (2, 1.3)] {
                    let at = |xx: usize, yy: usize| ycbcr[yy * w + xx][c];
                    let dx = -at(x - 1, y - 1) - 2.0 * at(x - 1, y) - at(x - 1, y + 1) + at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1);
                    let dy = -at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1) + at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1);
                    gx += dx.abs() * wt;
                    gy += dy.abs() * wt;
                }
                edge[y * w + x] = (gx + gy).min(4.0) * 0.25;
            }
        }
    }

    // 4. Геодезическая стоимость фона от верхних и боковых краёв
    let mut bg_dist = vec![u32::MAX; n];
    let mut heap: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::with_capacity(w * 4);
    let color_dist = |px: [f32; 3]| -> f32 {
        clusters
            .iter()
            .map(|c| {
                let dy = px[0] - c[0];
                let dcb = (px[1] - c[1]) * 1.4;
                let dcr = (px[2] - c[2]) * 1.4;
                (dy * dy + dcb * dcb + dcr * dcr).sqrt()
            })
            .fold(f32::MAX, f32::min)
    };
    let mut color_d = vec![0.0f32; n];
    for i in 0..n {
        color_d[i] = color_dist(ycbcr[i]);
    }

    let seed_limit = 0.22 + thresh * 0.25;
    let mut push_seed = |idx: usize| {
        if color_d[idx] <= seed_limit {
            let cost = (color_d[idx] * 1000.0) as u32;
            if cost < bg_dist[idx] {
                bg_dist[idx] = cost;
                heap.push(Reverse((cost, idx)));
            }
        }
    };
    for x in 0..w {
        push_seed(x);
    }
    for y in 0..side_h {
        push_seed(y * w);
        push_seed(y * w + w - 1);
    }
    // если вдруг верхние пиксели не прошли порог — стартуем от двух верхних углов
    if heap.is_empty() && n > 0 {
        bg_dist[0] = 0;
        heap.push(Reverse((0, 0)));
        if w > 1 {
            bg_dist[w - 1] = 0;
            heap.push(Reverse((0, w - 1)));
        }
    }

    let max_geo = ((0.18 + thresh * 1.15) * 1000.0) as u32;
    while let Some(Reverse((d, idx))) = heap.pop() {
        if d > bg_dist[idx] || d > max_geo {
            continue;
        }
        let x = idx % w;
        let y = idx / w;
        let cur = ycbcr[idx];
        let nbrs = [
            (x > 0).then(|| idx - 1),
            (x + 1 < w).then(|| idx + 1),
            (y > 0).then(|| idx - w),
            (y + 1 < h).then(|| idx + w),
        ];
        for nb in nbrs.into_iter().flatten() {
            let np = ycbcr[nb];
            let step_col = ((cur[0] - np[0]).powi(2) + ((cur[1] - np[1]) * 1.4).powi(2) + ((cur[2] - np[2]) * 1.4).powi(2)).sqrt();
            // барьер = разница цветов + граница Собеля + отклонение от фонового кластера
            let step = ((step_col * 1.6 + edge[nb] * 1.4 + color_d[nb] * 0.45) * 1000.0) as u32 + 2;
            let nd = d.saturating_add(step);
            if nd < bg_dist[nb] && nd <= max_geo {
                bg_dist[nb] = nd;
                heap.push(Reverse((nd, nb)));
            }
        }
    }

    // 5. Преобразуем геодезическое расстояние в маску переднего плана (255 = объект, 0 = фон)
    let cut = ((0.12 + thresh * 0.85) * 1000.0) as u32;
    let soft = (cut / 5).max(30);
    let mut a = vec![0u8; n];
    for i in 0..n {
        let fg_val = if bg_dist[i] >= cut.saturating_add(soft) {
            255
        } else if bg_dist[i] <= cut.saturating_sub(soft) {
            0
        } else {
            let t = (bg_dist[i] - cut.saturating_sub(soft)) as f32 / (2 * soft) as f32;
            (t * 255.0).round().clamp(0.0, 255.0) as u8
        };
        a[i] = if invert { 255 - fg_val } else { fg_val };
    }

    let mut mask = GrayMask { w, h, a };
    // лёгкая очистка одиночных шумовых точек (open/close 1px), затем пользовательские grow и feather
    if w >= 4 && h >= 4 {
        morph(&mut mask, -1);
        morph(&mut mask, 1);
    }
    if grow != 0 {
        morph(&mut mask, grow);
    }
    if feather > 0 {
        blur(&mut mask, feather as usize);
    }
    mask
}

/// быстрая кластеризация цветов границы (до 6 кластеров, 6 итераций)
fn kmeans6(pts: &[[f32; 3]]) -> Vec<[f32; 3]> {
    if pts.is_empty() {
        return vec![[0.0, 0.5, 0.5]];
    }
    let k = 6.min(pts.len());
    let mut cen: Vec<[f32; 3]> = (0..k).map(|i| pts[i * pts.len() / k]).collect();
    let mut sum = vec![[0.0f32; 3]; k];
    let mut cnt = vec![0u32; k];
    for _ in 0..6 {
        sum.fill([0.0; 3]);
        cnt.fill(0);
        for &p in pts {
            let mut best = 0;
            let mut bd = f32::MAX;
            for (i, c) in cen.iter().enumerate() {
                let d = (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2);
                if d < bd {
                    bd = d;
                    best = i;
                }
            }
            sum[best][0] += p[0];
            sum[best][1] += p[1];
            sum[best][2] += p[2];
            cnt[best] += 1;
        }
        for i in 0..k {
            if cnt[i] > 0 {
                let n = cnt[i] as f32;
                cen[i] = [sum[i][0] / n, sum[i][1] / n, sum[i][2] / n];
            }
        }
    }
    cen.into_iter().enumerate().filter(|(i, _)| cnt[*i] > 0).map(|(_, c)| c).collect()
}

/// дилатация (steps > 0) или эрозия (steps < 0) 3×3 сепарабельно
fn morph(m: &mut GrayMask, steps: i32) {
    let dilate = steps > 0;
    let iters = steps.unsigned_abs().min(8);
    let (w, h) = (m.w, m.h);
    let mut tmp = vec![0u8; w * h];
    for _ in 0..iters {
        // по X
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let l = m.a[row + x.saturating_sub(1)];
                let c = m.a[row + x];
                let r = m.a[row + (x + 1).min(w - 1)];
                tmp[row + x] = if dilate { l.max(c).max(r) } else { l.min(c).min(r) };
            }
        }
        // по Y
        for y in 0..h {
            let y0 = y.saturating_sub(1) * w;
            let y1 = y * w;
            let y2 = (y + 1).min(h - 1) * w;
            for x in 0..w {
                let u = tmp[y0 + x];
                let c = tmp[y1 + x];
                let d = tmp[y2 + x];
                m.a[y1 + x] = if dilate { u.max(c).max(d) } else { u.min(c).min(d) };
            }
        }
    }
}

/// быстрый сепарабельный box-blur радиуса `rad`
fn blur(m: &mut GrayMask, rad: usize) {
    if rad == 0 || m.w < 3 || m.h < 3 {
        return;
    }
    let rad = rad.min(6);
    let (w, h) = (m.w, m.h);
    let mut tmp = vec![0u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let (mut sum, mut cnt) = (0u32, 0u32);
            let x0 = x.saturating_sub(rad);
            let x1 = (x + rad).min(w - 1);
            for xx in x0..=x1 {
                sum += m.a[row + xx] as u32;
                cnt += 1;
            }
            tmp[row + x] = (sum / cnt.max(1)) as u8;
        }
    }
    for y in 0..h {
        let y0 = y.saturating_sub(rad);
        let y1 = (y + rad).min(h - 1);
        for x in 0..w {
            let (mut sum, mut cnt) = (0u32, 0u32);
            for yy in y0..=y1 {
                sum += tmp[yy * w + x] as u32;
                cnt += 1;
            }
            m.a[y * w + x] = (sum / cnt.max(1)) as u8;
        }
    }
}

/// билинейная выборка из GrayMask в нормированных координатах u, v ∈ [0, 1]
#[inline]
fn sample_mask(m: &GrayMask, u: f32, v: f32) -> u8 {
    let fx = (u * (m.w.saturating_sub(1)) as f32).clamp(0.0, (m.w.saturating_sub(1)) as f32);
    let fy = (v * (m.h.saturating_sub(1)) as f32).clamp(0.0, (m.h.saturating_sub(1)) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(m.w - 1);
    let y1 = (y0 + 1).min(m.h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let a00 = m.a[y0 * m.w + x0] as f32;
    let a10 = m.a[y0 * m.w + x1] as f32;
    let a01 = m.a[y1 * m.w + x0] as f32;
    let a11 = m.a[y1 * m.w + x1] as f32;
    let top = a00 + (a10 - a00) * tx;
    let bot = a01 + (a11 - a01) * tx;
    (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8
}

/// наложить маску на обои → ARGB8888 (премультиплицированный/прямой, как в yami_px::gfx::Img)
fn apply_mask(wall: &Img, mask: &GrayMask) -> Img {
    let (w, h) = (wall.w as usize, wall.h as usize);
    let mut px = Vec::with_capacity(w * h);
    let inv_w = 1.0 / (w.saturating_sub(1).max(1) as f32);
    let inv_h = 1.0 / (h.saturating_sub(1).max(1) as f32);
    for y in 0..h {
        let v = y as f32 * inv_h;
        let row = y * w;
        for x in 0..w {
            let a = sample_mask(mask, x as f32 * inv_w, v);
            if a == 0 {
                px.push(0);
            } else {
                px.push(((a as u32) << 24) | (wall.px[row + x] & 0x00ff_ffff));
            }
        }
    }
    Img { w: wall.w, h: wall.h, px }
}

/// компактное превью переднего плана (256×144) для живого предпросмотра в настройках обоев
fn make_preview(wall: &Img, mask: &GrayMask, pw: i32, ph: i32) -> Img {
    let (sw, sh) = (wall.w as usize, wall.h as usize);
    let mut px = Vec::with_capacity((pw * ph) as usize);
    for y in 0..ph as usize {
        let v = y as f32 / (ph - 1).max(1) as f32;
        let sy = ((v * (sh - 1) as f32).round() as usize).min(sh - 1);
        for x in 0..pw as usize {
            let u = x as f32 / (pw - 1).max(1) as f32;
            let sx = ((u * (sw - 1) as f32).round() as usize).min(sw - 1);
            let a = sample_mask(mask, u, v);
            if a == 0 {
                px.push(0);
            } else {
                px.push(((a as u32) << 24) | (wall.px[sy * sw + sx] & 0x00ff_ffff));
            }
        }
    }
    Img { w: pw, h: ph, px }
}

fn cache_path(key: &str) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let base = std::env::var("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache")
    });
    base.join("yami/wallmask").join(format!("{h:016x}.png"))
}

fn load_cache(key: &str) -> Option<GrayMask> {
    let path = cache_path(key);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() || meta.len() > 2 * 1024 * 1024 {
        return None;
    }
    let img = image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?.decode().ok()?.to_luma8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w as usize > WORK_MAX + 2 || h as usize > WORK_MAX + 2 {
        return None;
    }
    Some(GrayMask { w: w as usize, h: h as usize, a: img.into_raw() })
}

fn save_cache(key: &str, m: &GrayMask) {
    let path = cache_path(key);
    let Some(dir) = path.parent() else { return };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let Some(buf) = image::GrayImage::from_raw(m.w as u32, m.h as u32, m.a.clone()) else { return };
    let tmp = path.with_extension("png.tmp");
    if buf.save(&tmp).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_mask_separates_centered_subject_from_uniform_background() {
        // синий фон 120×80 и контрастный розовый персонаж по центру
        let (w, h) = (120i32, 80i32);
        let mut px = vec![0xff1a_2240u32; (w * h) as usize];
        for y in 20..76 {
            for x in 42..78 {
                px[(y * w + x) as usize] = 0xffd8_4878;
            }
        }
        let wall = Img { w, h, px };
        let mask = auto_mask(&wall, 0.38, 0, 0, false);
        assert_eq!((mask.w, mask.h), (120, 80));
        // угол — фон (0), центр объекта — передний план (255)
        assert_eq!(mask.a[2 * 120 + 2], 0, "top-left corner must be background");
        assert_eq!(mask.a[2 * 120 + 117], 0, "top-right corner must be background");
        assert_eq!(mask.a[48 * 120 + 60], 255, "center subject must be foreground");
    }

    #[test]
    fn invert_flips_foreground_and_background() {
        let (w, h) = (80i32, 60i32);
        let mut px = vec![0xff10_1828u32; (w * h) as usize];
        for y in 15..55 {
            for x in 25..55 {
                px[(y * w + x) as usize] = 0xfff0_8060;
            }
        }
        let wall = Img { w, h, px };
        let normal = auto_mask(&wall, 0.38, 0, 0, false);
        let inverted = auto_mask(&wall, 0.38, 0, 0, true);
        assert!(normal.a[35 * 80 + 40] > 200);
        assert!(inverted.a[35 * 80 + 40] < 50);
        assert!(inverted.a[2 * 80 + 2] > 200);
    }
}
