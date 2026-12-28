// Полка файлов, приёмы: очистить от сведений, не пережимая; распаковать архив; собрать картинки в один pdf;
// склеить ролики или песни в один файл. Очередь, клетка и гнёзда — из squeeze.rs, разбор картинок — scour.rs.

use crate::i18n::tr;
use crate::jail;
use crate::scour::{self, Found};
use crate::squeeze::*;
use std::cell::Cell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// приёмы рядом с форматами: в Opts.fmt они стоят под этими же именами
pub const TOOLS: &[&str] = &["clean", "unpack", "pdf", "join"];
/// что чистится: здесь известно, где лежат сведения и как их вынуть, не тронув остального
const PURE: &[&str] = &["jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "avif", "heic", "heif", "jxl"];
const COPY: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "3gp", "ogv", "mp3", "opus", "ogg", "oga", "m4a", "aac", "flac", "wav"];
const ARC: &[&str] = &["zip", "7z", "rar", "tar", "tgz", "txz", "tzst", "tbz", "tbz2", "jar", "cbz", "cbr", "cb7", "cpio", "iso"];
/// tar под одним из этих слоёв
const LAYER: &[&str] = &["gz", "xz", "zst", "bz2", "lz4", "lzma"];
/// ffmpeg открывает все части разом
const PARTS: usize = 40;
/// картинку больше этого целиком в память не берём
const BIG: u64 = 256 << 20;

fn archive(p: &Path) -> bool {
    let e = ext(p);
    ARC.contains(&e.as_str()) || (LAYER.contains(&e.as_str()) && p.file_stem().is_some_and(|s| ext(Path::new(s)) == "tar"))
}

/// какие приёмы подходят всем этим файлам сразу
pub fn tools<'a>(files: impl Iterator<Item = (&'a Path, Kind)> + Clone) -> Vec<&'static str> {
    let n = files.clone().count();
    let all = |f: &dyn Fn(&Path, Kind) -> bool| n > 0 && files.clone().all(|(p, k)| f(p, k));
    let fits = |t: &str| match t {
        "clean" => all(&|p, k| k != Kind::Pack && [PURE, COPY].iter().any(|l| l.contains(&ext(p).as_str()))),
        "unpack" => all(&|p, k| k == Kind::Pack && archive(p) && !p.is_dir()),
        "pdf" => all(&|_, k| k == Kind::Image),
        _ => (2..=PARTS).contains(&n) && (all(&|p, k| k == Kind::Video && ext(p) != "gif") || all(&|_, k| k == Kind::Audio)),
    };
    TOOLS.iter().copied().filter(|t| fits(t)).collect()
}

/// «a.tar.gz» → «a»
fn bare(p: &Path) -> String {
    let s = p.file_stem().unwrap_or(p.as_os_str());
    let s = if LAYER.contains(&ext(p).as_str()) { Path::new(s).file_stem().unwrap_or(s) } else { s };
    s.to_string_lossy().into_owned()
}

// ── очистить ────────────────────────────────────────────────────────────────

/// что сказано в метках видео или звука; второе — есть ли дорожка звука
fn labels(k: Kind, src: &Path) -> Result<(Found, bool), String> {
    let b = ask("format_tags:stream=codec_type,codec_tag_string:stream_tags:stream_disposition=attached_pic:chapter=id", k, src)?;
    let v: serde_json::Value = serde_json::from_slice(&b).map_err(|_| String::new())?;
    let tags = |v: &serde_json::Value| v["tags"].as_object().into_iter().flatten().fold(0, |a, (k, v)| a | scour::tag(k, v.as_str().unwrap_or("")));
    let mut found = tags(&v["format"]);
    let mut sound = false;
    for s in v["streams"].as_array().into_iter().flatten() {
        found |= tags(s);
        match s["codec_type"].as_str() {
            Some("audio") => sound = true,
            Some("subtitle") => {}
            Some("video") if s["disposition"]["attached_pic"].as_i64() != Some(1) => {}
            // камеры пишут путь и повороты отдельной дорожкой
            Some("data") if matches!(s["codec_tag_string"].as_str(), Some("gpmd" | "camm" | "djmd" | "rtmd")) => found |= scour::PLACE,
            _ => found |= scour::OTHER,
        }
    }
    if v["chapters"].as_array().is_some_and(|c| !c.is_empty()) {
        found |= scour::OTHER;
    }
    Ok((found, sound))
}

/// что файл расскажет о хозяине, если его отправить: ошибка — значит, ничего не узнали
pub fn peek(p: &Path, k: Kind) -> Found {
    if !PURE.contains(&ext(p).as_str()) {
        return if COPY.contains(&ext(p).as_str()) { labels(k, p).map_or(0, |l| l.0) } else { 0 };
    }
    let small = std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= BIG / 4);
    std::fs::read(p).ok().filter(|_| small).and_then(|b| scour::image(&b)).map_or(0, |r| r.1)
}

/// имя без даты и номера кадра
fn nameless(k: Kind) -> String {
    use std::hash::{BuildHasher, Hasher};
    let n = std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{}-{:06x}", match k { Kind::Image => "image", Kind::Audio => "audio", _ => "video" }, n & 0xff_ffff)
}

impl Job<'_> {
    /// новый файл без сведений; None — он и так чист
    pub fn clean(&self, i: usize, src: &Path, nest: &Path) -> Result<Option<(PathBuf, Found)>, String> {
        let (k, e) = (kind_of(src), ext(src));
        let out = nest.join(format!("out.{e}"));
        let left = || tr("убралось не всё, файл не тронут").to_string();
        if PURE.contains(&e.as_str()) {
            if std::fs::metadata(src).map_err(|e| e.to_string())?.len() > BIG {
                return Err(tr("слишком большая картинка").into());
            }
            let b = std::fs::read(src).map_err(|e| e.to_string())?;
            let (new, found) = scour::image(&b).ok_or_else(|| tr("файл повреждён или это не картинка").to_string())?;
            drop(b);
            if found == 0 {
                return Ok(None);
            }
            // обещали чистое — проверили
            if scour::image(&new).is_none_or(|r| r.1 != 0) {
                return Err(left());
            }
            std::fs::write(&out, new).map_err(|e| e.to_string())?;
            return Ok(Some((out, found)));
        }
        let (found, sound) = labels(k, src)?;
        let mute = self.o.mute && sound && k == Kind::Video;
        if found == 0 && !mute {
            return Ok(None);
        }
        let mut a: Vec<std::ffi::OsString> = input(k, src).into_iter().map(Into::into).collect();
        a.extend(["-i".into(), url(src)]);
        // только сами дорожки: данные камеры, вложения и обложки остаются за бортом
        let maps: &[&str] = match k {
            Kind::Audio => &["-map", "0:a"],
            _ if mute => &["-map", "0:V", "-map", "0:s?"],
            _ => &["-map", "0:V", "-map", "0:a?", "-map", "0:s?"],
        };
        a.extend(maps.iter().map(|s| (*s).into()));
        a.extend(["-c", "copy", "-map_metadata", "-1", "-map_chapters", "-1", "-fflags", "+bitexact", "-flags", "+bitexact"].map(Into::into));
        if matches!(e.as_str(), "mp4" | "m4v" | "mov" | "m4a") {
            a.extend(["-movflags", "+faststart"].map(Into::into));
        }
        a.push(url(&out));
        let secs = self.probe(k, src)?.secs;
        self.ffmpeg(i, nest, &a, secs, (0, 1000))?;
        if labels(k, &out)?.0 & (scour::TELLS | scour::DATE) != 0 {
            return Err(left());
        }
        Ok(Some((out, found)))
    }

    /// имя чистого файла
    pub fn clean_name(&self, src: &Path) -> String {
        if self.o.anon { nameless(if ext(src) == "gif" { Kind::Image } else { kind_of(src) }) } else { format!("{}-clean", src.file_stem().unwrap_or_default().to_string_lossy()) }
    }

    // ── распаковать ─────────────────────────────────────────────────────────

    /// архив — в папку с его именем; если внутри одна вещь, достаётся она сама
    pub fn unpack(&self, i: usize, src: &Path, dir: &Path) -> Result<(PathBuf, u64, u64), String> {
        let nest = Nest::new(dir).map_err(|e| e.to_string())?;
        let all = nest.0.join("all");
        std::fs::create_dir(&all).map_err(|e| e.to_string())?;
        let mut c = Command::new("bsdtar");
        // пароль спросить негде: пустой, чтобы не ждал ответа с терминала
        c.args(["-x", "--no-same-owner", "--no-same-permissions", "--no-acls", "--no-xattrs", "--no-fflags", "--passphrase", "-"]);
        c.arg("-f").arg(src).arg("-C").arg(&all).current_dir(&nest.0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let ch = jail::lock_links(&mut c, &nest.0, room(dir)).spawn().map_err(|_| tr("нужен bsdtar (libarchive)").to_string())?;
        let before = std::fs::metadata(src).map_or(0, |m| m.len());
        tar_wait(ch, self.m, before, Some(dir), |k| self.part(i, k)).map_err(|why| if why.contains("assphrase") || why.contains("ncrypt") { tr("архив под паролем").into() } else { why })?;
        let mut inside = std::fs::read_dir(&all).map_err(|e| e.to_string())?.flatten();
        let (first, more) = (inside.next().ok_or_else(|| tr("архив пуст").to_string())?, inside.next().is_some());
        let after = total(std::slice::from_ref(&all));
        let out = if more {
            settle(&all, dir, &bare(src), "")?
        } else {
            let (p, name) = (first.path(), first.file_name());
            let name = Path::new(&name);
            let folder = first.file_type().is_ok_and(|t| t.is_dir());
            let tail = if folder { String::new() } else { name.extension().unwrap_or_default().to_string_lossy().into_owned() };
            let stem = if folder { name.as_os_str() } else { name.file_stem().unwrap_or(name.as_os_str()) };
            settle(&p, dir, &stem.to_string_lossy(), &tail)?
        };
        Ok((out, before, after))
    }

    // ── склеить ─────────────────────────────────────────────────────────────

    /// who — на каком файле остановились
    fn join(&self, files: &[PathBuf], nest: &Path, who: &Cell<usize>) -> Result<PathBuf, String> {
        let o = self.o;
        let film = files.iter().all(|f| kind_of(f) == Kind::Video);
        let mut l = vec![];
        for (i, f) in files.iter().enumerate() {
            who.set(i);
            if self.m.stopped() {
                return Err(String::new());
            }
            let p = self.probe(kind_of(f), f)?;
            if film && (p.w <= 0 || p.h <= 0) {
                return Err(tr("в файле нет видео").into());
            }
            if !film && !p.audio {
                return Err(tr("в файле нет звука").into());
            }
            l.push(p);
        }
        let first = l.first().ok_or_else(String::new)?;
        let sound = l.iter().any(|p| p.audio) && !(film && o.mute);
        // без длины тишину не отмерить
        if let Some(i) = l.iter().position(|p| film && sound && !p.audio && p.secs <= 0.0) {
            who.set(i);
            return Err(tr("в файле нет звука").into());
        }
        let mut chain = String::new();
        if film {
            let (mut w, mut h) = if first.turned { (first.h, first.w) } else { (first.w, first.h) };
            let short = w.min(h);
            if o.side > 0 && short > o.side {
                (w, h) = ((w as i64 * o.side as i64 / short as i64) as i32, (h as i64 * o.side as i64 / short as i64) as i32);
            }
            let (w, h) = ((w / 2 * 2).max(2), (h / 2 * 2).max(2));
            let fps = if first.fps > 0.0 { first.fps.clamp(5.0, 60.0) } else { 30.0 };
            for i in 0..l.len() {
                // остальные — под кадр первого, с полями вместо растяжения
                chain += &format!("[{i}:V:0]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,pad={w}:{h}:-1:-1,setsar=1,fps={fps:.3},format=yuv420p[v{i}];");
            }
        }
        if sound {
            for (i, p) in l.iter().enumerate() {
                let same = "aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo";
                chain += &if p.audio { format!("[{i}:a:0]aresample=48000,{same}[a{i}];") } else { format!("anullsrc=r=48000:cl=stereo,atrim=duration={:.3},{same}[a{i}];", p.secs) };
            }
        }
        for i in 0..l.len() {
            chain += &format!("{}{}", if film { format!("[v{i}]") } else { String::new() }, if sound { format!("[a{i}]") } else { String::new() });
        }
        chain += &format!("concat=n={}:v={}:a={}{}{}", l.len(), film as u8, sound as u8, if film { "[v]" } else { "" }, if sound { "[a]" } else { "" });
        let fmt = if film { "mp4".to_string() } else { Some(ext(&files[0])).filter(|e| AUDIO.contains(&e.as_str())).unwrap_or("m4a".into()) };
        let threads = cores(&o.power).to_string();
        let mut a: Vec<std::ffi::OsString> = vec!["-filter_complex_threads".into(), threads.clone().into()];
        for f in files {
            a.extend(input(kind_of(f), f).into_iter().map(Into::into));
            a.extend(["-i".into(), url(f)]);
        }
        a.extend(["-filter_complex".into(), chain.into()]);
        let as_fmt = Opts { fmt: fmt.clone(), ..o.clone() };
        if film {
            a.extend(["-map", "[v]", "-c:v", "libx264", "-preset", "medium", "-crf", pick(&o.quality, "28", "23", "18"), "-movflags", "+faststart"].map(Into::into));
            if sound {
                a.extend(["-map", "[a]", "-c:a", "aac", "-b:a", pick(&o.quality, "96k", "128k", "192k")].map(Into::into));
            }
        } else {
            a.extend(["-map", "[a]"].map(Into::into));
            // первые три ключа — выбор дорожки, здесь она уже собрана
            a.extend(audio_args(&as_fmt).into_iter().skip(3).map(Into::into));
        }
        // метки первого файла чужие для целого
        a.extend(["-map_metadata", "-1", "-map_chapters", "-1", "-threads", &threads].map(Into::into));
        let out = nest.join(format!("out.{fmt}"));
        a.push(url(&out));
        self.ffmpeg(0, nest, &a, l.iter().map(|p| p.secs).sum(), (0, 1000))?;
        Ok(out)
    }

    // ── pdf ─────────────────────────────────────────────────────────────────

    /// страница: jpeg, готовый лечь в pdf
    fn page(&self, i: usize, src: &Path, to: &Path, nest: &Path, threads: usize) -> Result<(), String> {
        // снятое jpeg-ом и лежащее прямо кладётся как есть, без второго сжатия
        if self.o.quality == "high" && self.o.side == 0 && matches!(ext(src).as_str(), "jpg" | "jpeg" | "jpe" | "jfif") && std::fs::metadata(src).is_ok_and(|m| m.len() <= BIG) {
            let b = std::fs::read(src).map_err(|e| e.to_string())?;
            if let Some((b, _)) = scour::image(&b).filter(|(b, _)| scour::upright(b) && scour::jpeg_size(b).is_some_and(|s| matches!(s.2, 1 | 3))) {
                return std::fs::write(to, b).map_err(|e| e.to_string());
            }
        }
        let own = Nest::new(nest).map_err(|e| e.to_string())?;
        let tmp = self.convert(i, src, &own.0, threads)?;
        std::fs::rename(tmp, to).map_err(|e| e.to_string())
    }
}

/// pdf из одних картинок: каждая — своя страница по ширине листа, без полей и без сведений об авторе
fn bind(pages: &[PathBuf], out: &Path) -> Result<(), String> {
    struct Pen<W: Write> {
        w: W,
        at: u64,
    }
    impl<W: Write> Pen<W> {
        fn put(&mut self, b: &[u8]) -> std::io::Result<()> {
            self.at += b.len() as u64;
            self.w.write_all(b)
        }
    }
    let go = || -> std::io::Result<()> {
        let mut p = Pen { w: std::io::BufWriter::new(std::fs::File::create(out)?), at: 0 };
        p.put(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
        let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
        let mut at = vec![p.at];
        p.put(b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n")?;
        at.push(p.at);
        p.put(format!("2 0 obj\n<</Type/Pages/Count {}/Kids[{}]>>\nendobj\n", pages.len(), kids.join(" ")).as_bytes())?;
        for (i, page) in pages.iter().enumerate() {
            let b = std::fs::read(page)?;
            let (w, h, n) = scour::jpeg_size(&b).ok_or(std::io::ErrorKind::InvalidData)?;
            // длинная сторона листа A4 — 842 точки
            let k = 842.0 / w.max(h) as f64;
            let (pw, ph) = ((w as f64 * k).max(1.0), (h as f64 * k).max(1.0));
            let id = 3 + i * 3;
            at.push(p.at);
            p.put(format!("{id} 0 obj\n<</Type/Page/Parent 2 0 R/MediaBox[0 0 {pw:.2} {ph:.2}]/Resources<</XObject<</I {} 0 R>>>>/Contents {} 0 R>>\nendobj\n", id + 2, id + 1).as_bytes())?;
            let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /I Do Q");
            at.push(p.at);
            p.put(format!("{} 0 obj\n<</Length {}>>\nstream\n{draw}\nendstream\nendobj\n", id + 1, draw.len()).as_bytes())?;
            at.push(p.at);
            let paint = if n == 1 { "Gray" } else { "RGB" };
            p.put(format!("{} 0 obj\n<</Type/XObject/Subtype/Image/Width {w}/Height {h}/BitsPerComponent 8/ColorSpace/Device{paint}/Filter/DCTDecode/Length {}>>\nstream\n", id + 2, b.len()).as_bytes())?;
            p.put(&b)?;
            p.put(b"\nendstream\nendobj\n")?;
        }
        let table = p.at;
        p.put(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).as_bytes())?;
        for a in &at {
            p.put(format!("{a:010} 00000 n \n").as_bytes())?;
        }
        p.put(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n", at.len() + 1).as_bytes())?;
        p.w.flush()
    };
    go().map_err(|e| e.to_string())
}

/// из многих — один: pdf или склейка
pub fn whole(files: &[PathBuf], o: &Opts, m: &Meter) -> Done {
    let mut d = Done::default();
    let parts = parts(if o.fmt == "pdf" { files.len() } else { 1 });
    let who = Cell::new(0);
    let mut go = || -> Result<(), String> {
        let first = files.first().ok_or_else(String::new)?;
        let dir = target(first, o);
        sweep(&dir);
        let nest = Nest::new(&dir).map_err(|e| e.to_string())?;
        let stem = first.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let (tmp, stem, tail) = if o.fmt == "join" {
            let tmp = Job { o, m, parts: &parts }.join(files, &nest.0, &who)?;
            let tail = ext(&tmp);
            d.from = files.to_vec();
            (tmp, format!("{stem}-joined"), tail)
        } else {
            let as_jpg = Opts { fmt: "jpg".into(), strip: true, ..o.clone() };
            let job = Job { o: &as_jpg, m, parts: &parts };
            let all = cores(&o.power);
            let wide = all.min(files.len()).clamp(1, 8);
            let name = |i: usize| nest.0.join(format!("page-{i}.jpg"));
            let l = lanes(files.len(), wide, m, |i| {
                let r = job.page(i, &files[i], &name(i), &nest.0, (all / wide).max(1));
                job.part(i, 1000);
                r
            });
            if m.stopped() {
                return Err(String::new());
            }
            let mut pages = vec![];
            for (i, r) in l {
                match r {
                    Ok(()) => {
                        pages.push(name(i));
                        d.from.push(files[i].clone());
                    }
                    Err(e) => d.failed.push((name_of(&files[i]), e)),
                }
            }
            if pages.is_empty() {
                return Ok(());
            }
            let tmp = nest.0.join("out.pdf");
            bind(&pages, &tmp)?;
            (tmp, stem, "pdf".into())
        };
        d.before = total(&d.from);
        d.after = std::fs::metadata(&tmp).map_or(0, |m| m.len());
        d.out.push(settle(&tmp, &dir, &stem, &tail)?);
        Ok(())
    };
    let r = go();
    d.cancelled = m.stopped() && d.out.is_empty();
    if let Err(e) = r {
        if !d.cancelled {
            d.failed.push((files.get(who.get()).map(|p| name_of(p)).unwrap_or_default(), e));
        }
    }
    if d.out.is_empty() {
        d.from.clear();
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::squeeze::tests::{dir, ff, opts};

    fn left(d: &Path) -> usize {
        std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with('.')).count()
    }

    fn one(f: &Path, o: &Opts) -> Done {
        run(&[f.to_path_buf()], o, &Meter::default())
    }

    #[test]
    fn tools_fit_the_files() {
        let t = |l: &[(&str, Kind)]| tools(l.iter().map(|(n, k)| (Path::new(*n), *k)));
        use Kind::*;
        assert_eq!(t(&[("a.jpg", Image)]), ["clean", "pdf"]);
        assert_eq!(t(&[("a.jpg", Image), ("b.mp4", Video)]), ["clean"]);
        assert_eq!(t(&[("a.tif", Image)]), ["pdf"]);
        assert_eq!(t(&[("a.mp4", Video), ("b.gif", Video)]), ["clean"]);
        assert_eq!(t(&[("a.mp3", Audio), ("b.wma", Audio)]), ["join"]);
        assert_eq!(t(&[("a.tar.gz", Pack), ("b.ZIP", Pack)]), ["unpack"]);
        assert!(t(&[("a.gz", Pack)]).is_empty() && t(&[("a.zip", Pack), ("b.txt", Pack)]).is_empty() && t(&[]).is_empty());
        assert_eq!((bare(Path::new("a.b.tar.gz")).as_str(), bare(Path::new("a.b.zip")).as_str()), ("a.b", "a.b"));
    }

    /// видео без перекодирования: место, дорожка камеры и главы ушли, поворот и сами кадры остались
    #[test]
    fn video_cleans_without_loss() {
        if !able().contains(&"mp4") {
            return;
        }
        let d = dir("clean");
        let (raw, src) = (d.join("raw.mp4"), d.join("PXL_20261228.mp4"));
        assert!(ff(&["-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=1", "-f", "lavfi", "-i", "sine=d=1", "-c:v", "libx264", "-c:a", "aac"], &raw));
        std::fs::write(d.join("m.txt"), ";FFMETADATA1\nartist=Ann\n[CHAPTER]\nTIMEBASE=1/1\nSTART=0\nEND=1\ntitle=home\n").unwrap();
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-nostdin", "-display_rotation", "90", "-i"]).arg(&raw).arg("-i").arg(d.join("m.txt"));
        assert!(c.args(["-map", "0", "-c", "copy", "-map_metadata", "1", "-map_chapters", "1", "-metadata", "location=+55.75+037.61/", "-metadata", "creation_time=2026-12-28T10:00:00Z", "-metadata:s:a", "title=voice"]).arg(&src).status().unwrap().success());
        let peeked = peek(&src, Kind::Video);
        assert_eq!(peeked & (scour::PLACE | scour::AUTHOR | scour::DATE), scour::PLACE | scour::AUTHOR | scour::DATE);
        let r = one(&src, &opts("clean"));
        assert_eq!((&r.failed, r.found & peeked), (&vec![], peeked));
        assert_eq!(r.out, [d.join("PXL_20261228-clean.mp4")]);
        let b = std::fs::read(&r.out[0]).unwrap();
        for w in ["+55.75", "Ann", "voice", "home"] {
            assert!(!b.windows(w.len()).any(|x| x == w.as_bytes()), "{w}");
        }
        let (m, o) = (Meter::default(), opts("clean"));
        let job = Job { o: &o, m: &m, parts: &[] };
        assert!(job.probe(Kind::Video, &r.out[0]).unwrap().turned);
        let sum = |p: &Path| Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-map", "0:v", "-map", "0:a", "-c", "copy", "-f", "streamhash", "-"]).output().unwrap().stdout;
        assert!(sum(&src) == sum(&r.out[0]) && !sum(&src).is_empty());
        // второй раз убирать нечего; со «без звука» дело находится
        let again = one(&r.out[0], &o);
        assert_eq!((again.kept, again.out.len(), again.failed.len()), (1, 0, 0));
        let r = one(&r.out[0], &Opts { mute: true, anon: true, ..o.clone() });
        assert_eq!((r.out.len(), r.found), (1, 0), "{r:?}");
        assert!(r.out[0].file_name().unwrap().to_string_lossy().starts_with("video-") && !job.probe(Kind::Video, &r.out[0]).unwrap().audio);
        // у звука метки бывают на самой дорожке
        for e in ["mp3", "opus", "flac", "m4a"] {
            let s = d.join(format!("s.{e}"));
            assert!(ff(&["-f", "lavfi", "-i", "sine=d=1", "-metadata", "artist=Ann", "-metadata", "title=home"], &s));
            let r = one(&s, &o);
            assert!(r.out.len() == 1 && r.found & scour::AUTHOR != 0, "{e}: {r:?}");
            assert_eq!(peek(&r.out[0], Kind::Audio), 0, "{e}");
        }
        assert_eq!(left(&d), 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// настоящие картинки: после чистки точки те же
    #[test]
    fn pictures_keep_every_dot() {
        let have = able();
        if !have.contains(&"jpg") {
            return;
        }
        let d = dir("dots");
        let dots = |p: &Path| Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"]).output().unwrap().stdout;
        for e in ["jpg", "png", "webp", "gif", "avif", "jxl"].iter().filter(|e| **e == "gif" || have.contains(*e)) {
            let p = d.join(format!("a.{e}"));
            let still: &[&str] = if matches!(*e, "gif" | "webp") { &[] } else { &["-update", "1"] };
            assert!(ff(&[&["-f", "lavfi", "-i", "testsrc2=s=160x120", "-frames:v", "1", "-metadata", "comment=home"], still].concat(), &p), "{e}");
            // хвост после конца: так прячут второй снимок
            if !matches!(*e, "avif" | "jxl") {
                let mut b = std::fs::read(&p).unwrap();
                b.extend(b"home");
                std::fs::write(&p, b).unwrap();
            }
            let r = one(&p, &opts("clean"));
            assert!(r.failed.is_empty(), "{e}: {r:?}");
            let q = r.out.first().unwrap_or(&p);
            assert_eq!(dots(&p), dots(q), "{e}");
            assert!(!std::fs::read(q).unwrap().windows(4).any(|w| w == b"home"), "{e}");
        }
        std::fs::write(d.join("bad.jpg"), "не картинка").unwrap(); // i18n-ok
        let r = one(&d.join("bad.jpg"), &opts("clean"));
        assert_eq!((r.out.len(), r.failed.len(), left(&d)), (0, 1, 0));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn archives_open_and_stay_inside() {
        if !crate::proc::have("bsdtar") {
            return;
        }
        use std::os::unix::fs::{symlink, PermissionsExt};
        let d = dir("unpack");
        let from = d.join("from");
        std::fs::create_dir_all(from.join("shut")).unwrap();
        std::fs::write(from.join("a.txt"), "x".repeat(5000)).unwrap();
        std::fs::write(from.join("shut/b"), "y").unwrap();
        symlink("a.txt", from.join("l")).unwrap();
        std::fs::set_permissions(from.join("shut"), PermissionsExt::from_mode(0o555)).unwrap();
        let tar = |out: &str, args: &[&str]| {
            assert!(Command::new("bsdtar").current_dir(&d).args(["-a", "-cf", out]).args(args).status().unwrap().success());
            d.join(out)
        };
        // несколько вещей — в папку с именем архива, второй раз — рядом
        let r = one(&tar("many.tar.gz", &["-C", "from", "a.txt", "shut", "l"]), &opts("unpack"));
        assert_eq!((&r.failed, &r.out), (&vec![], &vec![d.join("many")]));
        assert!(std::fs::read(d.join("many/l")).unwrap().len() == 5000 && d.join("many/shut/b").exists());
        assert_eq!(one(&d.join("many.tar.gz"), &opts("unpack")).out, [d.join("many (2)")]);
        // одна вещь — она сама, под своим именем
        assert_eq!(one(&tar("one.zip", &["-C", "from", "a.txt"]), &opts("unpack")).out, [d.join("a.txt")]);
        assert_eq!(one(&tar("dir.7z", &["from/shut"]), &opts("unpack")).out, [d.join("from (2)")]);
        // пароль, мусор, пустота: ошибка и ничего рядом
        let shut = tar("pass.zip", &["--options", "zip:encryption=aes256", "--passphrase", "secret", "from/a.txt"]);
        let r = one(&shut, &opts("unpack"));
        assert_eq!((r.out.len(), r.failed[0].1.as_str()), (0, tr("архив под паролем")));
        std::fs::write(d.join("bad.zip"), "мусор").unwrap(); // i18n-ok
        assert_eq!(one(&d.join("bad.zip"), &opts("unpack")).failed.len(), 1);
        // ссылка наружу и запись сквозь неё
        let out = dir("unpack-out");
        symlink(&out, d.join("way")).unwrap();
        tar("evil.tar", &["way"]);
        std::fs::remove_file(d.join("way")).unwrap();
        std::fs::create_dir(d.join("way")).unwrap();
        std::fs::write(d.join("way/in"), "z").unwrap();
        assert!(Command::new("bsdtar").current_dir(&d).args(["-rf", "evil.tar", "way/in"]).status().unwrap().success());
        let _ = one(&d.join("evil.tar"), &opts("unpack"));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
        assert_eq!(left(&d), 0);
        for p in ["from/shut", "many/shut", "many (2)/shut", "from (2)/shut"] {
            let _ = std::fs::set_permissions(d.join(p), PermissionsExt::from_mode(0o755));
        }
        std::fs::remove_dir_all(d).unwrap();
        std::fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn pictures_become_pages() {
        if !able().contains(&"pdf") {
            return;
        }
        let d = dir("pdf");
        let l = [d.join("a.png"), d.join("b.jpg"), d.join("bad.png")];
        assert!(ff(&["-f", "lavfi", "-i", "testsrc2=s=400x200", "-frames:v", "1", "-update", "1"], &l[0]));
        assert!(ff(&["-f", "lavfi", "-i", "testsrc2=s=100x300,format=gray", "-frames:v", "1", "-update", "1"], &l[1]));
        std::fs::write(&l[2], "x").unwrap();
        for q in ["normal", "high"] {
            let r = run(&l, &Opts { quality: q.into(), ..opts("pdf") }, &Meter::default());
            assert_eq!((r.out.len(), r.failed.len(), r.from.len()), (1, 1, 2), "{r:?}");
            let b = std::fs::read(&r.out[0]).unwrap();
            let s = String::from_utf8_lossy(&b);
            assert!(s.contains("/Count 2/") && s.contains("[0 0 842.00 421.00]") && s.contains("[0 0 280.67 842.00]"));
            // таблица указывает на сами предметы
            let at: usize = s.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
            let table = std::str::from_utf8(&b[at..]).unwrap();
            for (i, l) in table.lines().skip(3).take_while(|l| l.ends_with("n ")).enumerate() {
                let p: usize = l[..10].parse().unwrap();
                assert!(b[p..].starts_with(format!("{} 0 obj", i + 1).as_bytes()));
            }
            if crate::proc::have("pdftoppm") {
                let o = Command::new("pdftoppm").args(["-r", "20", "-png"]).arg(&r.out[0]).arg(d.join(format!("p-{q}"))).output().unwrap();
                assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
                assert!(d.join(format!("p-{q}-2.png")).exists());
            }
        }
        assert_eq!(left(&d), 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// ролики разного размера, один без звука, и песни разных видов
    #[test]
    fn clips_join() {
        if !able().contains(&"join") {
            return;
        }
        let d = dir("join");
        let (a, b, c) = (d.join("a.mp4"), d.join("b.mkv"), d.join("c.png.mp4"));
        assert!(ff(&["-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=1", "-f", "lavfi", "-i", "sine=d=1"], &a));
        assert!(ff(&["-f", "lavfi", "-i", "testsrc2=s=200x400:r=12:d=1"], &b));
        let (m, o) = (Meter::default(), opts("join"));
        let r = run(&[a.clone(), b.clone()], &o, &m);
        assert_eq!((&r.failed, &r.out), (&vec![], &vec![d.join("a-joined.mp4")]));
        let p = Job { o: &o, m: &m, parts: &[] }.probe(Kind::Video, &r.out[0]).unwrap();
        assert!((p.w, p.h, p.audio) == (320, 240, true) && (p.secs - 2.0).abs() < 0.25, "{}", p.secs);
        // виноват тот, на ком остановились
        std::fs::write(&c, "x").unwrap();
        let r = run(&[a, c], &o, &m);
        assert_eq!((r.out.len(), r.failed[0].0.as_str()), (0, "c.png.mp4"));
        let (x, y) = (d.join("x.mp3"), d.join("y.flac"));
        assert!(ff(&["-f", "lavfi", "-i", "sine=d=1"], &x) && ff(&["-f", "lavfi", "-i", "sine=d=2:r=22050"], &y));
        for (l, e) in [([&x, &y], "mp3"), ([&y, &x], "flac")] {
            let r = run(&l.map(|p| p.clone()), &o, &m);
            assert!(r.out.len() == 1 && ext(&r.out[0]) == e, "{r:?}");
            assert!((Job { o: &o, m: &m, parts: &[] }.probe(Kind::Audio, &r.out[0]).unwrap().secs - 3.0).abs() < 0.2);
        }
        assert_eq!(left(&d), 0);
        std::fs::remove_dir_all(d).unwrap();
    }
}
