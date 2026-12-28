// Полка для файлов, работа: чем стал файл (картинка, видео, звук, прочее), команды ffmpeg и bsdtar под выбранный
// формат и сжатие, очередь, ход дела, отмена. Каждая программа — в клетке (jail.rs), пишет в свою скрытую папку
// рядом с итогом, готовое переименовывается без затирания чужого. Приёмы (очистить, распаковать, pdf, склеить) —
// в craft.rs, окно и бар — в shelf.rs.

use crate::jail;
use crate::scour::{self, Found};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    Image,
    Video,
    Audio,
    /// всё остальное и смесь: в архив
    #[default]
    Pack,
}

/// чем стать; первый — обычный
pub const IMAGE: &[&str] = &["webp", "jpg", "png", "avif", "jxl"];
pub const VIDEO: &[&str] = &["mp4", "webm", "gif", "mp3"];
pub const AUDIO: &[&str] = &["mp3", "opus", "m4a", "flac", "wav"];
pub const PACK: &[&str] = &["zip", "7z", "tar.zst", "tar.xz"];

/// разборщики ffmpeg, которым открыт путь: плейлисты (hls, dash, concat) сюда не входят — они читают другие файлы
const DEMUX: &str = "mov,matroska,avi,flv,mpegts,mpeg,mpegvideo,asf,ogg,gif,mp3,wav,flac,aac,h264,hevc,ivf,aiff,ape,wv,caf,amr,dv,rm,w64,tta,au";
const IMG: &[&str] = &["png", "jpg", "jpeg", "jpe", "jfif", "webp", "bmp", "tif", "tiff", "avif", "heic", "heif", "jxl", "qoi", "tga", "ppm"];
const VID: &[&str] = &["mp4", "m4v", "mkv", "webm", "mov", "avi", "flv", "wmv", "mpg", "mpeg", "ts", "m2ts", "mts", "ogv", "3gp", "gif"];
const SND: &[&str] = &["mp3", "opus", "ogg", "oga", "m4a", "aac", "flac", "wav", "aif", "aiff", "wma", "ape", "wv", "caf", "amr"];
/// уже сжатое: второй раз не ужмётся, только время уйдёт
const DENSE: &[&str] = &["zip", "7z", "rar", "gz", "xz", "zst", "bz2", "lz4", "apk", "jar", "deb", "rpm", "docx", "xlsx", "pptx", "odt", "epub", "pdf"];

pub fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn kind_of(p: &Path) -> Kind {
    if p.is_file() { by_name(p) } else { Kind::Pack }
}

pub fn by_name(p: &Path) -> Kind {
    match ext(p).as_str() {
        e if IMG.contains(&e) => Kind::Image,
        e if VID.contains(&e) => Kind::Video,
        e if SND.contains(&e) => Kind::Audio,
        _ => Kind::Pack,
    }
}

/// общий вид группы: разное вместе — в архив
pub fn kind_all(mut it: impl Iterator<Item = Kind>) -> Kind {
    let first = it.next().unwrap_or_default();
    if it.all(|k| k == first) { first } else { Kind::Pack }
}

pub fn formats(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Image => IMAGE,
        Kind::Video => VIDEO,
        Kind::Audio => AUDIO,
        Kind::Pack => PACK,
    }
}

/// выбор на карточке
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Opts {
    pub fmt: String,
    /// small, normal, high
    pub quality: String,
    /// длинная сторона картинки или высота видео; 0 — как есть
    pub side: i32,
    /// уложиться в столько мегабайт (видео); 0 — не важно
    pub fit: i32,
    pub mute: bool,
    /// убрать сведения: место съёмки, камеру, автора
    pub strip: bool,
    /// чистому файлу — имя без даты и номера кадра
    pub anon: bool,
    /// ширина и частота гифки
    pub gif_w: i32,
    pub gif_fps: i32,
    /// доля процессора: quiet, normal, full
    pub power: String,
    /// папка итога; None — рядом с исходным
    pub dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub out: Vec<PathBuf>,
    /// исходные, у которых вышел новый файл
    pub from: Vec<PathBuf>,
    pub before: u64,
    pub after: u64,
    /// меньше не стало — оставлен исходный
    pub kept: usize,
    /// что убрано при чистке
    pub found: Found,
    /// имя и причина
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

/// ход дела: читает шелл, пишет нить
#[derive(Default)]
pub struct Meter {
    /// 0..=1000 по всей очереди
    pub permille: AtomicU64,
    pub done: AtomicUsize,
    pub stop: AtomicBool,
}

impl Meter {
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// что ffprobe сказал о файле
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub w: i32,
    pub h: i32,
    pub fps: f64,
    pub secs: f64,
    pub audio: bool,
    pub alpha: bool,
    /// лежит на боку: ширина и высота на экране поменяются местами
    pub turned: bool,
}

fn parse_probe(b: &[u8]) -> Option<Probe> {
    let v: serde_json::Value = serde_json::from_slice(b).ok()?;
    let mut p = Probe { secs: v["format"]["duration"].as_str().and_then(|s| s.parse().ok()).filter(|d: &f64| d.is_finite() && *d > 0.0).unwrap_or(0.0), ..Default::default() };
    for s in v["streams"].as_array()? {
        match s["codec_type"].as_str() {
            Some("audio") => p.audio = true,
            // обложка песни — не видео
            Some("video") if p.w == 0 && s["disposition"]["attached_pic"].as_i64() != Some(1) => {
                p.w = s["width"].as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(0);
                p.h = s["height"].as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(0);
                let f = s["pix_fmt"].as_str().unwrap_or("");
                p.alpha = f.contains("rgba") || f.contains("bgra") || f.contains("argb") || f.contains("abgr") || f.contains("gbrap") || f.starts_with("ya") || f.starts_with("yuva") || f == "pal8";
                let (a, b) = s["avg_frame_rate"].as_str().and_then(|r| r.split_once('/')).unwrap_or(("0", "1"));
                let (a, b): (f64, f64) = (a.parse().unwrap_or(0.0), b.parse().unwrap_or(1.0));
                p.fps = if a > 0.0 && b > 0.0 { a / b } else { 0.0 };
                p.turned = s["side_data_list"].as_array().into_iter().flatten().any(|d| d["rotation"].as_f64().is_some_and(|r| r.abs() % 180.0 > 45.0));
            }
            _ => {}
        }
    }
    Some(p)
}

pub fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// путь для ffmpeg: «file:» — чтобы имя с «-» в начале или «http:» осталось именем файла
pub fn url(p: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(p);
    s
}

/// ключи чтения: только файл, только известные форматы; у картинки «%» в имени — не шаблон
pub fn input(k: Kind, p: &Path) -> Vec<String> {
    let mut a = v(&["-protocol_whitelist", "file,pipe"]);
    match k {
        Kind::Image if !matches!(ext(p).as_str(), "avif" | "heic" | "heif") => a.extend(v(&["-f", "image2", "-pattern_type", "none"])),
        _ => a.extend(v(&["-format_whitelist", DEMUX])),
    }
    a
}

pub fn pick<'a>(q: &str, small: &'a str, normal: &'a str, high: &'a str) -> &'a str {
    match q {
        "small" => small,
        "high" => high,
        _ => normal,
    }
}

/// уменьшить картинку до длинной стороны side. Где длинная, решает сам фильтр: повёрнутое телефоном он
/// видит уже выпрямленным, а ffprobe — ещё лежащим
fn shrink(p: &Probe, side: i32) -> Option<String> {
    (side > 0 && p.w.max(p.h) > side).then(|| format!("scale='if(gte(iw,ih),{side},-1)':'if(gte(iw,ih),-1,{side})':flags=lanczos"))
}

/// ключи записи картинки
fn image_args(p: &Probe, o: &Opts) -> Vec<String> {
    let q = o.quality.as_str();
    let mut f: Vec<String> = shrink(p, o.side).into_iter().collect();
    let mut a = vec![];
    match o.fmt.as_str() {
        "jpg" => {
            if p.alpha {
                // прозрачного у jpeg нет: белый фон, а не чёрный
                f.push("format=rgba,split[c][d];[c]drawbox=c=white:t=fill:replace=1[w];[w][d]overlay=format=auto".into());
            }
            a = v(&["-c:v", "mjpeg", "-q:v", pick(q, "8", "4", "2"), "-huffman", "optimal", "-pix_fmt", pick(q, "yuvj420p", "yuvj420p", "yuvj444p")]);
        }
        "webp" => a = v(&["-c:v", "libwebp", "-q:v", pick(q, "62", "80", "93"), "-compression_level", "5"]),
        "png" => {
            if q == "small" {
                // 256 цветов из самой картинки с пиксельной сеткой полутонов: в 3–4 раза меньше
                f.push("split[c][d];[c]palettegen=reserve_transparent=1:stats_mode=single[p];[d][p]paletteuse=dither=sierra2_4a".into());
            }
            a = v(&["-c:v", "png", "-pred", "mixed", "-compression_level", "9"]);
        }
        "jxl" => a = v(&["-c:v", "libjxl", "-distance", pick(q, "2.6", "1.4", "0.6"), "-effort", "6"]),
        "avif" => {
            if p.alpha {
                // прозрачность в avif — второй поток из одной плоскости; серое без цвета умеет только libaom
                f.push("format=rgba,split[c][d];[d]alphaextract,setparams=colorspace=bt709[a];[c]format=yuv420p[v]".into());
                let mut a = vec!["-filter_complex".to_string(), format!("[0:v]{}", f.join(","))];
                a.extend(v(&["-map", "[v]", "-map", "[a]", "-c:v:0", "libsvtav1", "-crf:v:0", pick(q, "40", "32", "22"), "-preset:v:0", "6"]));
                a.extend(v(&["-c:v:1", "libaom-av1", "-crf:v:1", "24", "-cpu-used:v:1", "6", "-frames:v:0", "1", "-frames:v:1", "1"]));
                return a;
            }
            a = v(&["-c:v", "libsvtav1", "-crf", pick(q, "40", "32", "22"), "-preset", "6", "-pix_fmt", "yuv420p"]);
        }
        _ => {}
    }
    let mut all = v(&["-map", "0:v:0", "-frames:v", "1"]);
    if !f.is_empty() {
        all.extend(["-vf".to_string(), f.join(",")]);
    }
    all.append(&mut a);
    all
}

/// размер под битрейт: ниже ~0.045 бита на точку у h264 — каша, лучше меньше точек
fn fit_height(p: &Probe, kbit: f64, max_h: i32) -> i32 {
    let fps = if p.fps > 0.0 { p.fps.min(30.0) } else { 30.0 };
    let ratio = p.w.max(p.h) as f64 / p.w.min(p.h).max(1) as f64;
    let ok = |h: i32| kbit * 1000.0 / (h as f64 * h as f64 * ratio * fps) >= 0.045;
    [2160, 1440, 1080, 720, 540, 480, 360].into_iter().filter(|h| *h <= max_h).find(|h| ok(*h)).unwrap_or(max_h.min(270))
}

/// ключи записи видео; kbit — битрейт под нужный размер (два прохода)
fn video_args(p: &Probe, o: &Opts, kbit: Option<f64>) -> Vec<String> {
    let q = o.quality.as_str();
    // «720p» — это короткая сторона: снятое стоя не должно стать узкой полоской
    let short = p.w.min(p.h);
    let mut h = if o.side > 0 { short.min(o.side) } else { short };
    let mut f = vec![];
    if let Some(k) = kbit {
        h = fit_height(p, k, h);
        if p.fps > 31.0 {
            f.push("fps=30".to_string());
        }
    }
    // h264 берёт только чётные размеры
    let n = h / 2 * 2;
    f.push(if h < short { format!("scale='if(gte(iw,ih),-2,{n})':'if(gte(iw,ih),{n},-2)':flags=lanczos") } else { "scale=trunc(iw/2)*2:trunc(ih/2)*2".into() });
    let mut a = v(&["-map", "0:v:0", "-map", "0:a:0?", "-vf"]);
    a.push(f.join(","));
    if o.fmt == "webm" {
        a.extend(v(&["-c:v", "libsvtav1", "-preset", "8", "-pix_fmt", "yuv420p", "-crf", pick(q, "44", "35", "27")]));
    } else {
        a.extend(v(&["-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p"]));
        match kbit {
            Some(k) => a.extend(["-b:v".to_string(), format!("{k:.0}k")]),
            None => a.extend(v(&["-crf", pick(q, "28", "23", "18")])),
        }
        a.extend(v(&["-movflags", "+faststart"]));
    }
    if o.mute || !p.audio {
        a.push("-an".into());
    } else {
        let codec = if o.fmt == "webm" { "libopus" } else { "aac" };
        let rate = if kbit.is_some() { "96k" } else { pick(q, "96k", "128k", "192k") };
        a.extend(v(&["-c:a", codec, "-b:a", rate, "-ac", "2"]));
    }
    a
}

/// ключи звука (и звуковой дорожки видео)
pub fn audio_args(o: &Opts) -> Vec<String> {
    let q = o.quality.as_str();
    let mut a = v(&["-map", "0:a:0", "-vn"]);
    a.extend(match o.fmt.as_str() {
        "opus" => v(&["-c:a", "libopus", "-b:a", pick(q, "64k", "112k", "160k")]),
        "m4a" => v(&["-c:a", "aac", "-b:a", pick(q, "96k", "160k", "256k")]),
        "flac" => v(&["-c:a", "flac", "-compression_level", "8"]),
        "wav" => v(&["-c:a", "pcm_s16le"]),
        _ => v(&["-c:a", "libmp3lame", "-q:a", pick(q, "6", "3", "0")]),
    });
    a
}

fn gif_chain(p: &Probe, o: &Opts) -> String {
    let fps = if p.fps > 0.0 { (o.gif_fps as f64).min(p.fps) } else { o.gif_fps as f64 };
    let w = if o.gif_w > 0 { format!("'min({},iw)'", o.gif_w) } else { "iw".into() };
    format!("fps={fps:.3},scale={w}:-1:flags=lanczos")
}

/// битрейт картинки, чтобы secs секунд уложились в mb мегабайт; None — не уложить
fn fit_kbit(mb: i32, secs: f64, audio: bool) -> Option<f64> {
    // 3 % — на обёртку mp4 и промах кодировщика
    let all = mb as f64 * 8000.0 * 0.97 / secs.max(0.1);
    let k = all - if audio { 98.0 } else { 0.0 };
    (k >= 60.0).then_some(k.min(40_000.0))
}

pub fn cores(power: &str) -> usize {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get());
    match power {
        "quiet" => n / 4,
        "full" => n,
        _ => n / 2,
    }
    .max(1)
}

/// свободно на диске папки, без запаса в 256 МБ
pub fn room(dir: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return 0 };
    // SAFETY: структура обнулена и заполняется ядром, путь — строка с нулём
    let s = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) != 0 {
            return 0;
        }
        s
    };
    (s.f_bavail as u64).saturating_mul(s.f_frsize as u64).saturating_sub(256 << 20)
}

/// скрытая папка для недоделанного рядом с итогом; уходит вместе с собой
pub struct Nest(pub PathBuf);

impl Nest {
    pub fn new(dir: &Path) -> std::io::Result<Nest> {
        use std::os::unix::fs::DirBuilderExt;
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = dir.join(format!(".yami-shelf-{}-{n}", std::process::id()));
        std::fs::DirBuilder::new().mode(0o700).create(&p)?;
        Ok(Nest(p))
    }
}

impl Drop for Nest {
    fn drop(&mut self) {
        if std::fs::remove_dir_all(&self.0).is_err() {
            // в архиве бывают папки, закрытые на запись и от хозяина
            unlock(&self.0);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn unlock(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut left = vec![dir.to_path_buf()];
    while let Some(d) = left.pop() {
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
        left.extend(std::fs::read_dir(&d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()));
    }
}

/// брошенное прошлым шеллом (выключили посреди дела)
pub fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix(".yami-shelf-").and_then(|r| r.split('-').next()).and_then(|p| p.parse::<u32>().ok()) else { continue };
        if pid != std::process::id() && !Path::new(&format!("/proc/{pid}")).exists() && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// убить и дождаться
fn end(c: &mut Child) {
    let _ = c.kill();
    let _ = c.wait();
}

/// последняя толковая строка ошибок (не больше 4 КБ в памяти, сколько бы их ни было)
fn last_line(mut r: impl Read) -> String {
    let (mut keep, mut buf) = (vec![], [0u8; 4096]);
    while let Ok(n) = r.read(&mut buf) {
        if n == 0 {
            break;
        }
        keep.extend_from_slice(&buf[..n]);
        let cut = keep.len().saturating_sub(4096);
        keep.drain(..cut);
    }
    let s = String::from_utf8_lossy(&keep);
    // bsdtar прощается общей фразой, причина — строкой выше
    let l = s.lines().rev().find(|l| !l.trim().is_empty() && !l.contains("Error exit delayed")).unwrap_or("").trim();
    // «[png @ 0x55…] причина» → «причина»
    l.rsplit("] ").next().unwrap_or(l).chars().filter(|c| !c.is_control()).take(120).collect()
}

/// спросить ffprobe о файле: ответ — json
pub fn ask(what: &str, k: Kind, src: &Path) -> Result<Vec<u8>, String> {
    let mut c = Command::new("ffprobe");
    c.args(["-v", "error", "-of", "json", "-show_entries", what]);
    c.args(input(k, src)).arg("-i").arg(url(src)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut ch = jail::lock(&mut c, None, 0).spawn().map_err(|_| crate::i18n::tr("нужен ffmpeg").to_string())?;
    let err = ch.stderr.take().map(|e| std::thread::spawn(move || last_line(e)));
    let mut b = vec![];
    if let Some(o) = ch.stdout.take() {
        let _ = o.take(1 << 20).read_to_end(&mut b);
    }
    let ok = ch.wait().is_ok_and(|s| s.success());
    let why = err.and_then(|e| e.join().ok()).unwrap_or_default();
    if ok { Ok(b) } else { Err(why) }
}

pub struct Job<'a> {
    pub o: &'a Opts,
    pub m: &'a Meter,
    /// доля готового у каждого файла, тысячные
    pub parts: &'a [AtomicU64],
}

impl Job<'_> {
    pub fn part(&self, i: usize, permille: u64) {
        self.parts[i].store(permille.min(1000), Ordering::Relaxed);
        let sum: u64 = self.parts.iter().map(|p| p.load(Ordering::Relaxed)).sum();
        self.m.permille.store(sum / self.parts.len().max(1) as u64, Ordering::Relaxed);
    }

    /// ffmpeg до конца: ход — из `-progress`; from..to — тысячные этого прохода
    pub fn ffmpeg(&self, i: usize, nest: &Path, args: &[std::ffi::OsString], secs: f64, (from, to): (u64, u64)) -> Result<(), String> {
        let mut c = Command::new("ffmpeg");
        c.args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-nostats", "-progress", "pipe:1", "-stats_period", "0.2"]).args(args).current_dir(nest);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("SVT_LOG", "1");
        let mut ch = jail::lock(&mut c, Some(nest), room(nest)).spawn().map_err(|e| e.to_string())?;
        // память кончится — пусть ядро выберет его, а не окна
        let _ = std::fs::write(format!("/proc/{}/oom_score_adj", ch.id()), "700");
        let (Some(out), Some(err)) = (ch.stdout.take(), ch.stderr.take()) else {
            end(&mut ch);
            return Err(String::new());
        };
        let why = std::thread::spawn(move || last_line(err));
        for l in std::io::BufReader::new(out.take(16 << 20)).lines().map_while(Result::ok) {
            if self.m.stopped() {
                break;
            }
            if let Some(us) = l.strip_prefix("out_time_us=").and_then(|t| t.parse::<f64>().ok()).filter(|_| secs > 0.0) {
                let k = (us / 1e6 / secs).clamp(0.0, 1.0);
                self.part(i, from + (k * (to - from) as f64) as u64);
            }
        }
        if self.m.stopped() {
            end(&mut ch);
            let _ = why.join();
            return Err(String::new());
        }
        let ok = ch.wait().is_ok_and(|s| s.success());
        let why = why.join().unwrap_or_default();
        if ok { Ok(()) } else { Err(why) }
    }

    pub fn probe(&self, k: Kind, src: &Path) -> Result<Probe, String> {
        parse_probe(&ask("format=duration:stream=codec_type,width,height,pix_fmt,avg_frame_rate:stream_disposition=attached_pic:stream_side_data=rotation", k, src)?).ok_or_else(String::new)
    }

    /// один файл: готовое лежит в гнезде под этим именем
    pub fn convert(&self, i: usize, src: &Path, nest: &Path, threads: usize) -> Result<PathBuf, String> {
        let (k, o) = (kind_of(src), self.o);
        let p = self.probe(k, src)?;
        if p.w as i64 * p.h as i64 > 400_000_000 {
            return Err(crate::i18n::tr("слишком большая картинка").into());
        }
        let out = nest.join(format!("out.{}", o.fmt));
        let mut head: Vec<std::ffi::OsString> = vec!["-threads".into(), threads.to_string().into()];
        head.extend(input(k, src).into_iter().map(Into::into));
        head.extend(["-i".into(), url(src)]);
        // сведения о песне нужны всегда, у картинок и видео там место съёмки
        let meta: &[&str] = if o.strip && k != Kind::Audio { &["-map_metadata", "-1", "-map_chapters", "-1"] } else { &["-map_metadata", "0"] };
        let run = |args: Vec<String>, to: &Path, span: (u64, u64)| {
            let mut a = head.clone();
            a.extend(args.into_iter().map(Into::into));
            a.extend(meta.iter().map(|s| (*s).into()));
            a.extend(["-threads".into(), threads.to_string().into(), url(to)]);
            self.ffmpeg(i, nest, &a, p.secs, span)
        };
        let sound = AUDIO.contains(&o.fmt.as_str());
        match k {
            Kind::Image => {
                run(image_args(&p, o), &out, (0, 1000))?;
                if o.strip {
                    // часть сведений ffmpeg переносит мимо -map_metadata
                    let clean = std::fs::read(&out).ok().and_then(|b| scour::image(&b));
                    if let Some((c, 1..)) = clean {
                        std::fs::write(&out, c).map_err(|e| e.to_string())?;
                    }
                }
            }
            _ if sound => {
                if !p.audio {
                    return Err(crate::i18n::tr("в файле нет звука").into());
                }
                run(audio_args(o), &out, (0, 1000))?;
            }
            Kind::Video if p.w <= 0 || p.h <= 0 => return Err(crate::i18n::tr("в файле нет видео").into()),
            Kind::Video if o.fmt == "gif" => {
                // палитра и кадры двумя проходами: одним (split) ffmpeg держал бы в памяти всё видео
                let (pal, chain) = (nest.join("pal.png"), gif_chain(&p, o));
                run(vec!["-map".into(), "0:v:0".into(), "-vf".into(), format!("{chain},palettegen=stats_mode=diff"), "-frames:v".into(), "1".into()], &pal, (0, 400))?;
                let dither = pick(&o.quality, "none", "bayer:bayer_scale=4", "sierra2_4a");
                let mut a: Vec<String> = vec!["-i".into(), "file:pal.png".into(), "-filter_complex".into()];
                a.push(format!("[0:v:0]{chain}[x];[x][1:v]paletteuse=dither={dither}:diff_mode=rectangle"));
                run(a, &out, (400, 1000))?;
            }
            Kind::Video => match (o.fit, o.fmt.as_str()) {
                (mb @ 1.., "mp4") if p.secs > 0.0 => {
                    let far = || crate::i18n::tr("слишком длинное для такого размера").to_string();
                    let mut kbit = fit_kbit(mb, p.secs, p.audio && !o.mute).ok_or_else(far)?;
                    let limit = mb as u64 * 1_000_000;
                    for go in 0..3 {
                        let base = video_args(&p, o, Some(kbit));
                        let pass = |n: &str| v(&["-pass", n, "-passlogfile", "log"]);
                        let mut one = base.clone();
                        one.extend(pass("1"));
                        one.extend(v(&["-an", "-f", "mp4"]));
                        run(one, &nest.join("first.mp4"), (0, 450))?;
                        let mut two = base;
                        two.extend(pass("2"));
                        run(two, &out, (450, 1000))?;
                        let got = std::fs::metadata(&out).map_or(0, |m| m.len());
                        if got <= limit {
                            break;
                        }
                        if go == 2 {
                            return Err(far());
                        }
                        kbit *= limit as f64 / got as f64 * 0.95;
                    }
                }
                _ => run(video_args(&p, o, None), &out, (0, 1000))?,
            },
            _ => run(audio_args(o), &out, (0, 1000))?,
        }
        Ok(out)
    }
}

/// куда класть: выбранная папка, рядом с исходным, а если туда нельзя — «Загрузки»
pub fn target(src: &Path, o: &Opts) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let can = |d: &Path| std::ffi::CString::new(d.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK | libc::X_OK) == 0 }); // SAFETY: путь — строка с нулём
    if let Some(d) = &o.dir {
        let _ = std::fs::create_dir_all(d);
        if can(d) {
            return d.clone();
        }
    }
    match src.parent() {
        Some(d) if can(d) => d.to_path_buf(),
        _ => yami_px::paths::xdg_dir("DOWNLOAD").unwrap_or_else(yami_px::paths::home),
    }
}

/// готовое — на место под свободным именем «имя.webp», «имя (2).webp»…; ext пуст — папка или имя без точки
pub fn settle(tmp: &Path, dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    if let Ok(f) = std::fs::File::open(tmp) {
        let _ = f.sync_all();
    }
    for n in 1..1000 {
        let dot = if ext.is_empty() { "" } else { "." };
        let name = if n == 1 { format!("{stem}{dot}{ext}") } else { format!("{stem} ({n}){dot}{ext}") };
        let to = dir.join(name);
        match crate::fileops::rename_new(tmp, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err(crate::i18n::tr("нет свободного имени").into())
}

/// сколько всего байт (папки — со всем внутри) и есть ли что сжимать
fn weigh(files: &[PathBuf]) -> (u64, bool) {
    let (mut sum, mut loose, mut left, mut seen) = (0u64, 0u64, files.to_vec(), 0);
    while let Some(p) = left.pop() {
        seen += 1;
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.is_dir() && seen < 300_000 {
            left.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        } else if m.is_file() {
            sum += m.len();
            let e = ext(&p);
            let dense = [IMG, VID, SND, DENSE].iter().any(|l| l.contains(&e.as_str())) && !matches!(e.as_str(), "bmp" | "wav" | "tga" | "ppm" | "tif" | "tiff" | "aif" | "aiff");
            loose += if dense { 0 } else { m.len() };
        }
    }
    (sum, loose * 20 >= sum)
}

/// размер того, что бросили
pub fn total(files: &[PathBuf]) -> u64 {
    weigh(files).0
}

/// ближайшая общая папка
fn common(files: &[PathBuf]) -> Option<PathBuf> {
    let mut base = files.first()?.parent()?.to_path_buf();
    while !files.iter().all(|f| f.starts_with(&base) && f != &base) {
        base = base.parent()?.to_path_buf();
    }
    Some(base)
}

fn pack_args(o: &Opts, squeeze: bool) -> Vec<String> {
    let q = o.quality.as_str();
    let n = cores(&o.power);
    // без имени и номера пользователя: архив уходит к другим
    let mut a = v(&["-c", "--null", "-T", "-", "--uid", "0", "--gid", "0", "--uname", "", "--gname", ""]);
    let small = |s: &'static str, m, h| if squeeze { pick(q, s, m, h) } else { "1" };
    match o.fmt.as_str() {
        "7z" => a.extend(["--format".into(), "7zip".into(), "--options".into(), format!("7zip:compression-level={}", small("9", "6", "2"))]),
        "tar.zst" => a.extend(["--format".into(), "pax".into(), "--zstd".into(), "--options".into(), format!("zstd:compression-level={},zstd:threads={n}", small("19", "9", "3"))]),
        "tar.xz" => a.extend(["--format".into(), "pax".into(), "--xz".into(), "--options".into(), format!("xz:compression-level={},xz:threads={n}", small("9", "6", "2"))]),
        _ => {
            let zip = if squeeze { format!("zip:compression-level={}", small("9", "6", "2")) } else { "zip:compression=store".into() };
            a.extend(["--format".into(), "zip".into(), "--options".into(), format!("zip:hdrcharset=UTF-8,{zip}")]);
        }
    }
    a
}

/// дождаться bsdtar: ход — по прочитанному, стоп и кончившееся место (keep — чей диск беречь) его убивают
pub fn tar_wait(mut ch: Child, m: &Meter, sum: u64, keep: Option<&Path>, tick: impl Fn(u64)) -> Result<(), String> {
    let err = ch.stderr.take().map(|e| std::thread::spawn(move || last_line(e)));
    let io = format!("/proc/{}/io", ch.id());
    let mut full = false;
    let ok = loop {
        // архив-бомба: один файл держит предел клетки, а все вместе — остаток диска
        full = full || keep.is_some_and(|d| room(d) == 0);
        if m.stopped() || full {
            end(&mut ch);
            break false;
        }
        match ch.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) => {}
            Err(_) => break false,
        }
        // сколько прочитано, ядро знает само: разбирать вывод не надо
        let read = std::fs::read_to_string(&io).ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("rchar: ")?.parse::<u64>().ok())).unwrap_or(0);
        tick((read * 990 / sum.max(1)).min(990));
        std::thread::sleep(Duration::from_millis(80));
    };
    let why = err.and_then(|e| e.join().ok()).unwrap_or_default();
    match ok {
        true => Ok(()),
        _ if full => Err(crate::i18n::tr("не хватило места на диске").into()),
        _ => Err(why),
    }
}

/// всё — в один архив
fn pack(files: &[PathBuf], o: &Opts, m: &Meter) -> Result<(PathBuf, u64, u64), String> {
    use std::os::unix::ffi::OsStrExt;
    let first = files.first().ok_or_else(String::new)?;
    let base = common(files).ok_or_else(String::new)?;
    let dir = target(first, o);
    sweep(&dir);
    let nest = Nest::new(&dir).map_err(|e| e.to_string())?;
    let (sum, squeeze) = weigh(files);
    let mut c = Command::new("bsdtar");
    // читает из общей папки, пишет в гнездо
    let args = pack_args(o, squeeze);
    let tmp = nest.0.join("out");
    // 7z libarchive собирает через временный файл: ему — то же гнездо
    c.arg("-f").arg(&tmp).args(args).env("TMPDIR", &nest.0).current_dir(&base).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut ch = jail::lock(&mut c, Some(&nest.0), room(&dir)).spawn().map_err(|_| crate::i18n::tr("нужен bsdtar (libarchive)").to_string())?;
    let feed = ch.stdin.take();
    let names: Vec<u8> = files.iter().flat_map(|f| [f.strip_prefix(&base).unwrap_or(f).as_os_str().as_bytes(), &[0]].concat()).collect();
    let feed = std::thread::spawn(move || feed.map(|mut i| i.write_all(&names)));
    let r = tar_wait(ch, m, sum, None, |k| m.permille.store(k, Ordering::Relaxed));
    let _ = feed.join();
    r?;
    // один файл или папка — их имя, несколько — имя их папки
    let named = if files.len() == 1 { first.as_path() } else { base.as_path() };
    let stem = match named.file_name() {
        Some(n) if files.len() == 1 && first.is_file() => Path::new(n).file_stem().unwrap_or(n).to_string_lossy().into_owned(),
        Some(n) => n.to_string_lossy().into_owned(),
        None => "archive".into(),
    };
    let after = std::fs::metadata(&tmp).map_or(0, |m| m.len());
    Ok((settle(&tmp, &dir, &stem, &o.fmt)?, sum, after))
}

pub fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

pub fn parts(n: usize) -> Vec<AtomicU64> {
    (0..n).map(|_| AtomicU64::new(0)).collect()
}

/// n дел в wide нитей, ответы — по порядку; после «стоп» новые не начинаются
pub fn lanes<T: Send>(n: usize, wide: usize, m: &Meter, f: impl Fn(usize) -> T + Sync) -> Vec<(usize, T)> {
    let (next, res) = (AtomicUsize::new(0), Mutex::new(vec![]));
    std::thread::scope(|s| {
        for _ in 0..wide {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n || m.stopped() {
                    break;
                }
                let r = f(i);
                m.done.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut l) = res.lock() {
                    l.push((i, r));
                }
            });
        }
    });
    let mut l = res.into_inner().unwrap_or_default();
    l.sort_by_key(|r| r.0);
    l
}

/// сделать всё; зовётся в своей нити
pub fn run(files: &[PathBuf], o: &Opts, m: &Meter) -> Done {
    let mut d = Done::default();
    if PACK.contains(&o.fmt.as_str()) {
        match pack(files, o, m) {
            Ok((p, a, b)) => d = Done { out: vec![p], from: files.to_vec(), before: a, after: b, ..d },
            Err(_) if m.stopped() => d.cancelled = true,
            Err(e) => d.failed.push((files.first().map(|p| name_of(p)).unwrap_or_default(), e)),
        }
        return d;
    }
    if matches!(o.fmt.as_str(), "pdf" | "join") {
        return crate::craft::whole(files, o, m);
    }
    let parts = parts(files.len());
    let job = Job { o, m, parts: &parts };
    // картинки — по одной на ядро: у каждой своя короткая работа, а видео само займёт все ядра
    let all = cores(&o.power);
    let wide = if files.iter().all(|f| matches!(kind_of(f), Kind::Image | Kind::Audio)) { all.min(files.len()).clamp(1, 8) } else { 1 };
    let mut dirs: Vec<PathBuf> = files.iter().map(|f| target(f, o)).collect();
    dirs.sort();
    dirs.dedup();
    dirs.iter().for_each(|d| sweep(d));
    let l = lanes(files.len(), wide, m, |i| {
        let src = &files[i];
        let one = || -> Result<Option<(PathBuf, u64, u64, Found)>, String> {
            let dir = target(src, o);
            if o.fmt == "unpack" {
                return job.unpack(i, src, &dir).map(|(p, a, b)| Some((p, a, b, 0)));
            }
            let nest = Nest::new(&dir).map_err(|e| e.to_string())?;
            let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
            let a = size(src);
            if o.fmt == "clean" {
                let Some((tmp, found)) = job.clean(i, src, &nest.0)? else { return Ok(None) };
                let b = size(&tmp);
                return Ok(Some((settle(&tmp, &dir, &job.clean_name(src), &ext(src))?, a, b, found)));
            }
            let tmp = job.convert(i, src, &nest.0, (all / wide).max(1))?;
            let b = size(&tmp);
            // тот же формат без уменьшения не похудел — смысла в копии нет
            if b >= a && same(&ext(src), &o.fmt) {
                return Ok(None);
            }
            let stem = src.file_stem().unwrap_or_default().to_string_lossy();
            Ok(Some((settle(&tmp, &dir, &stem, &o.fmt)?, a, b, 0)))
        };
        let r = one();
        job.part(i, 1000);
        r
    });
    d.cancelled = m.stopped();
    for (i, r) in l {
        match r {
            Ok(Some((p, a, b, found))) => {
                d.found |= found;
                d.out.push(p);
                d.from.push(files[i].clone());
                d.before += a;
                d.after += b;
            }
            Ok(None) => d.kept += 1,
            Err(_) if d.cancelled => {}
            Err(e) => d.failed.push((name_of(&files[i]), e)),
        }
    }
    d
}

fn same(a: &str, b: &str) -> bool {
    a == b || (matches!(a, "jpeg" | "jpe" | "jfif") && b == "jpg")
}

/// что умеет здешний ffmpeg: форматы, которых он не запишет, на карточке погашены
pub fn able() -> Vec<&'static str> {
    let mut c = Command::new("ffmpeg");
    let list = c.args(["-hide_banner", "-v", "error", "-encoders"]).stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let has = |n: &str| list.lines().any(|l| l.split_whitespace().nth(1) == Some(n));
    let need = |f: &str| match f {
        "jpg" => has("mjpeg"),
        "webp" => has("libwebp"),
        "avif" => has("libsvtav1") && has("libaom-av1"),
        "webm" => has("libsvtav1"),
        "jxl" => has("libjxl"),
        "mp4" => has("libx264"),
        "mp3" => has("libmp3lame"),
        "opus" => has("libopus"),
        "m4a" => has("aac"),
        _ => !list.is_empty(),
    };
    let mut a: Vec<&'static str> = [IMAGE, VIDEO, AUDIO].concat().into_iter().filter(|f| need(f)).collect();
    if crate::proc::have("bsdtar") {
        a.extend(PACK);
        a.push("unpack");
    }
    // картинки чистятся и без ffmpeg
    a.push("clean");
    a.extend([("pdf", need("jpg")), ("join", need("mp4") && need("m4a"))].iter().filter(|t| t.1).map(|t| t.0));
    a
}

/// запустить; done зовётся из нити по окончании
pub fn start(files: Vec<PathBuf>, o: Opts, done: impl FnOnce(Done, Duration) + Send + 'static) -> Arc<Meter> {
    let m = Arc::new(Meter::default());
    let me = m.clone();
    std::thread::spawn(move || {
        let t = Instant::now();
        let d = run(&files, &o, &me);
        done(d, t.elapsed());
    });
    m
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn opts(fmt: &str) -> Opts {
        Opts { fmt: fmt.into(), quality: "normal".into(), strip: true, gif_w: 160, gif_fps: 8, power: "normal".into(), ..Default::default() }
    }

    pub fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yami-shelf-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub fn ff(args: &[&str], out: &Path) -> bool {
        Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y"]).args(args).arg(url(out)).status().is_ok_and(|s| s.success())
    }

    #[test]
    fn kinds_by_name() {
        let d = dir("kinds");
        let f = |n: &str| {
            std::fs::write(d.join(n), b"x").unwrap();
            d.join(n)
        };
        let (a, b, c) = (f("A.JPG"), f("b.mkv"), f("c.txt"));
        assert_eq!((kind_of(&a), kind_of(&b), kind_of(&c)), (Kind::Image, Kind::Video, Kind::Pack));
        std::fs::create_dir(d.join("dir.png")).unwrap();
        assert_eq!(kind_of(&d.join("dir.png")), Kind::Pack, "папка с именем картинки — всё равно папка"); // i18n-ok
        assert_eq!(kind_all([&a, &a].into_iter().map(|p| kind_of(p))), Kind::Image);
        assert_eq!(kind_all([&a, &b].into_iter().map(|p| kind_of(p))), Kind::Pack);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn playlists_are_not_opened() {
        for bad in ["hls", "concat", "dash", "image2", "lavfi", "sdp", "applehttp"] {
            assert!(!DEMUX.split(',').any(|d| d == bad));
        }
    }

    #[test]
    fn fits_the_size() {
        assert_eq!(fit_kbit(10, 100_000.0, true), None);
        let k = fit_kbit(10, 60.0, true).unwrap();
        assert!((k + 98.0) * 60.0 / 8.0 < 10_000.0);
        let p = Probe { w: 1920, h: 1080, fps: 60.0, secs: 60.0, audio: true, alpha: false, turned: false };
        assert!(fit_height(&p, k, 1080) < 1080 && fit_height(&p, 9000.0, 1080) == 1080);
    }

    #[test]
    fn common_folder() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(common(&[p("/a/b/c"), p("/a/b/d")]), Some(p("/a/b")));
        assert_eq!(common(&[p("/a/b/c"), p("/a/x/d")]), Some(p("/a")));
        assert_eq!(common(&[p("/a/b"), p("/a/b/d")]), Some(p("/a")));
        assert_eq!(common(&[p("/a"), p("/b")]), Some(p("/")));
    }

    /// каждая картинка во все форматы: меньше, без места съёмки, с тем же поворотом, без мусора рядом
    #[test]
    fn images_for_real() {
        let have = able();
        if !have.contains(&"jpg") {
            return;
        }
        let d = dir("img");
        // имя, похожее на шаблон и на ключ
        let src = d.join("-снимок %03d.jpg"); // i18n-ok
        assert!(ff(&["-f", "lavfi", "-i", "testsrc2=s=640x480", "-frames:v", "1", "-q:v", "2", "-update", "1"], &d.join("raw.jpg")));
        let raw = std::fs::read(d.join("raw.jpg")).unwrap();
        // поворот 6 и широта
        let mut t = b"Exif\0\0MM\0*\0\0\0\x08\0\x02\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\x88\x25\0\x04\0\0\0\x01\0\0\0\x26\0\0\0\0".to_vec();
        t.extend(b"\0\x01\0\x01\0\x02\0\0\0\x02N\0\0\0\0\0\0\0");
        let mut j = raw[..2].to_vec();
        j.extend([0xff, 0xe1]);
        j.extend((t.len() as u16 + 2).to_be_bytes());
        j.extend(&t);
        j.extend(&raw[2..]);
        std::fs::write(&src, j).unwrap();
        std::fs::remove_file(d.join("raw.jpg")).unwrap();
        for f in IMAGE.iter().filter(|f| have.contains(f)) {
            let (m, o) = (Meter::default(), Opts { side: 320, ..opts(f) });
            let r = run(std::slice::from_ref(&src), &o, &m);
            assert_eq!((r.out.len(), &r.failed), (1, &vec![]), "{f}");
            let b = std::fs::read(&r.out[0]).unwrap();
            assert!(!b.windows(4).any(|w| w == b"Exif" || w == b"eXIf"), "{f}: сведения остались"); // i18n-ok
            let job = Job { o: &o, m: &m, parts: &[] };
            let p = job.probe(Kind::Image, &r.out[0]).unwrap();
            assert_eq!((p.w, p.h), (240, 320), "{f}: повёрнута и уменьшена"); // i18n-ok
            assert_eq!(m.permille.load(Ordering::Relaxed), 1000);
        }
        assert_eq!(std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with('.')).count(), 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// прозрачное не чернеет; битое и чужое — ошибка, а не зависание
    #[test]
    fn alpha_and_junk() {
        let have = able();
        if !have.contains(&"jpg") {
            return;
        }
        let d = dir("alpha");
        let src = d.join("a.png");
        assert!(ff(&["-f", "lavfi", "-i", "color=c=red@0:s=64x64,format=rgba", "-frames:v", "1", "-update", "1"], &src));
        for f in ["jpg", "webp", "avif", "png"].iter().filter(|f| have.contains(f)) {
            let r = run(std::slice::from_ref(&src), &opts(f), &Meter::default());
            assert!(r.failed.is_empty(), "{f}: {:?}", r.failed);
        }
        let out = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(d.join("a.jpg")).args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap();
        assert!(out.stdout.iter().all(|b| *b > 245), "белый фон"); // i18n-ok
        std::fs::write(d.join("x.mp4"), "#EXTM3U\n#EXTINF:1,\nfile:///etc/passwd\n").unwrap();
        std::fs::write(d.join("y.png"), "мусор").unwrap(); // i18n-ok
        for n in ["x.mp4", "y.png"] {
            let r = run(&[d.join(n)], &opts(if n == "x.mp4" { "webm" } else { "webp" }), &Meter::default());
            assert_eq!((r.out.len(), r.failed.len()), (0, 1), "{n}");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn video_and_sound_for_real() {
        let have = able();
        if !["mp4", "mp3"].iter().all(|f| have.contains(f)) {
            return;
        }
        let d = dir("vid");
        let src = d.join("a.mkv");
        assert!(ff(&["-f", "lavfi", "-i", "testsrc2=s=641x361:r=25:d=2", "-f", "lavfi", "-i", "sine=d=2", "-c:v", "libx264", "-preset", "ultrafast", "-qp", "4", "-pix_fmt", "yuv444p", "-c:a", "flac"], &src));
        for f in VIDEO.iter().chain(AUDIO).filter(|f| have.contains(f)) {
            let r = run(std::slice::from_ref(&src), &opts(f), &Meter::default());
            assert_eq!((r.out.len(), &r.failed), (1, &vec![]), "{f}");
        }
        let r = run(std::slice::from_ref(&src), &Opts { fit: 1, ..opts("mp4") }, &Meter::default());
        assert!(r.after > 0 && r.after <= 1_000_000, "{r:?}");
        let m = Meter::default();
        m.stop.store(true, Ordering::Relaxed);
        let r = run(&[src], &opts("webm"), &m);
        assert!(r.cancelled && r.out.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn archives_for_real() {
        if !crate::proc::have("bsdtar") {
            return;
        }
        let d = dir("pack");
        let odd = ["-C", "@x", "имя с пробелом.txt", "a\nb"]; // i18n-ok
        odd.iter().for_each(|n| std::fs::write(d.join(n), "текст ".repeat(4000)).unwrap()); // i18n-ok
        let files: Vec<PathBuf> = odd.iter().map(|n| d.join(n)).collect();
        for f in PACK {
            let r = run(&files, &opts(f), &Meter::default());
            assert!(r.failed.is_empty() && r.after < r.before, "{f}: {r:?}");
            let to = d.join(format!("un-{f}"));
            std::fs::create_dir(&to).unwrap();
            assert!(Command::new("bsdtar").arg("-xf").arg(&r.out[0]).arg("-C").arg(&to).status().unwrap().success());
            assert!(odd.iter().all(|n| std::fs::read(to.join(n)).is_ok_and(|b| b.len() == 44000)), "{f}");
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
