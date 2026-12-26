// Крутящийся логотип для fastfetch: 闇 из кубиков, повёрнутый на полный круг, — анимированный PNG в
// цветах палитры (kitty показывает его через icat). Рисуется лучом по клеткам: на кадр — сетка
// N×N, каждая клетка 2×2 px, чтобы кубики оставались пикселями, а не сглаженной картинкой.

use crate::recolor_data::KANJI;
use crate::recolor_math::{mix, rgb};

const N: i32 = 110;
const FRAMES: u32 = 48;
/// задержка кадра, мс: круг за 2,9 с
const DELAY: u16 = 60;
/// толщина знака в клетках
const DEPTH: i32 = 3;
/// ступеней света: мало — виден рисунок, а не градиент
const STEPS: usize = 7;

fn cell(x: i32, y: i32, z: i32) -> bool {
    (0..DEPTH).contains(&z) && y >= 0 && (y as usize) < KANJI.len() && x >= 0 && KANJI[y as usize].as_bytes().get(x as usize) == Some(&b'#')
}

/// куда попал луч: сторона (0 — x, 1 — y, 2 — z), её знак и край знака под точкой
struct Hit {
    axis: usize,
    neg: bool,
    rim: bool,
}

fn cast(mut o: [f32; 3], d: [f32; 3]) -> Option<Hit> {
    let size = [KANJI[0].len() as f32, KANJI.len() as f32, DEPTH as f32];
    // вход в коробку знака
    let (mut t0, mut t1, mut axis) = (0f32, f32::MAX, 2);
    for i in 0..3 {
        if d[i].abs() < 1e-6 {
            if o[i] < 0.0 || o[i] >= size[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((0.0 - o[i]) / d[i], (size[i] - o[i]) / d[i]);
        let (a, b) = (a.min(b), a.max(b));
        if a > t0 {
            (t0, axis) = (a, i);
        }
        t1 = t1.min(b);
    }
    if t0 >= t1 {
        return None;
    }
    for i in 0..3 {
        o[i] = (o[i] + d[i] * (t0 + 1e-4)).clamp(0.0, size[i] - 1e-4);
    }
    let mut c = [o[0] as i32, o[1] as i32, o[2] as i32];
    let mut next: [f32; 3] = std::array::from_fn(|i| if d[i].abs() < 1e-6 { f32::MAX } else { ((c[i] + i32::from(d[i] > 0.0)) as f32 - o[i]) / d[i] });
    let mut t = 0f32;
    for _ in 0..64 {
        if cell(c[0], c[1], c[2]) {
            let p: [f32; 3] = std::array::from_fn(|i| o[i] + d[i] * t - c[i] as f32);
            // светлая кромка там, где у клетки на этой стороне нет соседа
            let rim = (0..3).filter(|i| *i != axis).any(|i| {
                let side = if p[i] < 0.17 { -1 } else if p[i] > 0.83 { 1 } else { return false };
                let mut n = c;
                n[i] += side;
                !cell(n[0], n[1], n[2])
            });
            return Some(Hit { axis, neg: d[axis] > 0.0, rim });
        }
        axis = (0..3).min_by(|&a, &b| next[a].total_cmp(&next[b])).unwrap_or(2);
        t = next[axis];
        next[axis] += 1.0 / d[axis].abs();
        c[axis] += if d[axis] > 0.0 { 1 } else { -1 };
        if c[axis] < 0 || c[axis] as f32 >= size[axis] {
            return None;
        }
    }
    None
}

/// цвета: 0 — прозрачный, дальше сторона × ступень света; accent, bright и deep — из палитры
fn colours(accent: &str, bright: &str, deep: &str, bg: &str) -> Vec<[u8; 3]> {
    let mut v = vec![[0, 0, 0]];
    for base in [accent, deep, bright] {
        for i in 0..STEPS {
            let k = i as f64 / (STEPS - 1) as f64;
            let dark = mix(base, bg, 0.62);
            let c = if k < 0.75 { mix(&dark, base, k / 0.75) } else { mix(base, bright, (k - 0.75) * 1.6) };
            let (r, g, b) = rgb(&c);
            v.push([r as u8, g as u8, b as u8]);
        }
    }
    v
}

/// один кадр: номера цветов N×N; turn — доля круга
fn frame(turn: f32) -> Vec<u8> {
    let (sa, ca) = (turn * std::f32::consts::TAU).sin_cos();
    let (st, ct) = 0.24f32.sin_cos();
    let (w, h) = (KANJI[0].len() as f32, KANJI.len() as f32 - 1.0);
    let unit = N as f32 * 0.82 / h;
    // из камеры в знак: сперва обратный наклон, потом обратный поворот вокруг вертикали
    let back = |v: [f32; 3]| {
        let (y, z) = (v[1] * ct + v[2] * st, -v[1] * st + v[2] * ct);
        [v[0] * ca - z * sa, y, v[0] * sa + z * ca]
    };
    let d = back([0.0, 0.0, 1.0]);
    let light = back([-0.42, -0.58, -0.70]);
    let mut out = vec![0u8; (N * N) as usize];
    for py in 0..N {
        for px in 0..N {
            let v = back([(px as f32 + 0.5 - N as f32 / 2.0) / unit, (py as f32 + 0.5 - N as f32 / 2.0) / unit, -30.0]);
            let o = [v[0] + w / 2.0, v[1] + h / 2.0, v[2] + DEPTH as f32 / 2.0];
            let Some(hit) = cast(o, d) else { continue };
            let lam = light[hit.axis] * if hit.neg { -1.0 } else { 1.0 };
            let k = (0.34 + 0.66 * lam.max(0.0)).min(1.0);
            let step = ((k * (STEPS - 1) as f32).round() as usize).min(STEPS - 1);
            // лицо — акцент, бока — глубокий тон, верх и кромки — светлый
            let base = if hit.rim || hit.axis == 1 && hit.neg { 2 } else if hit.axis == 2 { 0 } else { 1 };
            out[(py * N + px) as usize] = (1 + base * STEPS + step) as u8;
        }
    }
    out
}

/// анимированный PNG целиком
pub fn apng(accent: &str, bright: &str, deep: &str, bg: &str) -> Result<Vec<u8>, png::EncodingError> {
    let cols = colours(accent, bright, deep, bg);
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, N as u32 * 2, N as u32 * 2);
    e.set_color(png::ColorType::Indexed);
    e.set_depth(png::BitDepth::Eight);
    e.set_palette(cols.concat());
    e.set_trns(vec![0u8]);
    e.set_animated(FRAMES, 0)?;
    e.set_frame_delay(DELAY, 1000)?;
    e.set_blend_op(png::BlendOp::Source)?;
    let mut w = e.write_header()?;
    let mut row = vec![0u8; N as usize * 2];
    for i in 0..FRAMES {
        let f = frame(i as f32 / FRAMES as f32);
        let mut big = Vec::with_capacity((N * N * 4) as usize);
        for y in 0..N as usize {
            for x in 0..N as usize {
                row[x * 2] = f[y * N as usize + x];
                row[x * 2 + 1] = row[x * 2];
            }
            big.extend_from_slice(&row);
            big.extend_from_slice(&row);
        }
        w.write_image_data(&big)?;
    }
    w.finish()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_turns_and_is_a_valid_animation() {
        let a = apng("#c4161c", "#ff5a4e", "#5a0a0e", "#0b0908").unwrap();
        assert!(a.len() < 400_000, "{}", a.len());
        let r = png::Decoder::new(std::io::Cursor::new(&a)).read_info().unwrap();
        assert_eq!(r.info().animation_control().map(|c| c.num_frames), Some(FRAMES));
        let lit = |f: &[u8]| f.iter().filter(|c| **c != 0).count();
        let (front, edge) = (frame(0.0), frame(0.25));
        // анфас знак широкий, в профиль — тонкий, но не пропадает
        assert!(lit(&front) > lit(&edge) && lit(&edge) > 400, "{} {}", lit(&front), lit(&edge));
        assert_eq!(frame(0.0), frame(1.0));
    }
}
