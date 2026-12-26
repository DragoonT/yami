// Хинтинг обычных (не пиксельных) шрифтов через системный FreeType (libfreetype.so.6, dlopen):
// ab_glyph рисует контур как есть, и на 13–14 px вертикальные штрихи ложатся на два серых
// столбца, а верх строчных — на полупрозрачный ряд: текст «мылится». Автохинтер FreeType прижимает
// к целым пикселям высоты строчных и прописных, базовую линию и сами штрихи. Своего крейта нет:
// FreeType стоит везде, где есть fontconfig (он от него зависит).
// Нет библиотеки — шрифт рисуется по-старому, через ab_glyph.

use crate::font::Glyph;
use std::ffi::{c_char, c_int, c_long, c_short, c_uint, c_ulong, c_ushort, c_void};
use std::sync::{Arc, Mutex, OnceLock, Weak};

type P = *mut c_void;

// префиксы структур из freetype.h (ABI FreeType 2 не меняется с 2.0): поля после нужных не описаны,
// структуры только читаются по указателю FreeType, сами не создаются
#[repr(C)]
struct Generic {
    data: P,
    finalizer: P,
}

#[repr(C)]
struct FaceRec {
    num_faces: c_long,
    face_index: c_long,
    face_flags: c_long,
    style_flags: c_long,
    num_glyphs: c_long,
    family_name: *mut c_char,
    style_name: *mut c_char,
    num_fixed_sizes: c_int,
    available_sizes: P,
    num_charmaps: c_int,
    charmaps: P,
    generic: Generic,
    bbox: [c_long; 4],
    units_per_em: c_ushort,
    ascender: c_short,
    descender: c_short,
    height: c_short,
    max_advance_width: c_short,
    max_advance_height: c_short,
    underline_position: c_short,
    underline_thickness: c_short,
    glyph: *mut SlotRec,
    size: *mut SizeRec,
}

#[repr(C)]
struct SizeMetrics {
    x_ppem: c_ushort,
    y_ppem: c_ushort,
    x_scale: c_long,
    y_scale: c_long,
    ascender: c_long,
    descender: c_long,
    height: c_long,
    max_advance: c_long,
}

#[repr(C)]
struct SizeRec {
    face: P,
    generic: Generic,
    metrics: SizeMetrics,
}

#[repr(C)]
struct Bitmap {
    rows: c_uint,
    width: c_uint,
    pitch: c_int,
    buffer: *mut u8,
    num_grays: c_ushort,
    pixel_mode: u8,
    palette_mode: u8,
    palette: P,
}

#[repr(C)]
struct SlotRec {
    library: P,
    face: P,
    next: P,
    glyph_index: c_uint,
    generic: Generic,
    metrics: [c_long; 8],
    linear_hori_advance: c_long,
    linear_vert_advance: c_long,
    advance: [c_long; 2],
    format: c_uint,
    bitmap: Bitmap,
    bitmap_left: c_int,
    bitmap_top: c_int,
}

struct Lib {
    lib: P,
    new_face: Option<unsafe extern "C" fn(P, *const c_char, c_long, *mut *mut FaceRec) -> c_int>,
    new_memory_face: unsafe extern "C" fn(P, *const u8, c_long, c_long, *mut *mut FaceRec) -> c_int,
    set_char_size: unsafe extern "C" fn(*mut FaceRec, c_long, c_long, c_uint, c_uint) -> c_int,
    select_size: Option<unsafe extern "C" fn(*mut FaceRec, c_int) -> c_int>,
    get_char_index: unsafe extern "C" fn(*mut FaceRec, c_ulong) -> c_uint,
    load_glyph: unsafe extern "C" fn(*mut FaceRec, c_uint, i32) -> c_int,
    render_glyph: Option<unsafe extern "C" fn(*mut SlotRec, c_int) -> c_int>,
    done_face: Option<unsafe extern "C" fn(*mut FaceRec) -> c_int>,
}

// SAFETY: все вызовы FreeType идут под одним замком (`LOCK`): библиотека и её лица не
// потокобезопасны, но и не привязаны к нити
unsafe impl Send for Lib {}
unsafe impl Sync for Lib {}

static LOCK: Mutex<()> = Mutex::new(());

const LOAD_NO_HINTING: i32 = 1 << 1;
const LOAD_RENDER: i32 = 1 << 2;
const LOAD_NO_BITMAP: i32 = 1 << 3;
/// FT_LOAD_FORCE_AUTOHINT с обычной целью: автохинтер прижимает к пикселям и высоты, и вертикальные
/// штрихи (у лёгкого — только высоты, штрих так и остаётся двумя серыми столбцами; байткод шрифта
/// FreeType 2.7+ по горизонтали не слушает). Проверено на Noto, Open Sans, Cantarell, DejaVu
const HINT: i32 = 1 << 5;
/// FT_LOAD_TARGET_MONO: автохинтер прижимает к целым пикселям и ширину вертикальных штрихов. Обычная
/// цель оставляет её дробной (у Noto Sans на 13 px — 1,3): рядом с целым столбцом ложится серый, и
/// строка мылится. Рисуем потом всё равно со сглаживанием: наклонные и дуги остаются гладкими
const SNAP: i32 = 2 << 16;
const LOAD_COLOR: i32 = 1 << 20;
const PIXEL_MODE_MONO: u8 = 1;
const PIXEL_MODE_GRAY: u8 = 2;
const PIXEL_MODE_BGRA: u8 = 7;

fn lib() -> Option<&'static Lib> {
    static L: OnceLock<Option<Lib>> = OnceLock::new();
    L.get_or_init(|| {
        if std::env::var_os("YAMI_NO_FREETYPE").is_some() {
            return None;
        }
        let h = ["libfreetype.so.6\0", "libfreetype.so\0"].iter().find_map(|n| {
            // SAFETY: обычный dlopen системной библиотеки, имя с нулём на конце
            let h = unsafe { libc::dlopen(n.as_ptr().cast(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            (!h.is_null()).then_some(h)
        })?;
        let sym = |name: &str| -> Option<P> {
            // SAFETY: имя с нулём на конце, h — открытая библиотека
            let p = unsafe { libc::dlsym(h, name.as_ptr().cast()) };
            (!p.is_null()).then_some(p)
        };
        let load = || -> Option<Lib> {
            // SAFETY: типы — из freetype.h для этих символов
            unsafe {
                let init: unsafe extern "C" fn(*mut P) -> c_int = std::mem::transmute(sym("FT_Init_FreeType\0")?);
                let l = Lib {
                    lib: std::ptr::null_mut(),
                    new_face: sym("FT_New_Face\0").map(|p| std::mem::transmute::<P, unsafe extern "C" fn(P, *const c_char, c_long, *mut *mut FaceRec) -> c_int>(p)),
                    new_memory_face: std::mem::transmute::<P, unsafe extern "C" fn(P, *const u8, c_long, c_long, *mut *mut FaceRec) -> c_int>(sym("FT_New_Memory_Face\0")?),
                    set_char_size: std::mem::transmute::<P, unsafe extern "C" fn(*mut FaceRec, c_long, c_long, c_uint, c_uint) -> c_int>(sym("FT_Set_Char_Size\0")?),
                    select_size: sym("FT_Select_Size\0").map(|p| std::mem::transmute::<P, unsafe extern "C" fn(*mut FaceRec, c_int) -> c_int>(p)),
                    get_char_index: std::mem::transmute::<P, unsafe extern "C" fn(*mut FaceRec, c_ulong) -> c_uint>(sym("FT_Get_Char_Index\0")?),
                    load_glyph: std::mem::transmute::<P, unsafe extern "C" fn(*mut FaceRec, c_uint, i32) -> c_int>(sym("FT_Load_Glyph\0")?),
                    render_glyph: sym("FT_Render_Glyph\0").map(|p| std::mem::transmute::<P, unsafe extern "C" fn(*mut SlotRec, c_int) -> c_int>(p)),
                    done_face: sym("FT_Done_Face\0").map(|p| std::mem::transmute::<P, unsafe extern "C" fn(*mut FaceRec) -> c_int>(p)),
                };
                let mut lib: P = std::ptr::null_mut();
                if init(&mut lib) != 0 || lib.is_null() {
                    return None;
                }
                Some(Lib { lib, ..l })
            }
        };
        let res = load();
        if res.is_none() {
            // SAFETY: библиотека не используется, закрываем дескриптор
            unsafe { libc::dlclose(h) };
        }
        res
    })
    .as_ref()
}

/// лицо шрифта во FreeType; байты, если лицо открыто из памяти, держит само
pub struct Face {
    face: *mut FaceRec,
    /// текущий кегль в 1/64 px: ставится заново, только когда меняется
    size: std::sync::atomic::AtomicI64,
    /// ширина знаков в долях обычной (биты f32)
    kx: std::sync::atomic::AtomicU32,
    _data: Option<crate::font::Bytes>,
}

/// лица, которыми сейчас рисуют, по файлу и номеру: общий шрифт открывается один раз и закрывается,
/// когда от него ушёл последний
static FACES: Mutex<Vec<(String, u32, Weak<Face>)>> = Mutex::new(Vec::new());

fn shared(file: &str, index: u32, open: impl FnOnce() -> Option<Face>) -> Option<Arc<Face>> {
    let mut faces = FACES.lock().ok()?;
    faces.retain(|(.., f)| f.strong_count() > 0);
    if let Some(f) = faces.iter().find(|(f, i, _)| f == file && *i == index).and_then(|x| x.2.upgrade()) {
        return Some(f);
    }
    let f = Arc::new(open()?);
    faces.push((file.to_string(), index, Arc::downgrade(&f)));
    Some(f)
}

/// лицо уже прочитанного файла; None — FreeType нет или файл ему не по зубам
pub(crate) fn face(file: &str, data: crate::font::Bytes, index: u32) -> Option<Arc<Face>> {
    shared(file, index, || Face::new(data, index))
}

/// лицо шрифта напрямую из файла (FT_New_Face): FreeType потоково читает только нужные таблицы
/// и глифы с диска, не загружая целиком 10–30 МБ CJK/эмодзи-коллекцию в RAM
pub(crate) fn face_file(file: &str, index: u32) -> Option<Arc<Face>> {
    shared(file, index, || Face::from_file(file, index))
}

/// FT_Bitmap_Size: готовый размер растрового шрифта
#[repr(C)]
struct Strike {
    height: c_short,
    width: c_short,
    size: c_long,
    x_ppem: c_long,
    y_ppem: c_long,
}

impl Drop for Face {
    fn drop(&mut self) {
        let Some(done) = lib().and_then(|l| l.done_face) else { return };
        let _g = LOCK.lock();
        // SAFETY: лицо открыто этой библиотекой и больше никем не держится
        unsafe { done(self.face) };
    }
}

// SAFETY: лицо трогается только под `LOCK` (см. Lib)
unsafe impl Send for Face {}
unsafe impl Sync for Face {}

impl Face {
    /// index — как у fontconfig: номер в коллекции и, в старших 16 битах, именованный вариант
    fn new(data: crate::font::Bytes, index: u32) -> Option<Face> {
        let len = c_long::try_from(data.len()).ok()?;
        let idx = (u64::from(index) <= c_long::MAX as u64).then_some(index as c_long)?;
        let l = lib()?;
        let _g = LOCK.lock().ok()?;
        let mut f: *mut FaceRec = std::ptr::null_mut();
        // SAFETY: данные не меняются и живут дольше лица (_data закрывается после done_face); f заполняет FreeType
        let e = unsafe { (l.new_memory_face)(l.lib, data.as_ptr(), len, idx, &mut f) };
        (e == 0 && !f.is_null()).then(|| Face { face: f, size: std::sync::atomic::AtomicI64::new(0), kx: std::sync::atomic::AtomicU32::new(1f32.to_bits()), _data: Some(data) })
    }

    fn from_file(file: &str, index: u32) -> Option<Face> {
        let cpath = std::ffi::CString::new(file).ok()?;
        let idx = (u64::from(index) <= c_long::MAX as u64).then_some(index as c_long)?;
        let l = lib()?;
        let open = l.new_face?;
        let _g = LOCK.lock().ok()?;
        let mut f: *mut FaceRec = std::ptr::null_mut();
        // SAFETY: cpath — нуль-терминированный путь; FreeType сам управляет FILE*-потоком
        let e = unsafe { open(l.lib, cpath.as_ptr(), idx, &mut f) };
        (e == 0 && !f.is_null()).then(|| Face { face: f, size: std::sync::atomic::AtomicI64::new(0), kx: std::sync::atomic::AtomicU32::new(1f32.to_bits()), _data: None })
    }

    /// своё лицо, не общее: закрывается вместе со значением (digits.rs)
    pub(crate) fn open(file: &str, index: u32) -> Option<Face> {
        Face::from_file(file, index)
    }

    /// растровый шрифт: контуров нет, есть готовые размеры
    pub(crate) fn strike(&self) -> bool {
        // SAFETY: лицо живое, поля только читаются
        unsafe { (*self.face).face_flags & 1 == 0 && (*self.face).num_fixed_sizes > 0 }
    }

    /// знак как в шрифте: без хинтинга, полутона не тронуты; em 0 — крупнейший размер растрового
    pub(crate) fn plain(&self, em: f32, ch: char) -> Option<Glyph> {
        let l = lib()?;
        let strike = em == 0.0;
        let _g = LOCK.lock().ok()?;
        if strike {
            if self.size.load(std::sync::atomic::Ordering::Relaxed) != -2 {
                // SAFETY: available_sizes — массив из num_fixed_sizes записей FT_Bitmap_Size
                let best = unsafe {
                    let n = (*self.face).num_fixed_sizes;
                    let a = (*self.face).available_sizes as *const Strike;
                    if a.is_null() {
                        return None;
                    }
                    (0..n).max_by_key(|i| (*a.add(*i as usize)).height)?
                };
                // SAFETY: номер размера — из этого же массива
                if unsafe { (l.select_size?)(self.face, best) } != 0 {
                    return None;
                }
                self.size.store(-2, std::sync::atomic::Ordering::Relaxed);
            }
        } else if !self.set(l, em) {
            return None;
        }
        let flags = if strike { LOAD_RENDER } else { LOAD_RENDER | LOAD_NO_BITMAP | LOAD_NO_HINTING };
        // SAFETY: лицо живое, под замком; slot и bitmap читаются сразу после загрузки
        unsafe {
            let gi = (l.get_char_index)(self.face, ch as c_ulong);
            if gi == 0 || (l.load_glyph)(self.face, gi, flags) != 0 {
                return None;
            }
            let sp = (*self.face).glyph;
            if sp.is_null() {
                return None;
            }
            let s = &*sp;
            let adv = (s.advance[0].saturating_add(32) >> 6).clamp(0, 4096) as i32;
            let b = &s.bitmap;
            let (w, h) = (b.width as usize, b.rows as usize);
            let cov = match b.pixel_mode {
                PIXEL_MODE_GRAY => copy_bitmap(b.buffer, w, h, b.pitch),
                // бит на точку, старший — слева
                PIXEL_MODE_MONO => copy_bitmap(b.buffer, w.div_ceil(8), h, b.pitch).map(|bits| {
                    let row = w.div_ceil(8);
                    (0..w * h).map(|i| if bits[i / w * row + i % w / 8] >> (7 - i % w % 8) & 1 == 1 { 255 } else { 0 }).collect()
                }),
                _ => None,
            };
            Some(match cov {
                Some(cov) => Glyph { w: w as i32, h: h as i32, left: s.bitmap_left, top: s.bitmap_top.saturating_neg(), adv, cov, rgba: vec![] },
                None => Glyph { w: 0, h: 0, left: 0, top: 0, adv, cov: vec![], rgba: vec![] },
            })
        }
    }

    /// кегль em в пикселях; вызывается под замком
    fn set(&self, l: &Lib, em: f32) -> bool {
        let s = (em * 64.0).round().max(64.0) as c_long;
        // широкий шрифт сжат по горизонтали (squeeze): кегль по x свой
        let sx = (s as f32 * f32::from_bits(self.kx.load(std::sync::atomic::Ordering::Relaxed))).round().max(64.0) as c_long;
        let key = (sx as i64) << 32 | s as i64;
        if self.size.load(std::sync::atomic::Ordering::Relaxed) == key {
            return true;
        }
        // SAFETY: лицо живое, под замком
        let ok = unsafe { (l.set_char_size)(self.face, sx, s, 72, 72) } == 0;
        if ok {
            self.size.store(key, std::sync::atomic::Ordering::Relaxed);
        }
        ok
    }

    /// ширина знаков в долях обычной (1 — как есть)
    pub fn squeeze(&self, k: f32) {
        self.kx.store(k.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }

    /// подъём и спуск строки (px, уже прижатые к сетке) для кегля em
    pub fn metrics(&self, em: f32) -> Option<(i32, i32)> {
        let l = lib()?;
        let _g = LOCK.lock().ok()?;
        if !self.set(l, em) {
            return None;
        }
        // SAFETY: size заполнен после set_char_size; проверяем указатель перед разыменованием
        let sz = unsafe { (*self.face).size };
        if sz.is_null() {
            return None;
        }
        let m = unsafe { &(*sz).metrics };
        let asc = (m.ascender.saturating_add(32) >> 6).clamp(i32::MIN as c_long, i32::MAX as c_long) as i32;
        let desc = (m.descender.saturating_neg().saturating_add(32) >> 6).clamp(i32::MIN as c_long, i32::MAX as c_long) as i32;
        Some((asc, desc))
    }

    /// знак во FreeType: при pixel == true — без автохинтинга и с порогом ½ для пиксельных шрифтов
    pub fn glyph_mode(&self, em: f32, ch: char, pixel: bool) -> Option<Glyph> {
        let l = lib()?;
        let _g = LOCK.lock().ok()?;
        if !self.set(l, em) {
            return None;
        }
        let snap = l.render_glyph.filter(|_| !pixel);
        let flags = if pixel { LOAD_RENDER | LOAD_NO_BITMAP } else if snap.is_some() { LOAD_NO_BITMAP | HINT | SNAP } else { LOAD_RENDER | LOAD_NO_BITMAP | HINT };
        // SAFETY: лицо живое, под замком; slot и bitmap читаются сразу после загрузки
        unsafe {
            let gi = (l.get_char_index)(self.face, ch as c_ulong);
            if gi == 0 || (l.load_glyph)(self.face, gi, flags) != 0 {
                return None;
            }
            let sp = (*self.face).glyph;
            if sp.is_null() {
                return None;
            }
            if snap.is_some_and(|r| r(sp, 0) != 0) {
                return None;
            }
            let s = &*sp;
            let adv = (s.advance[0].saturating_add(32) >> 6).clamp(i32::MIN as c_long, i32::MAX as c_long) as i32;
            let b = &s.bitmap;
            let (w, h) = (b.width as usize, b.rows as usize);
            if b.pixel_mode == PIXEL_MODE_GRAY && w > 0 && h > 0 {
                if let (Ok(wi), Ok(hi), Some(mut cov)) = (i32::try_from(w), i32::try_from(h), copy_bitmap(b.buffer, w, h, b.pitch)) {
                    if pixel {
                        for p in &mut cov {
                            *p = if *p >= 128 { 255 } else { 0 };
                        }
                    }
                    return Some(Glyph { w: wi, h: hi, left: s.bitmap_left, top: s.bitmap_top.saturating_neg(), adv, cov, rgba: vec![] });
                }
            }
            Some(Glyph { w: 0, h: 0, left: 0, top: 0, adv, cov: vec![], rgba: vec![] })
        }
    }

    /// цветной растровый глиф (CBDT/CBLC вроде Noto Color Emoji) через FreeType FT_LOAD_COLOR;
    /// масштабируется до кегля em в предумноженный ARGB (как у Canvas)
    pub fn color_glyph(&self, em: f32, ch: char) -> Option<Glyph> {
        let l = lib()?;
        let _g = LOCK.lock().ok()?;
        // SAFETY: лицо живое, под замком
        unsafe {
            let fixed = (*self.face).num_fixed_sizes;
            if fixed > 0 {
                let sel = l.select_size?;
                if self.size.load(std::sync::atomic::Ordering::Relaxed) != -1 {
                    if sel(self.face, 0) != 0 {
                        return None;
                    }
                    self.size.store(-1, std::sync::atomic::Ordering::Relaxed);
                }
            } else if !self.set(l, em) {
                return None;
            }
            let gi = (l.get_char_index)(self.face, ch as c_ulong);
            if gi == 0 || (l.load_glyph)(self.face, gi, LOAD_RENDER | LOAD_COLOR) != 0 {
                return None;
            }
            let sp = (*self.face).glyph;
            if sp.is_null() {
                return None;
            }
            let b = &(*sp).bitmap;
            let (w, h) = (b.width as usize, b.rows as usize);
            if b.pixel_mode != PIXEL_MODE_BGRA || b.buffer.is_null() || w == 0 || h == 0 || w > 1024 || h > 1024 {
                return None;
            }
            let stride = b.pitch.unsigned_abs() as usize;
            if stride < w * 4 || stride > 4096 * 4 {
                return None;
            }
            let th = em.round().clamp(8.0, 128.0) as usize;
            let tw = ((w * th + h / 2) / h).clamp(1, 128);
            let mut rgba = vec![0u32; tw * th];
            // box-уменьшение предумноженного BGRA → предумноженный ARGB
            for dy in 0..th {
                let y0 = dy * h / th;
                let y1 = ((dy + 1) * h / th).max(y0 + 1).min(h);
                for dx in 0..tw {
                    let x0 = dx * w / tw;
                    let x1 = ((dx + 1) * w / tw).max(x0 + 1).min(w);
                    let (mut sa, mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
                    for sy in y0..y1 {
                        let src_row = if b.pitch >= 0 { sy } else { h - 1 - sy };
                        let row = b.buffer.add(src_row * stride);
                        for sx in x0..x1 {
                            let p = row.add(sx * 4);
                            sb += *p as u64;
                            sg += *p.add(1) as u64;
                            sr += *p.add(2) as u64;
                            sa += *p.add(3) as u64;
                            n += 1;
                        }
                    }
                    let div = n.max(1);
                    let (a, r, g, bl) = ((sa / div) as u32, (sr / div) as u32, (sg / div) as u32, (sb / div) as u32);
                    rgba[dy * tw + dx] = (a << 24) | (r << 16) | (g << 8) | bl;
                }
            }
            let (wi, hi) = (tw as i32, th as i32);
            Some(Glyph { w: wi, h: hi, left: 0, top: -(hi * 4 / 5), adv: wi + 2, cov: vec![], rgba })
        }
    }

    pub fn has_char(&self, ch: char) -> bool {
        let Some(l) = lib() else { return false };
        let Ok(_g) = LOCK.lock() else { return false };
        // SAFETY: лицо живое, под замком
        unsafe { (l.get_char_index)(self.face, ch as c_ulong) != 0 }
    }

    /// ширина знака (px, после хинтинга)
    pub fn advance(&self, em: f32, ch: char) -> Option<i32> {
        let l = lib()?;
        let _g = LOCK.lock().ok()?;
        if !self.set(l, em) {
            return None;
        }
        // SAFETY: как в glyph, без растра
        unsafe {
            let gi = (l.get_char_index)(self.face, ch as c_ulong);
            let flags = LOAD_NO_BITMAP | HINT | if l.render_glyph.is_some() { SNAP } else { 0 };
            if gi == 0 || (l.load_glyph)(self.face, gi, flags) != 0 {
                return None;
            }
            let sp = (*self.face).glyph;
            if sp.is_null() {
                return None;
            }
            Some((((*sp).advance[0].saturating_add(32) >> 6).clamp(i32::MIN as c_long, i32::MAX as c_long)) as i32)
        }
    }
}

/// копия растра FT_Bitmap в плотный буфер сверху вниз; при отрицательном pitch у FreeType
/// buffer указывает на нижнюю строку (младший адрес), а не на верхнюю
unsafe fn copy_bitmap(buf: *const u8, w: usize, h: usize, pitch: i32) -> Option<Vec<u8>> {
    const MAX_DIM: usize = 4096;
    let stride = pitch.unsigned_abs() as usize;
    if buf.is_null() || w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || stride < w || stride > MAX_DIM * 4 {
        return None;
    }
    let span = h.checked_mul(stride)?;
    if span > isize::MAX as usize {
        return None;
    }
    let total = w.checked_mul(h)?;
    let mut cov = vec![0u8; total];
    for y in 0..h {
        let src_row = if pitch >= 0 { y } else { h - 1 - y };
        let row = buf.add(src_row * stride);
        std::ptr::copy_nonoverlapping(row, cov.as_mut_ptr().add(y * w), w);
    }
    Some(cov)
}

#[cfg(test)]
mod tests {
    use super::copy_bitmap;

    #[test]
    fn copy_bitmap_handles_positive_and_negative_pitch() {
        // 2×2 с шагом 3 байта (1 байт выравнивания)
        let raw = [10u8, 20, 99, 30, 40, 88];
        let top_down = unsafe { copy_bitmap(raw.as_ptr(), 2, 2, 3) }.unwrap();
        assert_eq!(top_down, vec![10, 20, 30, 40]);

        // отрицательный pitch: в буфере строки лежат снизу вверх от buffer[0]
        let bottom_up = unsafe { copy_bitmap(raw.as_ptr(), 2, 2, -3) }.unwrap();
        assert_eq!(bottom_up, vec![30, 40, 10, 20]);

        // шаг меньше ширины, нулевые или гигантские размеры — безопасно None
        assert!(unsafe { copy_bitmap(raw.as_ptr(), 4, 2, 3) }.is_none());
        assert!(unsafe { copy_bitmap(std::ptr::null(), 2, 2, 2) }.is_none());
        assert!(unsafe { copy_bitmap(raw.as_ptr(), 5000, 2, 5000) }.is_none());
    }
}
