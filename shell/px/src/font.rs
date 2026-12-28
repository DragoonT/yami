// Шрифты: Tiny5 (пиксельный, чёткий на 16/24/32/48…), DotGothic16 (иероглифы), Monocraft
// (моно, тот же, что в терминале). Пиксельные рисуются без сглаживания — покрытие ≥ ½
// становится целым пикселем. Чего нет в пиксельных (эмодзи, редкие знаки) — из системного
// шрифта по fontconfig, уже со сглаживанием.

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont};
use std::collections::HashMap;
use std::process::Command;
use std::sync::Arc;

/// байты файла шрифта: живут, пока на них смотрит хоть одно лицо. Именно Vec внутри: у Arc<[u8]> байты
/// лежат в одном куске со счётчиками, и слабая ссылка из LOADED держала бы весь файл
pub(crate) type Bytes = Arc<Vec<u8>>;
type Shared = Arc<crate::ft::Face>;

#[derive(Clone, Copy, Hash, Eq, PartialEq, Debug)]
pub enum Kind {
    Px,
    Jp,
}

#[derive(Clone, Copy, Hash, Eq, PartialEq, Debug)]
pub struct Face {
    pub kind: Kind,
    pub px: u16,
}

pub const PX: Face = Face { kind: Kind::Px, px: 16 };
pub const PX24: Face = Face { kind: Kind::Px, px: 24 };

pub fn px(size: u16) -> Face {
    Face { kind: Kind::Px, px: size }
}
pub fn jp(size: u16) -> Face {
    Face { kind: Kind::Jp, px: size }
}

pub struct Glyph {
    pub w: i32,
    pub h: i32,
    pub left: i32,
    pub top: i32,
    pub adv: i32,
    pub cov: Vec<u8>,
    /// цветной растр ARGB (предумноженный) для растровых шрифтов эмодзи (CBDT/BGRA); для обычных букв пуст
    pub rgba: Vec<u32>,
}

struct Src {
    font: Option<Outline>,
    /// ленивый запасной шрифт (Monocraft/CJK/emoji): читается только при первом промахе
    lazy: Option<(String, u32)>,
    /// только для CJK-знаков: эмодзи или редкий символ не должны подгружать 17 МБ CJK-коллекцию
    cjk_only: bool,
    /// тот же шрифт во FreeType с хинтингом (ft.rs): только у своего обычного шрифта
    ft: Option<Shared>,
    pixel: bool,
    /// множитель кегля: свой (не пиксельный) шрифт подгоняется по высоте прописных к Tiny5,
    /// чтобы вёрстка панелей не поехала
    k: f32,
    /// и по ширине: широкий (Monocraft и другие моноширинные) сжимается, иначе подписи не влезали (#85)
    kx: f32,
}

/// иероглифы, кана, хангыль и CJK-пунктуация: ради них и стоит грузить тяжёлый CJK-шрифт
fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// есть ли в файле шрифта векторные контуры (glyf / CFF / CFF2): растровые шрифты эмодзи
/// (CBDT/CBLC вроде NotoColorEmoji на 11 МБ) ab_glyph всё равно не рисует, читать их в RAM незачем
fn has_outlines(file: &str, idx: u32) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(file) else { return false };
    let mut head = [0u8; 12];
    if f.read_exact(&mut head).is_err() {
        return true;
    }
    let face_off = if &head[..4] == b"ttcf" {
        let count = u32::from_be_bytes([head[8], head[9], head[10], head[11]]);
        let i = idx & 0xffff;
        if i >= count {
            return false;
        }
        if f.seek(SeekFrom::Start(12 + i as u64 * 4)).is_err() {
            return true;
        }
        let mut o = [0u8; 4];
        if f.read_exact(&mut o).is_err() {
            return true;
        }
        u32::from_be_bytes(o) as u64
    } else {
        0
    };
    if face_off > 0 && (f.seek(SeekFrom::Start(face_off)).is_err() || f.read_exact(&mut head).is_err()) {
        return true;
    }
    let sfnt = &head[..4];
    if !matches!(sfnt, b"\x00\x01\x00\x00" | b"OTTO" | b"true" | b"typ1") {
        return true;
    }
    let tables = u16::from_be_bytes([head[4], head[5]]).min(256) as usize;
    let mut dir = vec![0u8; tables * 16];
    if f.read_exact(&mut dir).is_err() {
        return true;
    }
    dir.as_chunks::<16>().0.iter().any(|rec| matches!(&rec[..4], b"glyf" | b"CFF " | b"CFF2"))
}

/// порог размера файла шрифта (512 КиБ), свыше которого предпочитаем потоковое чтение FreeType
/// (FT_New_Face) вместо загрузки всего файла в кучу (экономит 15–30 МБ на CJK/эмодзи/Monocraft)
const STREAM_FONT_BYTES: u64 = 512 * 1024;

impl Src {
    fn outline(&self) -> Option<&FontRef<'static>> {
        self.font.as_ref().map(|o| &o.font)
    }

    /// гарантирует готовность шрифта (либо потоковый FreeType, либо ab_glyph в памяти)
    fn activate(&mut self) {
        if self.ft.is_some() || self.font.is_some() {
            return;
        }
        let Some((f, i)) = self.lazy.take() else { return };
        if !has_outlines(&f, i) {
            return;
        }
        let big = std::fs::metadata(&f).map(|m| m.len() > STREAM_FONT_BYTES).unwrap_or(false);
        if big {
            if let Some(ft) = crate::ft::face_file(&f, i) {
                self.ft = Some(ft);
                return;
            }
        }
        self.font = load(&f, i);
    }

    fn ensure(&mut self) -> Option<&FontRef<'static>> {
        self.activate();
        self.outline()
    }
}

/// пиксельный ли шрифт (по имени): такие рисуются без сглаживания и без подгонки кегля
pub fn is_pixel_family(f: &str) -> bool {
    let f = f.to_lowercase();
    ["pixel", "tiny5", "monocraft", "terminess", "dotgothic", "silkscreen", "press start", "unifont", "bitmap", "tamzen", "cozette", "zpix", "wenquanyi"].iter().any(|p| f.contains(p))
}

/// средняя ширина знака на кегль: обычные слова латиницей (кириллица есть не у всех)
fn mean(font: &FontRef<'static>) -> Option<f32> {
    const S: &str = "network settings animation wallpaper 100";
    let upem = font.units_per_em()?;
    let w: f32 = S.chars().map(|c| font.h_advance_unscaled(font.glyph_id(c))).sum();
    (w > 0.0 && upem > 0.0).then(|| w / upem / S.len() as f32)
}

/// во сколько раз свой шрифт может быть шире Tiny5: запас на столько в вёрстке есть
const WIDE: f32 = 1.12;

/// Ужатие своего шрифта по ширине: ratio — во сколько раз он шире Tiny5, ordinary — обычный, не пиксельный.
/// Подписи проверены на ширине Noto Sans (0.98 от Tiny5): шрифт чуть шире (DejaVu, Verdana) ужимается до неё,
/// иначе на разных языках срезался десяток строк; но мягко, не больше чем на десятую. Совсем широкий
/// (моноширинные, #85) — ещё и до WIDE
fn squeeze(ratio: f32, ordinary: bool) -> f32 {
    let soft = if ordinary { (0.98 / ratio).clamp(0.9, 1.0) } else { 1.0 };
    (WIDE / ratio).min(soft).clamp(0.72, 1.0)
}

/// высота прописной H в долях кегля
fn cap(font: &FontRef<'static>) -> Option<f32> {
    let o = font.outline(font.glyph_id('H'))?;
    Some((o.bounds.max.y - o.bounds.min.y).abs() / font.units_per_em()?)
}

/// Tiny5 из самого бинаря (фича tiny5): у модуля, поставленного без шелла, шрифта в системе может не быть
#[cfg(feature = "tiny5")]
fn embedded(srcs: &mut Vec<Src>) -> Option<usize> {
    static TINY5: &[u8] = include_bytes!("../fonts/Tiny5.ttf");
    let font = Outline { font: FontRef::try_from_slice(TINY5).ok()?, _data: None };
    srcs.push(Src { font: Some(font), lazy: None, cjk_only: false, ft: None, pixel: true, k: 1.0, kx: 1.0 });
    Some(srcs.len() - 1)
}
#[cfg(not(feature = "tiny5"))]
fn embedded(_: &mut Vec<Src>) -> Option<usize> {
    None
}

/// высота прописной у Tiny5: по ней вёрстана разметка всех панелей. Модуль в чужой системе может
/// жить вовсе без Tiny5, а размеры должны совпасть
const TINY_CAP: f32 = 0.625;
/// и её средняя ширина знака (см. mean)
const TINY_MEAN: f32 = 0.444;

pub struct Fonts {
    srcs: Vec<Src>,
    // индексы в srcs: порядок поиска глифа для каждого вида
    chain_px: Vec<usize>,
    chain_jp: Vec<usize>,
    /// ленивый цветной шрифт эмодзи (Noto Color Emoji и т.п.): открывается во FreeType только при первом эмодзи
    color_emoji: Option<(String, u32)>,
    color_emoji_ft: Option<Option<Shared>>,
    cache: HashMap<(Face, char), Option<Glyph>>,
    adv_cache: HashMap<(Face, char), i32>,
    paces: HashMap<(Face, char), f32>,
    /// знаки для экранов с масштабом: ключ ещё и по масштабу (в 1/120); None — шрифт пиксельный
    big: HashMap<(Face, char, u16), Option<Glyph>>,
    pub ellipsis: &'static str,
}

type FoundEntry = (String, Option<String>, (String, u32));

/// найденное fc-match за время жизни процесса: смена шрифта (ползунок «пиксельности» ходит
/// туда-обратно) не запускает его заново по семь раз в нити Wayland. Промахи не запоминаются:
/// только что поставленный шрифт найдётся со второй попытки
static FOUND: std::sync::Mutex<Vec<FoundEntry>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn fc_find(pattern: &str, want: Option<&str>) -> Option<(String, u32)> {
    if let Some(hit) = FOUND.lock().ok()?.iter().find(|(p, w, _)| (p.as_str(), w.as_deref()) == (pattern, want)).map(|x| x.2.clone()) {
        return Some(hit);
    }
    let r = fc_match(pattern, want)?;
    if let Ok(mut f) = FOUND.lock() {
        f.push((pattern.to_string(), want.map(str::to_string), r.clone()));
    }
    Some(r)
}

/// найти шрифты разом: каждый fc-match — отдельный процесс на 10–15 мс, и дюжина подряд была почти всем
/// временем старта. Внутри группы — запасные друг друга, они ищутся по очереди до первого найденного.
/// Возвращает промахи, чтобы вызвавший не искал их снова
fn fc_warm(groups: &[&[(&str, Option<&str>)]]) -> Vec<String> {
    std::thread::scope(|sc| {
        let hands: Vec<_> = groups
            .iter()
            .map(|g| {
                sc.spawn(move || {
                    let mut missed = vec![];
                    for (pat, want) in *g {
                        if fc_find(pat, *want).is_some() {
                            break;
                        }
                        missed.push(pat.to_string());
                    }
                    missed
                })
            })
            .collect();
        hands.into_iter().filter_map(|h| h.join().ok()).flatten().collect()
    })
}

fn fc_match(pattern: &str, want: Option<&str>) -> Option<(String, u32)> {
    let query = fontconfig_pattern(pattern);
    let out = Command::new("fc-match").args(["-f", "%{family}\x1f%{file}\x1f%{index}", "--", &query]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let mut it = s.split('\x1f');
    let fam = it.next()?.to_lowercase();
    let file = it.next()?.to_string();
    let idx = it.next().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    if let Some(w) = want {
        // шаблон может содержать `:style=SemiBold` или хвост веса («Inter SemiBold», #53):
        // fontconfig возвращает в %{family} только имя семейства без стиля
        let (base, _) = split_font_style(w);
        let base = base.to_lowercase();
        if !base.is_empty() && !fam.contains(&base) {
            return None;
        }
    }
    Some((file, idx))
}

/// разобрать `"Inter SemiBold"` → `("Inter", "SemiBold")`; если уже есть `:` (`Inter:style=SemiBold`),
/// вернуть семейство до `:` и пустой хвост (шаблон уже валиден для fontconfig)
pub fn split_font_style(s: &str) -> (String, String) {
    if let Some((head, _)) = s.split_once(':') {
        return (head.trim().to_string(), String::new());
    }
    let mut words: Vec<&str> = s.split_whitespace().collect();
    let mut tail: Vec<&str> = Vec::new();
    while words.len() > 1 {
        let last = words.last().copied().unwrap_or("");
        let low = last.to_lowercase();
        if matches!(
            low.as_str(),
            "thin" | "extralight" | "ultralight" | "light" | "regular" | "book" | "medium" | "semibold" | "demibold" | "bold" | "extrabold" | "ultrabold" | "black" | "heavy" | "italic" | "oblique" | "condensed" | "narrow" | "wide"
        ) {
            tail.push(words.pop().unwrap_or(""));
        } else {
            break;
        }
    }
    tail.reverse();
    (words.join(" "), tail.join(" "))
}

/// перевести `"Inter SemiBold"` в шаблон fontconfig `"Inter:style=SemiBold"` (#53)
fn fontconfig_pattern(pattern: &str) -> String {
    if pattern.contains(':') {
        return pattern.to_string();
    }
    let (base, style) = split_font_style(pattern);
    if style.is_empty() {
        pattern.to_string()
    } else {
        format!("{base}:style={style}")
    }
}

/// забыть найденное fc-match: шрифт поставили или убрали, старые пути могут вести в никуда
pub fn forget() {
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Прочитанные файлы: пока шрифтом кто-то рисует, второй раз он не читается; сменили — память свободна
static LOADED: std::sync::Mutex<Vec<(String, std::sync::Weak<Vec<u8>>)>> = std::sync::Mutex::new(Vec::new());

/// шрифт ab_glyph вместе со своими байтами
struct Outline {
    font: FontRef<'static>,
    /// держит память, на которую смотрит font; None — байты в самом бинаре
    _data: Option<Bytes>,
}

fn load(file: &str, idx: u32) -> Option<Outline> {
    if !has_outlines(file, idx) {
        return None;
    }
    let data = font_bytes(file)?;
    // SAFETY: байты Arc не двигаются и не меняются, а живут не меньше шрифта: лежат рядом с ним в
    // Outline, и ссылка с 'static наружу из этого модуля не выходит
    let long: &'static [u8] = unsafe { std::slice::from_raw_parts(data.as_ptr(), data.len()) };
    // у fontconfig в старших 16 битах — именованный вариант переменного шрифта: ab_glyph его не знает
    let font = FontRef::try_from_slice_and_index(long, idx & 0xffff).ok()?;
    Some(Outline { font, _data: Some(data) })
}

/// ab_glyph и FreeType получают одни и те же неизменяемые байты. Файл на диске может измениться.
fn font_bytes(file: &str) -> Option<Bytes> {
    const MAX_FONT: u64 = 128 << 20;
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    loaded.retain(|(_, d)| d.strong_count() > 0);
    if let Some(data) = loaded.iter().find(|(f, _)| f == file).and_then(|(_, d)| d.upgrade()) {
        return Some(data);
    }
    // Дополнительный байт обнаруживает файл, выросший после проверки метаданных.
    let bytes = crate::paths::read_capped(std::path::Path::new(file), MAX_FONT + 1)?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_FONT {
        return None;
    }
    let data: Bytes = Arc::new(bytes);
    loaded.push((file.to_string(), Arc::downgrade(&data)));
    Some(data)
}

/// лицо FreeType прямо из файла, а не вышло — из прочитанных байтов
fn open_ft(file: &str, index: u32) -> Option<Shared> {
    crate::ft::face_file(file, index).or_else(|| font_bytes(file).and_then(|d| crate::ft::face(file, d, index)))
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

const SANS: &str = "sans-serif:lang=ru";
const ARROWS: &str = "sans-serif:charset=2193";
/// запасные друг друга: берётся первый, который стоит в системе
const CJK_PX: [(&str, Option<&str>); 5] = [
    ("Fusion Pixel 12px Proportional zh_hans", Some("fusion pixel")),
    ("Fusion Pixel 12px Monospaced zh_hans", Some("fusion pixel")),
    ("Zpix", Some("zpix")),
    ("WenQuanYi Bitmap Song", Some("wenquanyi")),
    ("Unifont", Some("unifont")),
];
const MONO: [(&str, Option<&str>); 2] = [("Monocraft", Some("monocraft")), ("Terminess Nerd Font Mono", Some("terminess"))];

impl Fonts {
    /// Tiny5 и запасные
    pub fn new() -> Fonts {
        Fonts::with("")
    }

    /// свой основной шрифт (семейство fontconfig); "" или Tiny5 — пиксельный по умолчанию
    pub fn with(family: &str) -> Fonts {
        let family = family.trim();
        let mut srcs: Vec<Src> = vec![];
        // общее семейство (sans, serif) — что fontconfig даст; имя найденного может быть любым
        let generic = matches!(family.to_lowercase().as_str(), "sans" | "sans-serif" | "serif" | "monospace");
        let own = !family.is_empty() && !family.eq_ignore_ascii_case("tiny5");
        let mine = [(family, (!generic).then_some(family))];
        let missed = fc_warm(&[
            if own { &mine } else { &[] },
            &[("Tiny5", Some("tiny5"))],
            &[("DotGothic16", Some("dotgothic"))],
            &CJK_PX,
            &MONO,
            &[(SANS, None)],
            if own { &[(ARROWS, None)] } else { &[] },
            &[("sans-serif:lang=ja", None)],
            &[("emoji", None)],
        ]);
        let find = |pat: &str, want: Option<&str>| if missed.iter().any(|m| m == pat) { None } else { fc_find(pat, want) };
        let add = |pat: &str, want: Option<&str>, pixel: bool, srcs: &mut Vec<Src>| -> Option<usize> {
            let (f, i) = find(pat, want)?;
            let font = load(&f, i)?;
            srcs.push(Src { font: Some(font), lazy: None, cjk_only: false, ft: None, pixel, k: 1.0, kx: 1.0 });
            Some(srcs.len() - 1)
        };
        let add_lazy = |pat: &str, want: Option<&str>, pixel: bool, cjk_only: bool, srcs: &mut Vec<Src>| -> Option<usize> {
            let (f, i) = find(pat, want)?;
            srcs.push(Src { font: None, lazy: Some((f, i)), cjk_only, ft: None, pixel, k: 1.0, kx: 1.0 });
            Some(srcs.len() - 1)
        };
        let custom = if !own {
            None
        } else {
            let (want, pixel) = ((!generic).then_some(family), !generic && is_pixel_family(family));
            let c = add(family, want, pixel, &mut srcs);
            // свой обычный шрифт рисует FreeType с хинтингом: без него на 13–14 px текст мылится
            if let (Some(c), false, Some((f, i))) = (c, pixel, fc_find(family, want)) {
                srcs[c].ft = open_ft(&f, i);
            }
            c
        };
        let tiny = add("Tiny5", Some("tiny5"), true, &mut srcs).or_else(|| embedded(&mut srcs));
        if let Some(c) = custom {
            let base = tiny.and_then(|t| srcs[t].outline());
            let (a, aw) = (base.and_then(cap).unwrap_or(TINY_CAP), base.and_then(mean).unwrap_or(TINY_MEAN));
            if let Some((b, bw)) = srcs[c].outline().and_then(|f| Some((cap(f)?, mean(f)?))) {
                // пиксельный с пропорциями Tiny5 (Silkscreen) остаётся на своей сетке; крупнее или шире
                // в вёрстку не влез бы: он становится обычным шрифтом с подгонкой
                let ordinary = !srcs[c].pixel;
                if srcs[c].pixel && (b > a * 1.12 || bw > aw * WIDE) {
                    srcs[c].pixel = false;
                    if let Some((f, i)) = fc_find(family, (!generic).then_some(family)) {
                        srcs[c].ft = open_ft(&f, i);
                    }
                }
                if !srcs[c].pixel {
                    let k = (a / b).clamp(0.5, 1.5);
                    let kx = squeeze(bw * k / aw, ordinary);
                    (srcs[c].k, srcs[c].kx) = (k, kx);
                    if let Some(f) = &srcs[c].ft {
                        f.squeeze(kx);
                    }
                }
            }
        }
        let dot = add_lazy("DotGothic16", Some("dotgothic"), true, true, &mut srcs);
        // пиксельные CJK-шрифты для упрощённого китайского (DotGothic16 японский и не покрывает ~250 частых zh-глифов, #56)
        let cjk_px = CJK_PX.iter().find_map(|(pat, want)| add_lazy(pat, *want, true, true, &mut srcs));
        let mono = MONO.iter().find_map(|(pat, want)| add_lazy(pat, *want, true, false, &mut srcs));
        let sans = add_lazy(SANS, None, false, false, &mut srcs);
        // стрелки «↓↑→»: в обычных шрифтах их часто нет, а пиксельные из Monocraft чужие посреди гладкой строки
        let arrows = custom.filter(|&c| !srcs[c].pixel).and_then(|_| add_lazy(ARROWS, None, false, false, &mut srcs));
        // крупные системные CJK/emoji-коллекции (десятки МБ) грузим лениво: CJK — только для CJK-знаков
        let cjk = add_lazy("sans-serif:lang=ja", None, false, true, &mut srcs);
        let emoji = add_lazy("emoji", None, false, false, &mut srcs);
        let chain = |xs: &[Option<usize>]| -> Vec<usize> {
            let mut v: Vec<usize> = vec![];
            for x in xs.iter().flatten() {
                if !v.contains(x) {
                    v.push(*x);
                }
            }
            v
        };
        // у своего обычного шрифта недостающие буквы (кириллица у латинского) — из системного обычного того же
        // размера и с тем же хинтингом, а не пиксельные Tiny5 посреди слова
        let smooth = custom.filter(|&c| !srcs[c].pixel);
        if let (Some(c), Some(s)) = (smooth, sans) {
            srcs[s].activate();
            if let (Some(a), Some(b)) = (srcs[c].outline().and_then(cap).map(|x| x * srcs[c].k), srcs[s].outline().and_then(cap)) {
                srcs[s].k = (a / b).clamp(0.5, 1.5);
            }
            if srcs[s].ft.is_none() {
                if let Some((f, i)) = fc_find(SANS, None) {
                    srcs[s].ft = open_ft(&f, i);
                }
            }
        }
        // мерки сняты, рисует FreeType: он читает файл сам, и вторая копия в памяти (у Monocraft 31 МБ) лишняя
        for i in [smooth, smooth.and(sans)].into_iter().flatten() {
            if srcs[i].ft.is_some() {
                srcs[i].font = None;
            }
        }
        let chain_px = if smooth.is_some() { chain(&[custom, sans, arrows, tiny, mono, dot, cjk, emoji]) } else { chain(&[custom, tiny, mono, dot, cjk_px, sans, cjk, emoji]) };
        let chain_jp = chain(&[dot, cjk_px, tiny, cjk, sans]);
        let mut f = Fonts {
            srcs,
            chain_px,
            chain_jp,
            color_emoji: fc_find("emoji", None),
            color_emoji_ft: None,
            cache: HashMap::new(),
            adv_cache: HashMap::new(), paces: HashMap::new(),
            big: HashMap::new(),
            ellipsis: "…",
        };
        if let Some(&first) = f.chain_px.first() {
            let src = &mut f.srcs[first];
            let none = match src.ensure().map(|font| font.glyph_id('…').0 == 0) {
                Some(none) => none,
                None => src.ft.as_ref().is_some_and(|ft| !ft.has_char('…')),
            };
            if none {
                f.ellipsis = "..";
            }
        }
        f
    }

    /// шрифты из файлов папки, без fontconfig: Tiny5.ttf и DotGothic16-Regular.ttf. Для экрана
    /// входа: семь запусков fc-match — доли секунды старта, а шрифтов из домашней папки у его
    /// пользователя нет. Нет Tiny5 — как Fonts::new()
    pub fn bundled(dir: &std::path::Path) -> Fonts {
        let file = |n: &str| load(&dir.join(n).to_string_lossy(), 0);
        let Some(tiny) = file("Tiny5.ttf") else { return Fonts::new() };
        let ellipsis = if tiny.font.glyph_id('…').0 == 0 { ".." } else { "…" };
        let mut srcs = vec![Src { font: Some(tiny), lazy: None, cjk_only: false, ft: None, pixel: true, k: 1.0, kx: 1.0 }];
        if let Some(d) = file("DotGothic16-Regular.ttf") {
            srcs.push(Src { font: Some(d), lazy: None, cjk_only: false, ft: None, pixel: true, k: 1.0, kx: 1.0 });
        }
        let chain_px: Vec<usize> = (0..srcs.len()).collect();
        let chain_jp: Vec<usize> = chain_px.iter().rev().copied().collect();
        Fonts { srcs, chain_px, chain_jp, color_emoji: None, color_emoji_ft: Some(None), cache: HashMap::new(), adv_cache: HashMap::new(), paces: HashMap::new(), big: HashMap::new(), ellipsis }
    }

    fn chain(&self, k: Kind) -> &[usize] {
        match k {
            Kind::Px => &self.chain_px,
            Kind::Jp => &self.chain_jp,
        }
    }

    fn scale(font: &FontRef<'static>, em: f32, kx: f32) -> PxScale {
        let y = em * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0);
        PxScale { x: y * kx, y }
    }

    /// размер кегля для вида: Monocraft чёток, когда его пиксель — целый
    fn em(&self, face: Face) -> f32 {
        face.px as f32
    }

    fn primary(&self, face: Face) -> Option<&Src> {
        self.chain(face.kind).first().map(|&i| &self.srcs[i])
    }

    pub fn ascent(&self, face: Face) -> i32 {
        match self.primary(face) {
            Some(src) if src.ft.is_some() => src.ft.as_ref().and_then(|f| f.metrics(self.em(face) * src.k)).map_or(face.px as i32, |m| m.0),
            Some(src) => src.outline().map_or(face.px as i32, |f| f.as_scaled(Self::scale(f, self.em(face) * src.k, src.kx)).ascent().round() as i32),
            None => face.px as i32,
        }
    }
    pub fn line(&self, face: Face) -> i32 {
        match self.primary(face) {
            Some(src) if src.ft.is_some() => src.ft.as_ref().and_then(|f| f.metrics(self.em(face) * src.k)).map_or(face.px as i32 + 4, |m| m.0 + m.1),
            Some(src) => src.outline().map_or(face.px as i32 + 4, |f| {
                let s = f.as_scaled(Self::scale(f, self.em(face) * src.k, src.kx));
                (s.ascent() - s.descent()).round() as i32
            }),
            None => face.px as i32 + 4,
        }
    }

    fn pick(&mut self, face: Face, ch: char) -> Option<(usize, GlyphId)> {
        let len = self.chain(face.kind).len();
        for pos in 0..len {
            let i = self.chain(face.kind)[pos];
            if self.srcs[i].cjk_only && !is_cjk(ch) {
                continue;
            }
            self.srcs[i].activate();
            if let Some(f) = self.srcs[i].outline() {
                let g = f.glyph_id(ch);
                if g.0 != 0 {
                    return Some((i, g));
                }
            } else if let Some(ft) = &self.srcs[i].ft {
                if ft.has_char(ch) {
                    return Some((i, GlyphId(1)));
                }
            }
        }
        None
    }

    fn color_ft(&mut self) -> Option<Shared> {
        if let Some(ft) = &self.color_emoji_ft {
            return ft.clone();
        }
        // потоковое FT_New_Face экономит ~10 МБ на NotoColorEmoji.ttf
        let ft = self.color_emoji.clone().and_then(|(f, i)| open_ft(&f, i));
        self.color_emoji_ft = Some(ft.clone());
        ft
    }

    pub fn advance(&mut self, face: Face, ch: char) -> i32 {
        if matches!(ch, '\u{FE0F}' | '\u{FE0E}' | '\u{200D}') {
            return 0;
        }
        if let Some(a) = self.adv_cache.get(&(face, ch)) {
            return *a;
        }
        // у сглаженного шрифта «1» бывает уже «8»: шаг у всех цифр общий, иначе часы дёргаются
        let a = if ch.is_ascii_digit() && self.smooth(face, ch) { ('0'..='9').map(|d| self.own_advance(face, d, 1.0)).max().unwrap_or(0) } else { self.own_advance(face, ch, 1.0) };
        if self.adv_cache.len() >= 4096 {
            self.adv_cache.retain(|k, _| (k.1 as u32) < 0x500);
            if self.adv_cache.len() >= 4096 {
                self.adv_cache.clear();
            }
        }
        self.adv_cache.insert((face, ch), a);
        a
    }

    /// шаг знака без округления до пикселя (в логических пикселях): снят с крупного кегля
    pub fn pace(&mut self, face: Face, ch: char) -> f32 {
        const BIG: f32 = 16.0;
        if let Some(a) = self.paces.get(&(face, ch)) {
            return *a;
        }
        let own = self.advance(face, ch);
        let a = if own == 0 || self.color_ft_has(ch) {
            own as f32
        } else if ch.is_ascii_digit() {
            ('0'..='9').map(|d| self.own_advance(face, d, BIG)).max().unwrap_or(0) as f32 / BIG
        } else {
            self.own_advance(face, ch, BIG) as f32 / BIG
        };
        if self.paces.len() >= 2048 {
            self.paces.clear();
        }
        self.paces.insert((face, ch), a);
        a
    }

    fn smooth(&mut self, face: Face, ch: char) -> bool {
        self.pick(face, ch).is_some_and(|(i, _)| !self.srcs[i].pixel)
    }

    /// шаг знака, как он записан в шрифте; k — во сколько раз крупнее кегль (масштаб экрана)
    fn own_advance(&mut self, face: Face, ch: char, k: f32) -> i32 {
        let em = self.em(face) * k;
        if (ch as u32) >= 0x1F000 && self.color_ft().is_some_and(|ft| ft.has_char(ch)) {
            em.round().clamp(8.0, 128.0) as i32 + 2
        } else {
            match self.pick(face, ch) {
                Some((i, g)) => {
                    let src = &self.srcs[i];
                    if let Some(a) = src.ft.as_ref().and_then(|f| f.advance(em * src.k, ch)) {
                        a
                    } else if let Some(f) = src.outline() {
                        f.as_scaled(Self::scale(f, em * src.k, src.kx)).h_advance(g).round() as i32
                    } else {
                        (em / 2.0) as i32
                    }
                }
                None if (ch as u32) >= 0x203C && self.color_ft().is_some_and(|ft| ft.has_char(ch)) => {
                    em.round().clamp(8.0, 128.0) as i32 + 2
                }
                None => (em / 2.0) as i32,
            }
        }
    }

    pub fn glyph(&mut self, face: Face, ch: char) -> Option<&Glyph> {
        let key = (face, ch);
        if !self.cache.contains_key(&key) {
            let adv = self.advance(face, ch);
            let g = self.raster(face, ch, 1.0, adv);
            // чистим до вставки, иначе только что добавленный глиф >= 0x500 (например ■, …) тут же удалится
            if self.cache.len() >= 2048 {
                self.cache.retain(|k, _| (k.1 as u32) < 0x500);
                if self.cache.len() >= 2048 {
                    self.cache.clear();
                }
            }
            self.cache.insert(key, g);
        }
        self.cache.get(&key).and_then(|g| g.as_ref())
    }

    /// знак для экрана с масштабом k: растр сразу в его пикселях, со своим хинтингом. None — шрифт
    /// пиксельный: такой увеличивается целыми клетками из обычного знака
    pub fn glyph_at(&mut self, face: Face, ch: char, k: f32) -> Option<&Glyph> {
        let key = (face, ch, (k * 120.0).round() as u16);
        if !self.big.contains_key(&key) {
            let pixel = self.pick(face, ch).is_none_or(|(i, _)| self.srcs[i].pixel) && !self.color_ft_has(ch);
            let g = if pixel {
                None
            } else {
                // шаг цифр общий и здесь, как у вёрстки
                let adv = if ch.is_ascii_digit() { ('0'..='9').map(|d| self.own_advance(face, d, k)).max().unwrap_or(0) } else { self.own_advance(face, ch, k) };
                self.raster(face, ch, k, adv)
            };
            if self.big.len() >= 1024 {
                self.big.clear();
            }
            self.big.insert(key, g);
        }
        self.big.get(&key).and_then(|g| g.as_ref())
    }

    fn color_ft_has(&mut self, ch: char) -> bool {
        (ch as u32) >= 0x203C && self.color_ft().is_some_and(|ft| ft.has_char(ch))
    }

    fn raster(&mut self, face: Face, ch: char, k: f32, adv: i32) -> Option<Glyph> {
        if matches!(ch, '\u{FE0F}' | '\u{FE0E}' | '\u{200D}') {
            return Some(Glyph { w: 0, h: 0, left: 0, top: 0, adv: 0, cov: vec![], rgba: vec![] });
        }
        let em = self.em(face) * k;
        if (ch as u32) >= 0x1F000 {
            if let Some(g) = self.color_ft().and_then(|ft| ft.color_glyph(em, ch)) {
                return Some(g);
            }
        }
        let (i, gid) = match self.pick(face, ch) {
            Some(x) => x,
            None => {
                if (ch as u32) >= 0x203C {
                    if let Some(g) = self.color_ft().and_then(|ft| ft.color_glyph(em, ch)) {
                        return Some(g);
                    }
                }
                // нет нигде — пустой квадратик нужной ширины
                return Some(Glyph { w: 0, h: 0, left: 0, top: 0, adv, cov: vec![], rgba: vec![] });
            }
        };
        // узкая цифра — по середине общего шага
        let dx = if ch.is_ascii_digit() && self.smooth(face, ch) { (adv - self.own_advance(face, ch, k)) / 2 } else { 0 };
        let src = &self.srcs[i];
        if let Some(g) = src.ft.as_ref().and_then(|f| f.glyph_mode(em * src.k, ch, src.pixel)) {
            return Some(Glyph { adv, left: g.left + dx, ..g });
        }
        let Some(font) = src.outline() else {
            return Some(Glyph { w: 0, h: 0, left: 0, top: 0, adv, cov: vec![], rgba: vec![] });
        };
        let scale = Self::scale(font, em * src.k, src.kx);
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));
        let Some(og) = font.outline_glyph(glyph) else {
            return Some(Glyph { w: 0, h: 0, left: 0, top: 0, adv, cov: vec![], rgba: vec![] });
        };
        let b = og.px_bounds();
        let w = b.width().ceil().clamp(0.0, 4096.0) as i32;
        let h = b.height().ceil().clamp(0.0, 4096.0) as i32;
        let len = (w as usize).checked_mul(h as usize)?;
        let mut cov = vec![0u8; len];
        let pixel = src.pixel;
        let wu = w as usize;
        og.draw(|x, y, c| {
            if let Some(idx) = (y as usize).checked_mul(wu).and_then(|r| r.checked_add(x as usize)) {
                if idx < cov.len() {
                    cov[idx] = if pixel {
                        if c >= 0.5 { 255 } else { 0 }
                    } else {
                        (c.clamp(0.0, 1.0) * 255.0) as u8
                    };
                }
            }
        });
        Some(Glyph { w, h, left: b.min.x.round() as i32 + dx, top: b.min.y.round() as i32, adv, cov, rgba: vec![] })
    }

    pub fn width(&mut self, face: Face, s: &str) -> i32 {
        s.chars().filter(|c| *c != '\n').map(|c| self.advance(face, c)).sum()
    }

    /// строка, урезанная до max px с многоточием; влезает — как есть
    pub fn elide(&mut self, face: Face, s: &str, max: i32) -> String {
        if self.width(face, s) <= max {
            return s.to_string();
        }
        let e = self.ellipsis;
        let ew = self.width(face, e);
        let mut w = 0;
        let mut out = String::new();
        for ch in s.chars() {
            let a = self.advance(face, ch);
            if w + a + ew > max {
                break;
            }
            w += a;
            out.push(ch);
        }
        out.push_str(e);
        out
    }

    pub fn wrap(&mut self, face: Face, s: &str, max: i32, max_lines: usize) -> Vec<String> {
        let mut lines: Vec<String> = vec![];
        let space = self.advance(face, ' ');
        'outer: for para in s.split('\n') {
            let mut cur = String::new();
            let mut cw = 0;
            for word in para.split(' ') {
                let ww = self.width(face, word);
                if cw > 0 && cw + space + ww > max {
                    lines.push(std::mem::take(&mut cur));
                    cw = 0;
                    if lines.len() >= max_lines {
                        break 'outer;
                    }
                }
                if ww > max {
                    // длинное слово режем по буквам
                    for ch in word.chars() {
                        let a = self.advance(face, ch);
                        if cw + a > max && cw > 0 {
                            lines.push(std::mem::take(&mut cur));
                            cw = 0;
                            if lines.len() >= max_lines {
                                break 'outer;
                            }
                        }
                        cur.push(ch);
                        cw += a;
                    }
                    continue;
                }
                if cw > 0 {
                    cur.push(' ');
                    cw += space;
                }
                cur.push_str(word);
                cw += ww;
            }
            lines.push(cur);
            if lines.len() >= max_lines {
                break;
            }
        }
        if lines.len() >= max_lines {
            // последняя строка — с многоточием, если текст не влез
            let total: usize = lines.iter().map(|l| l.chars().count()).sum();
            if total + lines.len() < s.chars().count() {
                let last = lines.pop().unwrap_or_default();
                let el = self.elide(face, &(last + " "), max);
                lines.push(el);
            }
        }
        lines
    }

    /// высота перенесённого текста без выделения Vec<String>
    pub fn wrap_height(&mut self, face: Face, s: &str, max: i32, max_lines: usize) -> i32 {
        if max_lines == 0 {
            return 0;
        }
        let mut lines = 0usize;
        let space = self.advance(face, ' ');
        'outer: for para in s.split('\n') {
            let mut cw = 0;
            for word in para.split(' ') {
                let ww = self.width(face, word);
                if cw > 0 && cw + space + ww > max {
                    lines += 1;
                    cw = 0;
                    if lines >= max_lines {
                        break 'outer;
                    }
                }
                if ww > max {
                    for ch in word.chars() {
                        let a = self.advance(face, ch);
                        if cw + a > max && cw > 0 {
                            lines += 1;
                            cw = 0;
                            if lines >= max_lines {
                                break 'outer;
                            }
                        }
                        cw += a;
                    }
                    continue;
                }
                if cw > 0 {
                    cw += space;
                }
                cw += ww;
            }
            lines += 1;
            if lines >= max_lines {
                break;
            }
        }
        lines as i32 * (self.line(face) + 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_font_is_squeezed_to_the_checked_width() {
        assert_eq!(squeeze(0.975, true), 1.0);
        assert!((squeeze(1.021, true) * 1.021 - 0.98).abs() < 0.001);
        assert_eq!(squeeze(1.15, true), 0.9);
        assert!((squeeze(1.4, true) - 0.8).abs() < 0.001);
        // пиксельный с чужими пропорциями — как раньше
        assert_eq!((squeeze(1.1, false), squeeze(2.0, false)), (1.0, 0.72));
    }

    #[test]
    fn a_missing_family_is_reported_once() {
        // вторая группа пуста: такие бывают, когда своего шрифта нет
        let missed = fc_warm(&[&[("yami no such font", Some("yami no such font"))], &[]]);
        assert_eq!(missed, ["yami no such font"]);
    }

    #[test]
    fn digits_share_one_width() {
        for family in ["", "sans-serif", "serif"] {
            let mut f = Fonts::with(family);
            let w = f.width(PX, "00:00");
            assert!(('1'..='9').all(|d| f.width(PX, &"00:00".replace('0', &d.to_string())) == w), "{family}");
        }
    }

    #[test]
    fn cjk_guard_skips_emoji_and_latin() {
        assert!(is_cjk('闇'));
        assert!(is_cjk('设'));
        assert!(is_cjk('あ'));
        assert!(is_cjk('한'));
        assert!(!is_cjk('A'));
        assert!(!is_cjk('Я'));
        assert!(!is_cjk('🔥'));
        assert!(!is_cjk('■'));
    }

    #[test]
    fn has_outlines_rejects_bitmap_only_sfnt() {
        let dir = std::env::temp_dir().join(format!("yami-font-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mk = |tag: &[u8; 4]| {
            let mut b = vec![0u8; 12 + 16];
            b[..4].copy_from_slice(b"\x00\x01\x00\x00");
            b[4..6].copy_from_slice(&1u16.to_be_bytes());
            b[12..16].copy_from_slice(tag);
            b
        };
        let bmp = dir.join("bitmap.ttf");
        let vec_f = dir.join("vector.ttf");
        std::fs::write(&bmp, mk(b"CBDT")).unwrap();
        std::fs::write(&vec_f, mk(b"glyf")).unwrap();
        assert!(!has_outlines(bmp.to_str().unwrap(), 0));
        assert!(has_outlines(vec_f.to_str().unwrap(), 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn glyph_cache_keeps_fresh_high_codepoint_on_prune() {
        let mut f = Fonts { srcs: vec![], chain_px: vec![], chain_jp: vec![], color_emoji: None, color_emoji_ft: Some(None), cache: HashMap::new(), adv_cache: HashMap::new(), paces: HashMap::new(), big: HashMap::new(), ellipsis: ".." };
        // забиваем кеш 6005 записями < 0x500 в разных кеглях, чтобы простой retain не опустил длину ниже 6000
        for sz in 10..20u16 {
            for cp in 0x20..0x280u32 {
                if let Some(ch) = char::from_u32(cp) {
                    f.cache.insert((px(sz), ch), None);
                }
            }
        }
        assert!(f.cache.len() > 6000);
        assert!(f.glyph(PX, '■').is_some());
        assert!(f.glyph(PX, '…').is_some());
    }

    #[test]
    fn split_font_style_parses_weights_and_colon_patterns() {
        assert_eq!(split_font_style("Inter SemiBold"), ("Inter".into(), "SemiBold".into()));
        assert_eq!(split_font_style("JetBrains Mono Bold Italic"), ("JetBrains Mono".into(), "Bold Italic".into()));
        assert_eq!(split_font_style("Inter:style=SemiBold"), ("Inter".into(), String::new()));
        assert_eq!(fontconfig_pattern("Inter SemiBold"), "Inter:style=SemiBold");
        assert_eq!(fontconfig_pattern("Inter:style=SemiBold"), "Inter:style=SemiBold");
    }

    #[test]
    fn a_font_no_longer_drawn_with_leaves_memory() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/Tiny5.ttf");
        let dir = std::env::temp_dir().join(format!("yami-font-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let own = dir.join("Once.ttf");
        // хвост в 48 МБ: меряем саму память, а не счётчик ссылок
        let mut big = std::fs::read(file).unwrap();
        big.resize(48 << 20, 7);
        std::fs::write(&own, &big).unwrap();
        drop(big);
        let anon = || {
            let t = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
            t.lines().find_map(|l| l.strip_prefix("Anonymous:")).and_then(|l| l.split_whitespace().next()?.parse::<i64>().ok()).unwrap_or(0) / 1024
        };
        let before = anon();
        let own = own.to_string_lossy().into_owned();
        let held = || LOADED.lock().unwrap().iter().any(|(f, d)| *f == own && d.strong_count() > 0);
        let a = load(&own, 0).unwrap();
        let b = load(&own, 0).unwrap();
        // второй раз файл не читается, а последний уходящий освобождает байты
        assert!(Arc::ptr_eq(a._data.as_ref().unwrap(), b._data.as_ref().unwrap()));
        drop(a);
        assert!(held() && b.font.glyph_id('a').0 != 0);
        let with = anon();
        drop(b);
        assert!(!held());
        if before > 0 {
            assert!(with - before > 32 && anon() - before < 16, "{before} → {with} → {}", anon());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
