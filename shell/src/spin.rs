// Крутящийся логотип для fastfetch: 闇 из кубиков, повёрнутый на полный круг, — анимированный PNG в
// цветах палитры (kitty показывает его через icat). Клетка кадра — 2×2 px, клетка знака — ровно CELL
// клеток кадра по высоте, и камера не наклонена: строки знака остаются ровными при любом повороте, а
// меняется только ширина. С наклоном тонкие черты рассыпались в ступеньки.

use crate::recolor_data::KANJI;
use crate::recolor_math::{mix, rgb};

const N: i32 = 112;
const FRAMES: u32 = 56;
/// задержка кадра, мс: круг за 3,4 с
const DELAY: u16 = 60;
/// строк в знаке (последняя в KANJI пустая) и клеток кадра на строку
const ROWS: i32 = 15;
const CELL: i32 = 7;
/// толщина знака в его клетках
const DEPTH: f32 = 2.4;

/// номера цветов кадра; 0 — прозрачный
const LINE: u8 = 1;
const SHADOW: u8 = 2;
const SIDE: u8 = 3;
const SIDE_LIT: u8 = 4;
const LOW: u8 = 5;
const FACE: u8 = 6;
/// грань, повёрнутая от света
const FACE_DIM: u8 = 7;
const EDGE: u8 = 8;
const GLINT: u8 = 9;

fn on(x: i32, y: i32) -> bool {
    (0..ROWS).contains(&y) && x >= 0 && KANJI[y as usize].as_bytes().get(x as usize) == Some(&b'#')
}

/// луч сквозь строку знака, вид сверху: клетка, куда он попал, сторона (true — лицо или спина, false — торец)
/// и место по ширине знака
fn cast(row: i32, ox: f32, oz: f32, dx: f32, dz: f32) -> Option<(i32, bool, f32)> {
    let w = KANJI[0].len() as f32;
    // вход в пластину знака по толщине
    let (mut t0, mut t1) = (0f32, f32::MAX);
    let mut face = true;
    for (o, d, size, f) in [(oz, dz, DEPTH, true), (ox, dx, w, false)] {
        if d.abs() < 1e-5 {
            if o < 0.0 || o >= size {
                return None;
            }
            continue;
        }
        let (a, b) = (-o / d, (size - o) / d);
        if a.min(b) > t0 {
            (t0, face) = (a.min(b), f);
        }
        t1 = t1.min(a.max(b));
    }
    if t0 >= t1 {
        return None;
    }
    let mut x = ox + dx * (t0 + 1e-4);
    let mut c = (x.max(0.0) as i32).min(w as i32 - 1);
    // по толщине клетка одна: дальше луч переходит только в соседние столбцы
    while !on(c, row) {
        if dx.abs() < 1e-5 {
            return None;
        }
        c += if dx > 0.0 { 1 } else { -1 };
        x = if dx > 0.0 { c as f32 } else { (c + 1) as f32 };
        if c < 0 || c >= w as i32 || (x - ox) / dx >= t1 {
            return None;
        }
        face = false;
    }
    Some((c, face, x))
}

/// цвета по номерам
fn colours(accent: &str, bright: &str, deep: &str, bg: &str) -> Vec<[u8; 3]> {
    let line = mix(bg, "#000000", 0.35);
    let side = mix(deep, bg, 0.25);
    let all = [
        "#000000".to_string(),
        line,
        mix(bg, deep, 0.45),
        side.clone(),
        mix(&side, accent, 0.4),
        mix(accent, deep, 0.45),
        accent.to_string(),
        mix(accent, deep, 0.22),
        mix(accent, bright, 0.65),
        mix(bright, "#ffffff", 0.45),
    ];
    all.iter()
        .map(|c| {
            let (r, g, b) = rgb(c);
            [r as u8, g as u8, b as u8]
        })
        .collect()
}

/// доля круга в момент t: анфас и со спины знак задерживается, ребром проходит быстро
fn ease(t: f32) -> f32 {
    let a = 2.0 * std::f32::consts::TAU;
    t - 0.72 * (a * t).sin() / a
}

/// один кадр: номера цветов N×N; t — доля времени круга
fn frame(t: f32) -> Vec<u8> {
    let turn = ease(t) * std::f32::consts::TAU;
    let (sa, ca) = turn.sin_cos();
    let w = KANJI[0].len() as f32;
    let mid = N as f32 / 2.0;
    let mut out = vec![0u8; (N * N) as usize];
    let at = |x: i32, y: i32| (y * N + x) as usize;
    let top = 1;
    // блик идёт наискось через грань, пока знак смотрит на зрителя: раз за пол-круга
    let glint = ((t * 2.0).fract() + 0.5).fract() * 2.6 - 0.8;
    for px in 0..N {
        let u = (px as f32 + 0.5 - mid) / CELL as f32;
        // камера смотрит вдоль z; в осях знака — повёрнутый луч
        let (ox, oz) = (u * ca - 30.0 * sa + w / 2.0, -u * sa - 30.0 * ca + DEPTH / 2.0);
        for row in 0..ROWS {
            let Some((c, face, x)) = cast(row, ox, oz, sa, ca) else { continue };
            for k in 0..CELL {
                let y = top + row * CELL + k;
                let g = (x + (row * CELL + k) as f32 / CELL as f32 * 0.5) / (w + ROWS as f32 * 0.5);
                out[at(px, y)] = if !face {
                    // торец к свету (слева) светлее
                    if sa * ca > 0.0 { SIDE_LIT } else { SIDE }
                } else if k == 0 && !on(c, row - 1) {
                    EDGE
                } else if k == CELL - 1 && !on(c, row + 1) {
                    LOW
                } else if (g - glint).abs() < 0.045 {
                    GLINT
                } else if ca.abs() < 0.6 {
                    FACE_DIM
                } else {
                    FACE
                };
            }
        }
    }
    // контур: знак читается и на светлом, и на прозрачном фоне терминала
    let solid = out.clone();
    for y in 0..=top + ROWS * CELL {
        for x in 0..N {
            let near = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| {
                let (a, b) = (x + dx, y + dy);
                (0..N).contains(&a) && (0..N).contains(&b) && solid[at(a, b)] != 0
            });
            if solid[at(x, y)] == 0 && near {
                out[at(x, y)] = LINE;
            }
        }
    }
    // тень на полу: шириной с сам знак, края — шахматкой
    let half = (w * ca.abs() + DEPTH * sa.abs()) * CELL as f32 / 2.0;
    for (i, y) in (N - 3..N).enumerate() {
        let h = half * [0.86, 1.0, 0.86][i];
        for x in 0..N {
            let d = (x as f32 + 0.5 - mid).abs();
            if d < h * 0.8 || d < h && (x + y) % 2 == 0 {
                out[at(x, y)] = SHADOW;
            }
        }
    }
    out
}

/// анимированный PNG целиком
pub fn apng(accent: &str, bright: &str, deep: &str, bg: &str, spin: bool) -> Result<Vec<u8>, png::EncodingError> {
    let cols = colours(accent, bright, deep, bg);
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, N as u32 * 2, N as u32 * 2);
    e.set_color(png::ColorType::Indexed);
    e.set_depth(png::BitDepth::Eight);
    e.set_palette(cols.concat());
    e.set_trns(vec![0u8]);
    let frames = if spin { FRAMES } else { 1 };
    if spin {
        e.set_animated(FRAMES, 0)?;
        e.set_frame_delay(DELAY, 1000)?;
        e.set_blend_op(png::BlendOp::Source)?;
        // icat не смотрит на blend и кладёт кадр поверх прошлого: прозрачное не стирало, и кадры копились.
        // «Очистить перед следующим» он понимает
        e.set_dispose_op(png::DisposeOp::Background)?;
    }
    let mut w = e.write_header()?;
    let mut row = vec![0u8; N as usize * 2];
    for i in 0..frames {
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
        if let Ok(f) = std::env::var("YAMI_SPIN_OUT") {
            std::fs::write(f, apng("#8ba4dc", "#b9cbf5", "#4a5a86", "#1a1618", true).unwrap()).unwrap();
        }
        let a = apng("#c4161c", "#ff5a4e", "#5a0a0e", "#0b0908", true).unwrap();
        assert!(a.len() < 400_000, "{}", a.len());
        let r = png::Decoder::new(std::io::Cursor::new(&a)).read_info().unwrap();
        assert_eq!(r.info().animation_control().map(|c| c.num_frames), Some(FRAMES));
        // без очистки kitty копит кадры друг на друге
        assert_eq!(r.info().frame_control().map(|c| c.dispose_op), Some(png::DisposeOp::Background));
        let lit = |f: &[u8]| f.iter().filter(|c| **c != 0).count();
        let (front, edge) = (frame(0.0), frame(0.25));
        // анфас знак широкий, в профиль — тонкий, но не пропадает
        assert!(lit(&front) > lit(&edge) && lit(&edge) > 400, "{} {}", lit(&front), lit(&edge));
        assert_eq!(frame(0.0), frame(1.0));
        // не крутится — обычный PNG того же размера, без анимации
        let s = apng("#c4161c", "#ff5a4e", "#5a0a0e", "#0b0908", false).unwrap();
        let r = png::Decoder::new(std::io::Cursor::new(&s)).read_info().unwrap();
        assert!(r.info().animation_control().is_none() && r.info().width == N as u32 * 2);
    }
}
