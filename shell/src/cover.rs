// Обложка трека: декодируется один раз в чёткий снимок (до 512 px, yami_px::photo), мелкую копию
// для кубиков и три тона для цветов. Рисуется четырьмя способами: снимок, конверт с пластинкой, что
// выезжает и крутится, сам диск и кубики. Смена трека — новая обложка проступает клетками поверх прежней.

use crate::app::State;
use crate::gfx::{BoxStyle, Canvas, Img, C, R};
use crate::theme::{from_hsv, hsv, Theme};
use crate::ui::Ui;
use std::f32::consts::TAU;
use std::rc::Rc;
use yami_px::photo::Photo;

pub const STYLES: &[(&str, &str)] = &[("sharp", "чёткая"), ("vinyl", "пластинка"), ("disc", "кружок"), ("cubes", "кубики")];

/// сторона снимка: больше не нужно и сцене во весь экран
const SIDE: u32 = 512;
/// сторона мелкой копии (кубики, тона)
pub const SMALL: i32 = 32;

/// обложка из рабочей нити
pub struct Data {
    full: Img,
    small: Img,
    tones: [C; 3],
}

pub struct Cover {
    pub photo: Rc<Photo>,
    pub small: Img,
    /// главный тон и два спутника, все читаемы на тёмном
    pub tones: [C; 3],
}

impl Cover {
    pub fn new(d: Data) -> Rc<Cover> {
        Rc::new(Cover { photo: Photo::new(d.full), small: d.small, tones: d.tones })
    }
}

/// чёрные поля сверху и снизу (кадр 16:9 внутри 4:3 у превью YouTube)
fn bars(i: &image::RgbaImage) -> u32 {
    let (w, h) = i.dimensions();
    let dark = |y: u32| (0..w).step_by((w as usize / 48).max(1)).all(|x| i.get_pixel(x, y).0[..3].iter().all(|c| *c < 20));
    (0..h / 4).take_while(|y| dark(*y) && dark(h - 1 - *y)).count() as u32
}

/// файл картинки → обложка: по центру квадратом, прозрачное — на чёрном
pub fn decode(bytes: &[u8]) -> Option<Data> {
    from_rgba(crate::icons::decode(bytes, crate::icons::MAX_DECODE)?.into_rgba8())
}

pub fn from_rgba(rgba: image::RgbaImage) -> Option<Data> {
    let cut = bars(&rgba);
    // тонкая полоска — часть картинки, а не поле
    let cut = if cut * 20 < rgba.height() { 0 } else { cut };
    let (w, h) = (rgba.width(), rgba.height() - cut * 2);
    let side = w.min(h);
    if side == 0 {
        return None;
    }
    let crop = image::imageops::crop_imm(&rgba, (w - side) / 2, cut + (h - side) / 2, side, side).to_image();
    drop(rgba);
    let fit = if side > SIDE { image::imageops::resize(&crop, SIDE, SIDE, image::imageops::FilterType::Lanczos3) } else { crop };
    let full = opaque(&fit);
    let small = opaque(&image::imageops::resize(&fit, SMALL as u32, SMALL as u32, image::imageops::FilterType::Triangle));
    let tones = tones(&small);
    Some(Data { full, small, tones })
}

fn opaque(i: &image::RgbaImage) -> Img {
    let ch = |v: u8, a: u8| (v as u32 * a as u32 + 127) / 255;
    let px = i.pixels().map(|p| 0xff00_0000 | ch(p.0[0], p.0[3]) << 16 | ch(p.0[1], p.0[3]) << 8 | ch(p.0[2], p.0[3])).collect();
    Img { w: i.width() as i32, h: i.height() as i32, px }
}

/// тон, который читается: тёмный поднят
fn lift(c: C) -> C {
    let (h, s, v) = hsv(c);
    from_hsv(h, s.min(0.86), v.max(0.68))
}

/// три тона: самый заметный цвет и два, что дальше всех от него; серая обложка — её серый
fn tones(img: &Img) -> [C; 3] {
    const H: usize = 12;
    let mut sum = [[0f32; 4]; H];
    let (mut all, n) = ([0f32; 3], img.px.len().max(1) as f32);
    for p in &img.px {
        let c = C(*p | 0xff00_0000);
        let (r, g, b) = c.rgbf();
        let (h, s, v) = hsv(c);
        for (a, x) in all.iter_mut().zip([r, g, b]) {
            *a += x / n;
        }
        let w = s.powf(1.4) * v * (1.0 - (v - 0.7).abs() * 0.6);
        let q = &mut sum[((h.rem_euclid(1.0) * H as f32) as usize).min(H - 1)];
        for (a, x) in q.iter_mut().zip([r * w, g * w, b * w, w]) {
            *a += x;
        }
    }
    let of = |q: &[f32; 4]| lift(C::from_f(q[0] / q[3], q[1] / q[3], q[2] / q[3]));
    let far = |a: usize, b: usize| a.abs_diff(b).min(H - a.abs_diff(b));
    let first = (0..H).max_by(|a, b| sum[*a][3].total_cmp(&sum[*b][3])).unwrap_or(0);
    if sum[first][3] < n * 0.012 {
        let g = lift(C::from_f(all[0], all[1], all[2]));
        return [g, crate::theme::scale_v(g, 0.75), crate::theme::scale_v(g, 1.3)];
    }
    let main = of(&sum[first]);
    let mut rest: Vec<usize> = (0..H).filter(|i| far(*i, first) >= 2 && sum[*i][3] > sum[first][3] * 0.04).collect();
    rest.sort_by(|a, b| (sum[*b][3] * far(*b, first) as f32).total_cmp(&(sum[*a][3] * far(*a, first) as f32)));
    let (h, s, v) = hsv(main);
    let near = |d: f32| from_hsv((h + d / 360.0).rem_euclid(1.0), s, v);
    let second = rest.first().map_or(near(-28.0), |i| of(&sum[*i]));
    let third = rest.iter().skip(1).find(|i| far(**i, rest[0]) >= 2).map_or(near(34.0), |i| of(&sum[*i]));
    [main, second, third]
}

/// постоянный «случай» клетки
pub fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    ((h ^ h >> 12) & 1023) as f32 / 1023.0
}

/// срез углов у снимка — как у рамок yami; у гладких стилей — скругление
fn corner(style: &yami_px::style::Style, w: i32, h: i32) -> impl Fn(i32, i32) -> bool {
    use yami_px::style::Corners;
    let (kind, rad) = (style.corners, if style.corners == Corners::Round { (style.radius as i32).min(w / 6) } else { (w / 24).clamp(1, 3) });
    move |x, y| {
        let (dx, dy) = (x.min(w - 1 - x), y.min(h - 1 - y));
        match kind {
            Corners::Square => true,
            Corners::Notch => dx >= rad || dy >= rad,
            Corners::Round => dx >= rad || dy >= rad || (rad - dx - 1).pow(2) + (rad - dy - 1).pow(2) < rad * rad,
        }
    }
}

/// снимок в r: новый проступает клетками поверх прежнего
fn sharp(ui: &mut Ui, st: &State, r: R) {
    let sc = &st.scene;
    let k = sc.k(st);
    let ok = corner(&ui.cv.style, r.w, r.h);
    let cell = (r.w / 24).max(2);
    ui.anim |= k < 1.0;
    if let Some(o) = sc.old.as_ref().filter(|_| k < 1.0) {
        ui.cv.photo_if(&o.photo, r, &ok);
    }
    match &sc.img {
        Some(i) if k >= 1.0 => ui.cv.photo_if(&i.photo, r, &ok),
        // волна снизу вверх с рваным краем
        Some(i) => ui.cv.photo_if(&i.photo, r, |x, y| ok(x, y) && hash(x / cell, y / cell) * 0.35 + (1.0 - y as f32 / r.h as f32) * 0.62 < k),
        None if sc.old.is_none() || k >= 1.0 => blank(ui, st, r),
        None => {}
    }
}

/// обложки нет: нота, под ней дышат столбики
fn blank(ui: &mut Ui, st: &State, r: R) {
    let t = ui.t;
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, t.border));
    if r.w >= 44 {
        let n = (r.w - 12) / 6;
        for i in 0..n {
            let h = (st.viz.col(i, n) * r.h as f32 * 0.45) as i32;
            ui.cv.fill(R::new(r.x + 6 + i * 6, r.bottom() - 4 - h, 4, h), t.red.fade(0.35));
        }
    }
    // в баре обложка 20–24 px: нота в две клетки, в одну её не разглядеть
    let q = ((r.w + 8) / 14).clamp(1, 12);
    ui.cv.icon_in("music", r, q, t.red);
}

/// угол пластинки: по месту в треке — на паузе стоит там же, при перемотке прокручивается
fn angle(st: &State) -> f32 {
    if !st.set.anim() || st.still {
        return 0.6;
    }
    (st.media.now_pos() * 1.5).rem_euclid(std::f64::consts::TAU) as f32
}

/// диск: канавки, блик света на месте, наклейка с обложкой крутится. label — доля радиуса под наклейку
fn disc(cv: &mut Canvas, t: &Theme, photo: Option<&Rc<Photo>>, tone: C, (cx, cy, rad): (i32, i32, i32), label: f32, a: f32) {
    if rad < 4 {
        return;
    }
    let lr = (rad as f32 * label) as i32;
    let pic = photo.map(|p| p.at(lr * 2, lr * 2));
    let (sin, cos) = a.sin_cos();
    let base = t.code_bg.alpha(1.0);
    let dark = C(0xff00_0000).lerp_rgb(base, 0.6);
    let groove = dark.lerp_rgb(t.text, 0.11);
    let shine = dark.lerp_rgb(t.text, 0.34);
    let rim = dark.lerp_rgb(tone, 0.55);
    // гладкий вид: край диска и наклейки сглажен
    let smooth = cv.style.smooth;
    let cover = |edge: f32, d2: f32| if smooth { (edge - d2.sqrt() + 0.5).clamp(0.0, 1.0) } else { f32::from(d2 < edge * edge) };
    for y in -rad..rad {
        // отрезок строки внутри круга
        let (fy, r2) = (y as f32 + 0.5, (rad * rad) as f32);
        let half = ((r2 - fy * fy).max(0.0).sqrt() as i32 + if smooth { 1 + rad / 8 } else { 0 }).min(rad);
        for x in -half..half {
            let fx = x as f32 + 0.5;
            let d2 = fx * fx + fy * fy;
            let edge = if smooth { cover(rad as f32, d2) } else { 1.0 };
            if edge <= 0.0 {
                continue;
            }
            let label = cover(lr as f32, d2);
            let inner = || {
                if d2 < (rad as f32 * 0.045).max(1.6).powi(2) {
                    dark
                } else if let Some(p) = &pic {
                    let (sx, sy) = (fx * cos + fy * sin + lr as f32, fy * cos - fx * sin + lr as f32);
                    let (sx, sy) = ((sx as i32).clamp(0, p.w - 1), (sy as i32).clamp(0, p.h - 1));
                    C(p.px[(sy * p.w + sx) as usize])
                } else {
                    // наклейка без картинки: две половины
                    if fx * cos + fy * sin > 0.0 { tone } else { tone.lerp_rgb(dark, 0.35) }
                }
            };
            let c = if label >= 1.0 {
                inner()
            } else {
                let d = d2.sqrt();
                // свет слева сверху и напротив: клин, а не полоса
                let lit = (fx * 0.8 + fy * 0.6).powi(2) > d2 * 0.955;
                // метка на краю: видно, что крутится и без картинки
                let mark = d > rad as f32 * 0.8 && d < rad as f32 * 0.9 && fx * cos + fy * sin > d * 0.985;
                let c = if d > rad as f32 - 1.6 {
                    rim
                } else if mark {
                    tone
                } else if (d as i32) % 4 == 0 {
                    if lit { shine.lerp_rgb(t.text, 0.2) } else { groove }
                } else if lit {
                    shine.lerp_rgb(dark, 0.35)
                } else {
                    dark
                };
                if label > 0.0 { c.lerp_rgb(inner(), label) } else { c }
            };
            cv.fill(R::new(cx + x, cy + y, 1, 1), if edge < 1.0 { c.fade(edge) } else { c });
        }
    }
}

/// сколько места справа займёт пластинка у обложки стороной side
pub fn extra(style: &str, side: i32) -> i32 {
    if style == "vinyl" { side * 2 / 5 } else { 0 }
}

/// обложка в квадрате r выбранным способом; пластинка выезжает вправо за r (extra)
pub fn draw(ui: &mut Ui, st: &State, r: R, style: &str) {
    let t = ui.t;
    let sc = &st.scene;
    let photo = sc.img.as_ref().map(|c| c.photo.clone());
    let style = if r.w < 40 && style != "disc" { "sharp" } else { style };
    match style {
        "vinyl" => {
            let out = sc.out(st, &mut ui.anim);
            let rad = r.h * 47 / 100;
            let x = r.x + r.w / 2 + (out * (extra("vinyl", r.w) + r.w / 2 - rad) as f32) as i32;
            disc(&mut ui.cv, &t, photo.as_ref(), sc.accent(st), (x, r.cy(), rad), 0.38, angle(st));
            // тень конверта на пластинке
            for i in 0..4 {
                ui.cv.fill(R::new(r.right() + i, r.y + 2, 1, r.h - 4), C(0xff00_0000).alpha((0.42 - i as f32 * 0.1) * out));
            }
            sharp(ui, st, r);
        }
        "disc" => {
            let rad = r.w.min(r.h) / 2;
            disc(&mut ui.cv, &t, photo.as_ref(), sc.accent(st), (r.x + r.w / 2, r.cy(), rad), 0.9, angle(st));
        }
        "cubes" => {
            let n = if r.w >= 120 { SMALL } else { SMALL / 2 };
            let cell = (r.w / n).max(1);
            let off = (r.w - n * cell) / 2;
            crate::scene::cubes(ui, st, (r.x + off, r.y + off), n, cell);
        }
        _ => sharp(ui, st, r),
    }
}

/// пластинка без конверта, с канавками (вертушка)
pub fn record(ui: &mut Ui, st: &State, r: R) {
    let photo = st.scene.img.as_ref().map(|c| c.photo.clone());
    disc(&mut ui.cv, &ui.t, photo.as_ref(), st.scene.accent(st), (r.x + r.w / 2, r.cy(), r.w.min(r.h) / 2), 0.46, angle(st));
}

/// ореол под ударом: пунктир клеток вокруг обложки, наружу с каждым ударом
pub fn pulse(ui: &mut Ui, st: &State, r: R, round: bool) {
    let b = st.viz.f.beat;
    if !st.set.music.beat || !st.viz.on || b < 0.04 || !st.set.anim() {
        return;
    }
    let c = ui.t.ember;
    let d = 2 + ((1.0 - b) * 7.0) as i32;
    let q = 2;
    if round {
        let rad = (r.w / 2 + d) as f32;
        let n = (rad * TAU / 6.0) as i32;
        for i in 0..n {
            let (s, k) = (i as f32 / n as f32 * TAU).sin_cos();
            ui.cv.fill(R::new(r.x + r.w / 2 + (k * rad) as i32 - 1, r.cy() + (s * rad) as i32 - 1, q, q), c.fade(b));
        }
        return;
    }
    let o = R::new(r.x - d - q, r.y - d - q, r.w + 2 * (d + q), r.h + 2 * (d + q));
    let step = 6;
    for x in (o.x + step..o.right() - step).step_by(step as usize) {
        ui.cv.fill(R::new(x, o.y, q * 2, q), c.fade(b));
        ui.cv.fill(R::new(x, o.bottom() - q, q * 2, q), c.fade(b));
    }
    for y in (o.y + step..o.bottom() - step).step_by(step as usize) {
        ui.cv.fill(R::new(o.x, y, q, q * 2), c.fade(b));
        ui.cv.fill(R::new(o.right() - q, y, q, q * 2), c.fade(b));
    }
}

/// свет обложки на панели: её тона клетками от верхнего края, в такт басу ярче
pub fn glow(ui: &mut Ui, st: &State, r: R, k: f32) {
    let [a, b, _] = st.scene.tones(st);
    let q = 4;
    let k = k * (0.8 + if st.set.anim() { st.viz.f.bass * 0.5 } else { 0.0 });
    let smooth = ui.cv.style.smooth;
    for y in (0..r.h).step_by(q as usize) {
        let v = 1.0 - y as f32 / r.h as f32;
        for x in (0..r.w).step_by(q as usize) {
            let u = x as f32 / r.w as f32;
            let v = v * v * (0.55 + 0.45 * (1.0 - (u - 0.25).abs()));
            let c = a.lerp_rgb(b, u);
            let cell = R::new(r.x + x, r.y + y, q.min(r.w - x), q.min(r.h - y));
            if smooth {
                ui.cv.fill(cell, c.alpha(v * k * 0.5));
            } else {
                // четыре ступени яркости, между ними — узор Байера
                let s = v * k * 4.0 + crate::gfx::BAYER[(y / q % 4) as usize][(x / q % 4) as usize] as f32 / 16.0;
                if s >= 1.0 {
                    ui.cv.fill(cell, c.alpha(0.11 * s.floor().min(4.0)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_fn(w, h, |x, y| image::Rgba(f(x, y))).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn keeps_the_cover_sharp_and_square() {
        // мелкие детали обложки 300 px не превращаются в клетки 32×32
        let d = decode(&png(300, 300, |x, _| if x % 2 == 0 { [255; 4] } else { [0, 0, 0, 255] })).unwrap();
        assert_eq!((d.full.w, d.full.h, d.full.px[0], d.full.px[1]), (300, 300, 0xffff_ffff, 0xff00_0000));
        let d = decode(&png(1600, 900, |_, _| [9, 90, 200, 255])).unwrap();
        assert_eq!((d.full.w, d.full.h, d.small.w), (512, 512, SMALL));
        assert!(decode(b"not a picture").is_none());
    }

    #[test]
    fn drops_the_black_bars_of_a_video_frame() {
        let d = decode(&png(480, 360, |_, y| if (45..315).contains(&y) { [200, 60, 60, 255] } else { [0, 0, 0, 255] })).unwrap();
        assert_eq!((d.full.w, d.full.h), (270, 270));
        assert!(d.full.px.iter().all(|p| p >> 16 & 255 > 150));
        // вся чёрная обложка — просто чёрная
        assert!(decode(&png(64, 64, |_, _| [0, 0, 0, 255])).is_some());
    }

    #[test]
    fn tones_are_readable_and_differ() {
        let flat = |c: u32| Img { w: 32, h: 32, px: vec![0xff00_0000 | c; 32 * 32] };
        for c in [0x000000, 0x101010, 0x200004, 0xffffff, 0x3060c0] {
            for t in tones(&flat(c)) {
                let (r, g, b) = t.rgbf();
                assert!(r.max(g).max(b) > 0.45, "{c:06x}");
            }
        }
        let two = Img { w: 32, h: 32, px: (0..1024).map(|i| if i % 32 < 20 { 0xffd0_2020 } else { 0xff20_60d0 }).collect() };
        let [a, b, _] = tones(&two);
        assert!(a.rgbf().0 > a.rgbf().2 && b.rgbf().2 > b.rgbf().0);
    }
}
