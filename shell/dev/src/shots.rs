// Папка с картинками палитр для снимков README (tools/nest/demo.sh): ничего из домашней папки, всё нарисовано здесь.

use crate::recolor_data::KANJI;
use crate::recolor_math::{derive, mix, rgb, wallpaper_img};
use image::{imageops, Rgb};
use std::path::Path;

fn demo(dir: &str, root: &Path) -> Result<(), String> {
    let d = Path::new(dir);
    let choices = std::fs::read_to_string(root.join("installer/choices.sh")).map_err(|e| e.to_string())?;
    let list = |name: &str| -> Vec<String> {
        choices.lines().find_map(|l| l.strip_prefix(&format!("{name}=("))).map(|l| l.trim_end_matches(')').split_whitespace().map(String::from).collect()).unwrap_or_default()
    };
    let (ids, hexes) = (list("PAL_ID"), list("PAL_HEX"));
    let (kw, kh) = (KANJI[0].len() as u32, KANJI.len() as u32);
    let on = |x: i32, y: i32| y >= 0 && y < kh as i32 && x >= 0 && x < kw as i32 && KANJI[y as usize].as_bytes()[x as usize] == b'#';
    for (id, hx) in ids.iter().zip(hexes.iter()) {
        let p = derive(&format!("#{hx}"), 1.0, false);
        let mut im = wallpaper_img(&p, 480, 270);
        let bands = [p.g("bright").to_string(), mix(p.g("bright"), p.g("accent"), 0.5), p.g("accent").to_string(), mix(p.g("accent"), p.g("deep"), 0.5)];
        let shadow = mix(p.g("deep"), p.g("bg"), 0.45);
        let cell = 8;
        let (x0, y0) = ((480 - kw * cell) / 2, (270 - kh * cell) / 2);
        for y in 0..=kh {
            for x in 0..=kw {
                let (ix, iy) = (x as i32, y as i32);
                let c = if on(ix, iy) { Some(bands[((y * 4 / kh) as usize).min(3)].as_str()) } else if on(ix - 1, iy - 1) { Some(shadow.as_str()) } else { None };
                let Some(c) = c else { continue };
                let (r, g, b) = rgb(c);
                for yy in y0 + y * cell..y0 + (y + 1) * cell {
                    for xx in x0 + x * cell..x0 + (x + 1) * cell {
                        im.put_pixel(xx, yy, Rgb([r as u8, g as u8, b as u8]));
                    }
                }
            }
        }
        let big = imageops::resize(&im, 480 * 4, 270 * 4, imageops::FilterType::Nearest);
        crate::art::save_best(&image::DynamicImage::ImageRgb8(big), &d.join(format!("{id}.png")))?;
    }
    let w = |n: &str, b: Vec<u8>| std::fs::write(d.join(n), b).map_err(|e| e.to_string());
    w("notes.md", b"# yami\n\nPixel-art desktop for niri.\n".to_vec())?;
    w("todo.txt", b"ship 2.1.0\n".to_vec())?;
    let mut gz = vec![0x1f, 0x8b];
    gz.resize(4002, 0);
    w("Projects/yami.tar.gz", gz)?;
    w("Music/night.flac", vec![0; 9000])
}

pub fn run(args: &[String]) -> i32 {
    let r = match args {
        [cmd, dir] if cmd == "demo" => demo(dir, &crate::root()),
        _ => Err("demo DIR".into()),
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("yami-dev shots: {e}");
            1
        }
    }
}
