// Графика в shm-буфер. В пиксельном стиле — только целые пиксели, без сглаживания; что меняется
// в других стилях (углы, тени, значки), решает style.rs.
// Буфер — ARGB8888 с предумноженной альфой (как ждёт wl_shm), цвет C — обычный 0xAARRGGBB.

use crate::Dist;
use crate::font::{Fonts, Face};
use crate::style::{Corners, Shadow, Style};
use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct C(pub u32);

impl C {
    pub const fn hex(rgb: u32) -> C {
        C(0xff000000 | rgb)
    }
    pub fn from_f(r: f32, g: f32, b: f32) -> C {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        C(0xff000000 | q(r) << 16 | q(g) << 8 | q(b))
    }
    pub fn a(self) -> u32 {
        self.0 >> 24
    }
    pub fn rgbf(self) -> (f32, f32, f32) {
        (((self.0 >> 16) & 255) as f32 / 255.0, ((self.0 >> 8) & 255) as f32 / 255.0, (self.0 & 255) as f32 / 255.0)
    }
    pub fn alpha(self, a: f32) -> C {
        C(self.0 & 0xffffff | ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24)
    }
    /// умножить прозрачность
    pub fn fade(self, k: f32) -> C {
        C(self.0 & 0xffffff | ((self.a() as f32 * k.clamp(0.0, 1.0)).round() as u32) << 24)
    }
    pub fn lerp(self, o: C, t: f32) -> C {
        let t = t.clamp(0.0, 1.0);
        let ch = |s: u32| {
            let a = ((self.0 >> s) & 255) as f32;
            let b = ((o.0 >> s) & 255) as f32;
            ((a + (b - a) * t).round() as u32) << s
        };
        C(ch(24) | ch(16) | ch(8) | ch(0))
    }
    /// смешать только RGB с `o`, сохранив собственную альфу (блики/фаски полупрозрачных панелей)
    pub fn lerp_rgb(self, o: C, t: f32) -> C {
        let t = t.clamp(0.0, 1.0);
        let ch = |s: u32| {
            let a = ((self.0 >> s) & 255) as f32;
            let b = ((o.0 >> s) & 255) as f32;
            ((a + (b - a) * t).round() as u32) << s
        };
        C((self.0 & 0xff00_0000) | ch(16) | ch(8) | ch(0))
    }
    pub fn hex_str(self) -> String {
        format!("#{:06x}", self.0 & 0xffffff)
    }
    /// предумноженное значение для буфера
    pub fn premul(self) -> u32 {
        let a = self.a();
        if a == 255 {
            return self.0;
        }
        let m = |s: u32| (((self.0 >> s) & 255) * a + 127) / 255;
        a << 24 | m(16) << 16 | m(8) << 8 | m(0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl R {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> R {
        R { x, y, w, h }
    }
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x as f64 && py >= self.y as f64 && px < (self.x + self.w) as f64 && py < (self.y + self.h) as f64
    }
    pub fn inset(&self, d: i32) -> R {
        R::new(self.x + d, self.y + d, (self.w - 2 * d).max(0), (self.h - 2 * d).max(0))
    }
    pub fn inter(&self, o: &R) -> R {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = self.x.saturating_add(self.w).min(o.x.saturating_add(o.w));
        let y1 = self.y.saturating_add(self.h).min(o.y.saturating_add(o.h));
        R::new(x0, y0, x1.saturating_sub(x0).max(0), y1.saturating_sub(y0).max(0))
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn cy(&self) -> i32 {
        self.y + self.h / 2
    }
    pub fn empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

/// Готовая картинка: предумноженные ARGB-пиксели
#[derive(Clone)]
pub struct Img {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

/// подпись виджета (исходная строка), пояснение под ней и где он нарисован
pub struct Label {
    pub text: String,
    pub hint: String,
    pub r: R,
}

/// Холст. Все координаты — логические, а буфер бывает и физическим (`scaled`, экран с масштабом):
/// тогда каждый логический пиксель ложится целым блоком, а буквы, гладкие значки, скругления и
/// картинки рисуются сразу в полном разрешении экрана, без растяжения готового
pub struct Canvas<'a> {
    pub buf: &'a mut [u32],
    pub w: i32,
    pub h: i32,
    /// размер буфера в физических пикселях; без масштаба — те же w×h
    pw: i32,
    ph: i32,
    /// масштаб экрана (1 — буфер логический)
    k: f32,
    pub ox: i32,
    pub oy: i32,
    clip: R,
    clips: Vec<R>,
    /// общая прозрачность (ступенчатое появление панелей)
    pub opacity: f32,
    /// где под поверхностью размывать фон: только сами стеклянные панели, без полей под тенью
    pub blur: Vec<R>,
    /// самый нижний край зон Ui и строк текста с последнего сброса (до обрезки): так окно с
    /// прокруткой узнаёт, сколько содержимого нарисовала вкладка. Текст тоже в счёт: пояснение под
    /// последней кнопкой иначе оставалось за краем, и докрутить до него было нельзя
    pub reach: i32,
    /// подписи настроек с их местом: Some — виджеты записывают себя сюда (поиск по строкам)
    pub labels: Option<Vec<Label>>,
    /// цвет жёсткой тени (из темы, set_shade)
    pub shade: C,
    /// тень у букв (виджеты прямо на обоях): каждая буква сначала этим цветом на «пиксель
    /// шрифта» ниже и правее
    pub text_shade: Option<C>,
    /// углы, тени, значки (style.rs)
    pub style: Style,
}

/// проверка вёрстки для `shot --fit`: где лёг каждый текст (координаты буфера), под какой
/// обрезкой, в каком буфере и обрезан ли он многоточием или по числу строк
#[derive(Clone, Debug)]
pub struct Laid {
    pub r: R,
    pub clip: R,
    pub buf: usize,
    pub s: String,
    pub cut: bool,
    /// у обрезанного: сколько букв влезло (без многоточия)
    pub fit: usize,
    /// слой: диалог или фишка в руке поверх страницы начинают новый, тексты разных слоёв друг другу не мешают
    pub layer: u32,
}
static LAYER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static WATCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAID: std::sync::Mutex<Vec<Laid>> = std::sync::Mutex::new(Vec::new());

/// начать (или бросить) запись текстов; в обычной работе выключено и стоит один atomic load
pub fn watch_text(on: bool) {
    WATCH.store(on, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut l) = LAID.lock() {
        l.clear();
    }
}
pub fn take_text() -> Vec<Laid> {
    LAID.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default()
}
/// дальше рисуется поверх уже нарисованного (диалог, перетаскиваемое): для проверки вёрстки это не наложение
pub fn text_layer() {
    LAYER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// `shot --fit`: что не так с надписями, нарисованными с прошлого вызова: обрезана многоточием или по
/// числу строк, вылезла за свой клип, налезла на другую надпись того же слоя (тень той же строки — не наложение)
pub fn fit_report() -> Vec<String> {
    let laid = take_text();
    let vis: Vec<(R, &Laid)> = laid.iter().map(|l| (l.r.inter(&l.clip), l)).filter(|(r, _)| r.w > 0 && r.h > 0).collect();
    let mut out = vec![];
    for (_, l) in &vis {
        if l.cut && (l.s.contains("~/") || l.s.starts_with('/')) {
            // длинный путь и должен сокращаться многоточием
        } else if l.cut {
            out.push(format!("cut «{}» (fits {} of {})", l.s, l.fit, l.s.chars().count()));
        } else if l.r.x < l.clip.x || l.r.right() > l.clip.right() {
            out.push(format!("past the edge «{}»", l.s));
        }
    }
    // наложение считается по буквам, не по строке: у строки сверху и снизу поля, две строки подряд
    // (имя и подпись под ним) задевают друг друга только ими
    let ink = |r: &R| R::new(r.x, r.y + r.h / 4, r.w, r.h - r.h / 4 * 2);
    for (i, (ra, a)) in vis.iter().enumerate() {
        for (rb, b) in &vis[i + 1..] {
            if a.buf != b.buf || a.layer != b.layer || a.s == b.s {
                continue;
            }
            let o = ink(ra).inter(&ink(rb));
            if o.w >= 2 && o.h >= 3 {
                out.push(format!("overlap «{}» × «{}»", a.s, b.s));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}
/// последний записанный текст — обрезанная часть строки s
fn laid_cut(s: &str) {
    if !WATCH.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Ok(mut l) = LAID.lock() {
        if let Some(x) = l.last_mut() {
            x.cut = true;
            x.fit = x.s.chars().filter(|c| *c != '…').count();
            x.s = s.to_string();
        }
    }
}

/// цвет тени для всех новых холстов процесса: тема одна на процесс, а холстов много
static SHADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xb4000000);

pub fn set_shade(c: C) {
    SHADE.store(c.0, std::sync::atomic::Ordering::Relaxed);
}

/// узор проявления панелей (настройки → вид → эффекты)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reveal {
    /// матрица Байера 4×4 — исходный вид
    Dither,
    /// строки через одну, как развёртка старого экрана
    Scan,
    /// случайные клетки
    Noise,
    /// диагональ из угла со ступенчатым краем
    Wipe,
    /// Байер, но клетки вдвое крупнее
    Blocks,
    /// круг из середины
    Iris,
    /// створки от середины
    Split,
    /// столбцы сверху, каждый в свой срок
    Rain,
    /// сетка растущих ромбов
    Diamond,
    /// квадратная спираль из середины
    Spiral,
    /// плавно, по прозрачности (не пиксельные стили)
    Fade,
    /// сразу, без проявления
    Off,
}

impl Reveal {
    pub const ALL: [(&'static str, Reveal); 10] = [
        ("dither", Reveal::Dither),
        ("scan", Reveal::Scan),
        ("noise", Reveal::Noise),
        ("wipe", Reveal::Wipe),
        ("blocks", Reveal::Blocks),
        ("iris", Reveal::Iris),
        ("split", Reveal::Split),
        ("rain", Reveal::Rain),
        ("diamond", Reveal::Diamond),
        ("spiral", Reveal::Spiral),
    ];
    /// ALL — то, что предлагают настройки шелла; здесь ещё и то, что можно задать в style.json
    const REST: [(&'static str, Reveal); 2] = [("fade", Reveal::Fade), ("none", Reveal::Off)];
    fn any() -> impl Iterator<Item = &'static (&'static str, Reveal)> {
        Reveal::ALL.iter().chain(&Reveal::REST)
    }
    pub fn from_id(s: &str) -> Reveal {
        Reveal::any().find(|(id, _)| *id == s).map(|x| x.1).unwrap_or(Reveal::Dither)
    }
}

static REVEAL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static GRAIN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// узор и крупность клеток проявления для всего процесса; grain — множитель клетки (1–4)
pub fn set_reveal(r: Reveal, grain: i32) {
    let i = Reveal::any().position(|x| x.1 == r).unwrap_or(0) as u8;
    REVEAL.store(i, std::sync::atomic::Ordering::Relaxed);
    GRAIN.store(grain.clamp(1, 4) as u8, std::sync::atomic::Ordering::Relaxed);
}

fn reveal() -> (Reveal, i32) {
    let i = REVEAL.load(std::sync::atomic::Ordering::Relaxed) as usize;
    let r = Reveal::any().nth(i).map(|x| x.1).unwrap_or(Reveal::Dither);
    (r, GRAIN.load(std::sync::atomic::Ordering::Relaxed) as i32)
}

/// матрица Байера 4×4 (единая для холста, обоев, перекраски и превью)
pub const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
/// порядок строк при развёртке: через одну, потом в промежутки (как чересстрочный кадр)
const SCAN: [u8; 16] = [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15];

/// дешёвый хеш клетки: шум без генератора случайных чисел, одинаковый в каждом кадре
#[inline]
fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ (h >> 12)
}

impl<'a> Canvas<'a> {
    pub fn new(buf: &'a mut [u32], w: i32, h: i32) -> Canvas<'a> {
        let (w, h) = if w > 0 && h > 0 && (w as usize).checked_mul(h as usize).is_some_and(|n| n <= buf.len()) { (w, h) } else { (0, 0) };
        Canvas { buf, w, h, ox: 0, oy: 0, pw: w, ph: h, k: 1.0, clip: R::new(0, 0, w, h), clips: vec![], opacity: 1.0, blur: vec![], reach: 0, labels: None, shade: C(SHADE.load(std::sync::atomic::Ordering::Relaxed)), text_shade: None, style: crate::style::current() }
    }

    /// холст w×h поверх физического буфера pw×ph (`phys`): экран с масштабом
    pub fn scaled(buf: &'a mut [u32], (w, h): (i32, i32), (pw, ph): (i32, i32)) -> Canvas<'a> {
        if (pw, ph) == (w, h) || w <= 0 || h <= 0 {
            return Canvas::new(buf, w, h);
        }
        // проверка размера буфера — та же, что у обычного; не сошлась — рисовать некуда
        let mut cv = Canvas::new(buf, pw, ph);
        if cv.w > 0 {
            (cv.w, cv.h, cv.k) = (w, h, pw as f32 / w as f32);
            cv.clip = R::new(0, 0, w, h);
        }
        cv
    }

    /// размер буфера в физических пикселях
    pub fn phys_size(&self) -> (i32, i32) {
        (self.pw, self.ph)
    }

    /// масштаб экрана: во сколько раз буфер крупнее логического холста
    pub fn scale(&self) -> f32 {
        self.k
    }

    #[inline]
    fn hi(&self) -> bool {
        self.pw != self.w || self.ph != self.h
    }

    /// первая физическая точка логического столбца x (та же сетка, что у `upscale`)
    #[inline]
    fn mx(&self, x: i32) -> i32 {
        if self.pw == self.w { x } else { -((-(x as i64) * self.pw as i64).div_euclid(self.w as i64)) as i32 }
    }

    #[inline]
    fn my(&self, y: i32) -> i32 {
        if self.ph == self.h { y } else { -((-(y as i64) * self.ph as i64).div_euclid(self.h as i64)) as i32 }
    }

    /// логический прямоугольник буфера → физический (для damage_buffer и своих копий)
    #[inline]
    pub fn mr(&self, r: R) -> R {
        let (x, y) = (self.mx(r.x), self.my(r.y));
        R::new(x, y, self.mx(r.right()) - x, self.my(r.bottom()) - y)
    }

    /// толщина или радиус в физических пикселях: ненулевое не пропадает
    #[inline]
    fn ml(&self, n: i32) -> i32 {
        if self.k == 1.0 || n <= 0 { n } else { ((n as f32 * self.k).round() as i32).max(1) }
    }

    /// закрасить физический прямоугольник (уже обрезанный)
    fn paint(&mut self, r: R, src: u32) {
        let w = self.pw as usize;
        for y in r.y..r.bottom() {
            let row = y as usize * w;
            let line = &mut self.buf[row + r.x as usize..row + r.right() as usize];
            if src >> 24 == 255 {
                line.fill(src);
            } else {
                for p in line {
                    *p = over(*p, src);
                }
            }
        }
    }

    /// то же с обрезкой: r — физический, обрезка — текущая
    fn paint_in(&mut self, r: R, src: u32) {
        let r = r.inter(&self.mr(self.clip));
        if src >> 24 != 0 && !r.empty() {
            self.paint(r, src);
        }
    }

    /// физический пиксель внутри cl (физическая обрезка)
    #[inline]
    fn dot(&mut self, cl: &R, x: i32, y: i32, src: u32) {
        if x >= cl.x && y >= cl.y && x < cl.right() && y < cl.bottom() {
            self.blend_at(y as usize * self.pw as usize + x as usize, src);
        }
    }

    /// отражение одной точки: столбец x, из строки sy в строку dy (координаты буфера), ярче пола — с долей k
    pub fn mirror(&mut self, x: i32, dy: i32, sy: i32, k: f32) {
        let (to, from) = (self.mr(R::new(x, dy, 1, 1)), self.mr(R::new(x, sy, 1, 1)));
        for y in 0..to.h {
            for px in to.x..to.right() {
                let p = self.buf[((from.y + y.min(from.h - 1)) * self.pw + px) as usize];
                let d = ((to.y + y) * self.pw + px) as usize;
                if p != self.buf[d] {
                    self.buf[d] = over(self.buf[d], scale_premul(p, k));
                }
            }
        }
    }

    /// проявление панели: при k клетка видна, если её порог ниже k. Узор — из настроек
    /// (set_reveal): Байер, строки, шум, диагональ или крупные блоки
    pub fn dissolve(&mut self, k: f32, cell: i32) {
        let r = R::new(-self.ox, -self.oy, self.w, self.h);
        self.dissolve_rect(r, k, cell);
    }

    /// то же проявление, но только внутри r (появление отдельных значков, меню внутри окна)
    pub fn dissolve_rect(&mut self, r: R, k: f32, cell: i32) {
        let (style, grain) = reveal();
        self.dissolve_rect_as(r, k, cell, style, grain);
    }

    /// проявление своим узором (у каждой панели шелла он может быть свой); grain — крупность 1–4
    pub fn dissolve_as(&mut self, k: f32, cell: i32, style: Reveal, grain: i32) {
        let r = R::new(-self.ox, -self.oy, self.w, self.h);
        self.dissolve_rect_as(r, k, cell, style, grain);
    }

    /// то же внутри r (карточки уведомлений, образцы во вкладке анимаций)
    pub fn dissolve_rect_as(&mut self, r: R, k: f32, cell: i32, style: Reveal, grain: i32) {
        let grain = grain.clamp(1, 4) * if style == Reveal::Blocks { 2 } else { 1 };
        if k >= 1.0 {
            return;
        }
        let r = self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h).inter(&R::new(0, 0, self.w, self.h)));
        if r.empty() {
            return;
        }
        if style == Reveal::Off {
            return;
        }
        if style == Reveal::Fade {
            let m = (k.clamp(0.0, 1.0) * 256.0) as u32;
            for y in r.y..r.bottom() {
                let row = (y * self.pw + r.x) as usize;
                for p in &mut self.buf[row..row + r.w as usize] {
                    let v = *p;
                    let rb = (((v & 0x00ff_00ff) * m) >> 8) & 0x00ff_00ff;
                    let ag = (((v >> 8 & 0x00ff_00ff) * m) >> 8) & 0x00ff_00ff;
                    *p = ag << 8 | rb;
                }
            }
            return;
        }
        let cell = self.ml((cell * grain).max(1));
        // порог клетки в 0..256; клетка видна, если порог < lvl
        let lvl = (k.clamp(0.0, 1.0) * 256.0) as i32;
        // три способа, по замерам самый быстрый для своего узора (tools: шелл ~0.2–0.3 мс на
        // панель 780×560): Байер — поштучно по таблице, строки и диагональ — отрезками нулей
        // (сплошные куски), шум — маской без ветвлений
        if matches!(style, Reveal::Dither | Reveal::Blocks) {
            // узор периодичен по X с периодом 4*cell: один компактный буфер без вложенных Vec,
            // порог BAYER[by][bx]*16 >= lvl без floor-квантизации на концах диапазона
            let period = (4 * cell) as usize;
            let mut pat = [false; 4 * 64];
            let small = period <= 64;
            let mut heap_pat = if small { Vec::new() } else { vec![false; 4 * period] };
            let buf_pat: &mut [bool] = if small { &mut pat[..4 * period] } else { &mut heap_pat };
            for by in 0..4 {
                for i in 0..period {
                    buf_pat[by * period + i] = (BAYER[by][((i as i32 / cell) & 3) as usize] as i32 * 16) >= lvl;
                }
            }
            let w = self.pw;
            for y in r.y..r.bottom() {
                let by = (((y - r.y) / cell) & 3) as usize;
                let hide = &buf_pat[by * period..(by + 1) * period];
                let row = (y * w + r.x) as usize;
                let line = &mut self.buf[row..row + r.w as usize];
                for chunk in line.chunks_mut(period) {
                    for (p, &h) in chunk.iter_mut().zip(hide) {
                        if h {
                            *p = 0;
                        }
                    }
                }
            }
            return;
        }
        let (cols, rows) = ((r.w + cell - 1) / cell, (r.h + cell - 1) / cell);
        let span = (cols + rows).max(1);
        // круг: дальний угол — последним
        let reach = 220.0 / ((cols * cols + rows * rows) as f32).sqrt().max(1.0);
        let bayer = |cx: i32, cy: i32| BAYER[(cy & 3) as usize][(cx & 3) as usize] as i32;
        let th = |cx: i32, cy: i32| match style {
            Reveal::Scan => SCAN[(cy & 15) as usize] as i32 * 16,
            Reveal::Noise => (hash(cx, cy) & 255) as i32,
            Reveal::Iris => {
                let (dx, dy) = ((2 * cx - cols) as f32, (2 * cy - rows) as f32);
                ((dx * dx + dy * dy).sqrt() * reach) as i32 + bayer(cx, cy) * 2
            }
            Reveal::Split => (2 * cx - cols).abs() * 215 / cols.max(1) + bayer(cx, cy) * 2,
            Reveal::Rain => (hash(cx / 2, 7) & 127) as i32 + cy * 127 / rows.max(1),
            Reveal::Diamond => ((cx % 10 - 5).abs() + (cy % 10 - 5).abs()) * 17 + (cx + cy) * 80 / span,
            Reveal::Spiral => {
                // квадратные кольца по 4 клетки; внутри кольца — по часовой от левого верхнего угла
                let (dx, dy) = (cx - cols / 2, cy - rows / 2);
                let m = dx.abs().max(dy.abs());
                let along = if dy == -m { dx + m } else if dx == m { dy + 3 * m } else if dy == m { 5 * m - dx } else { 7 * m - dy };
                ((m / 4) * 255 + along * 255 / (8 * m).max(1)) / (cols.max(rows) / 8 + 1)
            }
            // диагональ сверху-слева, край — ступенями Байера
            _ => ((cx + cy) * 200 / span) + bayer(cx, cy) * 3,
        };
        if style == Reveal::Noise {
            let mut keep = vec![0u32; r.w as usize];
            for y in r.y..r.bottom() {
                let ly = y - r.y;
                if ly % cell == 0 {
                    for cx in 0..cols {
                        let m = if th(cx, ly / cell) >= lvl { 0 } else { u32::MAX };
                        keep[(cx * cell) as usize..((cx + 1) * cell).min(r.w) as usize].fill(m);
                    }
                }
                let row = (y * self.pw + r.x) as usize;
                for (p, &m) in self.buf[row..row + r.w as usize].iter_mut().zip(&keep) {
                    *p &= m;
                }
            }
            return;
        }
        let mut runs: Vec<(usize, usize)> = Vec::with_capacity(cols as usize);
        for y in r.y..r.bottom() {
            let ly = y - r.y;
            if ly % cell == 0 {
                runs.clear();
                for cx in 0..cols {
                    if th(cx, ly / cell) >= lvl {
                        let (a, b) = ((cx * cell) as usize, ((cx + 1) * cell).min(r.w) as usize);
                        match runs.last_mut() {
                            Some(last) if last.1 == a => last.1 = b,
                            _ => runs.push((a, b)),
                        }
                    }
                }
            }
            let row = (y * self.pw + r.x) as usize;
            let line = &mut self.buf[row..row + r.w as usize];
            for &(a, b) in &runs {
                line[a..b].fill(0);
            }
        }
    }

    /// строки развёртки: каждая вторая строка темнее на долю k (только где что-то нарисовано;
    /// предумноженный цвет — множим каналы, альфу не трогаем)
    pub fn scanlines(&mut self, k: f32) {
        if self.w <= 0 || self.h <= 0 {
            return;
        }
        let m = ((1.0 - k.clamp(0.0, 1.0)) * 256.0) as u32;
        for y in (1..self.h).step_by(2).flat_map(|y| self.my(y)..self.my(y + 1)).collect::<Vec<_>>() {
            let row = (y * self.pw) as usize;
            for p in &mut self.buf[row..row + self.pw as usize] {
                let v = *p;
                if v >> 24 == 0 {
                    continue;
                }
                let rb = (((v & 0x00ff_00ff) * m) >> 8) & 0x00ff_00ff;
                let g = (((v & 0x0000_ff00) * m) >> 8) & 0x0000_ff00;
                *p = (v & 0xff00_0000) | rb | g;
            }
        }
    }

    /// пунктир по контуру («бегущие муравьи»): phase сдвигает штрихи
    pub fn ants(&mut self, r: R, c: C, dash: i32, phase: i32) {
        let d = dash.max(1);
        let on = |i: i32| ((i + phase).rem_euclid(2 * d)) < d;
        for i in 0..r.w {
            if on(i) {
                self.fill(R::new(r.x + i, r.y, 1, 1), c);
            }
            if on(i + r.h) {
                self.fill(R::new(r.right() - 1 - i, r.bottom() - 1, 1, 1), c);
            }
        }
        for j in 0..r.h {
            if on(j + r.w) {
                self.fill(R::new(r.right() - 1, r.y + j, 1, 1), c);
            }
            if on(j) {
                self.fill(R::new(r.x, r.bottom() - 1 - j, 1, 1), c);
            }
        }
    }

    pub fn clear(&mut self, c: C) {
        let v = c.premul();
        self.buf.fill(v);
    }

    /// стереть прямоугольник до прозрачного (fill прозрачным ничего не делает)
    pub fn erase(&mut self, r: R) {
        self.set(r, C(0));
    }

    pub fn push_clip(&mut self, r: R) {
        self.clips.push(self.clip);
        let r = R::new(r.x + self.ox, r.y + self.oy, r.w, r.h);
        self.clip = self.clip.inter(&r);
    }
    /// текущая обрезка в координатах буфера (как у зон Ui)
    pub fn clip_rect(&self) -> R {
        self.clip
    }
    pub fn pop_clip(&mut self) {
        if let Some(c) = self.clips.pop() {
            self.clip = c;
        }
    }

    #[inline]
    fn blend_at(&mut self, i: usize, src: u32) {
        self.buf[i] = over(self.buf[i], src);
    }

    fn eff(&self, c: C) -> u32 {
        if self.opacity >= 1.0 {
            c.premul()
        } else {
            c.fade(self.opacity).premul()
        }
    }

    pub fn fill(&mut self, r: R, c: C) {
        if c.a() == 0 {
            return;
        }
        let r = R::new(r.x + self.ox, r.y + self.oy, r.w, r.h).inter(&self.clip);
        if !r.empty() {
            self.paint(self.mr(r), self.eff(c));
        }
    }

    /// заменить пиксели (без смешивания) — «дырка» в прозрачность
    pub fn set(&mut self, r: R, c: C) {
        let r = R::new(r.x + self.ox, r.y + self.oy, r.w, r.h).inter(&self.clip);
        if r.empty() {
            return;
        }
        let (r, src, w) = (self.mr(r), c.premul(), self.pw as usize);
        for y in r.y..r.bottom() {
            let row = y as usize * w;
            self.buf[row + r.x as usize..row + r.right() as usize].fill(src);
        }
    }

    /// пиксель с готовой (уже предумноженной) альфой — для текста и картинок
    #[inline]
    fn put(&mut self, x: i32, y: i32, src: u32) {
        let x = x + self.ox;
        let y = y + self.oy;
        if x < self.clip.x || y < self.clip.y || x >= self.clip.x + self.clip.w || y >= self.clip.y + self.clip.h {
            return;
        }
        if self.hi() {
            return self.paint(self.mr(R::new(x, y, 1, 1)), src);
        }
        self.blend_at(y as usize * self.w as usize + x as usize, src);
    }

    pub fn outline(&mut self, r: R, c: C, s: i32) {
        self.fill(R::new(r.x, r.y, r.w, s), c);
        self.fill(R::new(r.x, r.bottom() - s, r.w, s), c);
        self.fill(R::new(r.x, r.y + s, s, r.h - 2 * s), c);
        self.fill(R::new(r.right() - s, r.y + s, s, r.h - 2 * s), c);
    }

    /// прямоугольник со срезанными углами (px.rs notched_fill)
    pub fn notched(&mut self, r: R, n: i32, c: C) {
        match self.style.corners {
            Corners::Square => return self.fill(r, c),
            Corners::Round => return self.rounded(r, self.rad(r, n), c),
            Corners::Notch => {}
        }
        if r.w <= 2 * n || r.h <= 2 * n {
            self.fill(r, c);
            return;
        }
        self.fill(R::new(r.x + n, r.y, r.w - 2 * n, r.h), c);
        self.fill(R::new(r.x, r.y + n, n, r.h - 2 * n), c);
        self.fill(R::new(r.right() - n, r.y + n, n, r.h - 2 * n), c);
    }

    /// фаска a без фаски b: жёсткая тень только там, где её не закрывает панель. Под полупрозрачным
    /// стеклом тень иначе просвечивает второй рамкой со сдвигом (#16)
    pub fn notched_minus(&mut self, a: R, b: R, n: i32, c: C) {
        if a.empty() {
            return;
        }
        let n = if self.style.corners == Corners::Square { 0 } else { n };
        let span = |r: R, y: i32| -> Option<(i32, i32)> {
            if y < r.y || y >= r.bottom() {
                return None;
            }
            let cut = r.w > 2 * n && r.h > 2 * n && (y < r.y + n || y >= r.bottom() - n);
            Some(if cut { (r.x + n, r.right() - n) } else { (r.x, r.right()) })
        };
        // полосы, внутри которых обе строки не меняются
        let mut ys = [a.y, a.y + n, a.bottom() - n, a.bottom(), b.y, b.y + n, b.bottom() - n, b.bottom()].map(|y| y.clamp(a.y, a.bottom()));
        ys.sort_unstable();
        for w in ys.windows(2) {
            let (y0, y1) = (w[0], w[1]);
            let Some((a0, a1)) = span(a, y0).filter(|_| y1 > y0) else { continue };
            match span(b, y0) {
                Some((b0, b1)) if b0 < a1 && b1 > a0 => {
                    if b0 > a0 {
                        self.fill(R::new(a0, y0, b0 - a0, y1 - y0), c);
                    }
                    if b1 < a1 {
                        self.fill(R::new(b1, y0, a1 - b1, y1 - y0), c);
                    }
                }
                _ => self.fill(R::new(a0, y0, a1 - a0, y1 - y0), c),
            }
        }
    }

    /// размыть фон под r (углы с фаской n остаются чистыми)
    pub fn blur_rect(&mut self, r: R, n: i32) {
        let rad = self.rad(r, n);
        let n = if self.style.corners == Corners::Square { 0 } else { n };
        let r = R::new(r.x + self.ox, r.y + self.oy, r.w, r.h);
        if self.blur.iter().any(|b| b.x <= r.x && b.y <= r.y && b.right() >= r.right() && b.bottom() >= r.bottom()) {
            return;
        }
        if self.style.corners == Corners::Round && rad > 0 {
            // скругление лесенкой: размытие не вылезает за углы
            self.blur.push(R::new(r.x, r.y + rad, r.w, r.h - 2 * rad));
            for j in 0..rad {
                let d = rad as f32 - 0.5 - j as f32;
                let cut = rad - ((rad * rad) as f32 - d * d).max(0.0).sqrt().round() as i32;
                self.blur.push(R::new(r.x + cut, r.y + j, r.w - 2 * cut, 1));
                self.blur.push(R::new(r.x + cut, r.bottom() - 1 - j, r.w - 2 * cut, 1));
            }
        } else if n > 0 {
            self.blur.push(R::new(r.x, r.y + n, r.w, r.h - 2 * n));
            self.blur.push(R::new(r.x + n, r.y, r.w - 2 * n, r.h));
        } else {
            self.blur.push(r);
        }
    }

    /// радиус скругления для фаски n: мелкие элементы круглятся меньше панелей
    fn rad(&self, r: R, n: i32) -> i32 {
        if self.style.corners != Corners::Round || n <= 0 {
            return 0;
        }
        (self.style.radius as i32 * n / 2).min(r.w / 2).min(r.h / 2).max(0)
    }

    /// скруглённый прямоугольник со сглаженными углами
    pub fn rounded(&mut self, r: R, rad: i32, c: C) {
        if rad <= 0 {
            return self.fill(r, c);
        }
        if r.empty() {
            return;
        }
        let r = self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h));
        let (rad, src) = (self.ml(rad).min(r.w / 2).min(r.h / 2), self.eff(c));
        self.paint_in(R::new(r.x, r.y + rad, r.w, r.h - 2 * rad), src);
        self.paint_in(R::new(r.x + rad, r.y, r.w - 2 * rad, rad), src);
        self.paint_in(R::new(r.x + rad, r.bottom() - rad, r.w - 2 * rad, rad), src);
        self.round_corners(r, rad, 0, src, true);
    }

    /// углы физического r: кольцо между радиусами rad и inner (0 — сплошной угол); low — и нижние
    fn round_corners(&mut self, r: R, rad: i32, inner: i32, src: u32, low: bool) {
        let cl = self.mr(self.clip);
        for j in 0..rad {
            for i in 0..rad {
                let (dx, dy) = (rad as f32 - i as f32 - 0.5, rad as f32 - j as f32 - 0.5);
                let d = (dx * dx + dy * dy).sqrt();
                let mut cov = (rad as f32 - d + 0.5).clamp(0.0, 1.0);
                if inner > 0 {
                    cov -= (inner as f32 - d + 0.5).clamp(0.0, 1.0);
                }
                if cov <= 0.0 {
                    continue;
                }
                let p = if cov >= 1.0 { src } else { scale_premul(src, cov) };
                self.dot(&cl, r.x + i, r.y + j, p);
                self.dot(&cl, r.right() - 1 - i, r.y + j, p);
                if low {
                    self.dot(&cl, r.x + i, r.bottom() - 1 - j, p);
                    self.dot(&cl, r.right() - 1 - i, r.bottom() - 1 - j, p);
                }
            }
        }
    }

    /// размытая тень: кольца наружу от панели, под самой панелью её нет (стекло не темнеет)
    fn soft_shadow(&mut self, r: R, rad: i32, spread: i32) {
        let c = self.shade;
        let r = self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h));
        let (rad, spread) = (self.ml(rad), self.ml(spread));
        for i in 1..=spread {
            let k = (spread - i + 1) as f32 / spread as f32;
            let ring = self.eff(c.fade(0.55 * k * k));
            self.ring(R::new(r.x - i, r.y - i, r.w + 2 * i, r.h + 2 * i), rad + i, 1, ring);
        }
    }

    /// контур толщиной s со скруглёнными углами
    fn round_ring(&mut self, r: R, rad: i32, s: i32, c: C) {
        let r = self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h));
        let (rad, s, src) = (self.ml(rad).min(r.w / 2).min(r.h / 2), self.ml(s), self.eff(c));
        self.ring(r, rad, s, src);
    }

    /// контур физического прямоугольника
    fn ring(&mut self, r: R, rad: i32, s: i32, src: u32) {
        let m = rad.max(s);
        self.paint_in(R::new(r.x + rad, r.y, r.w - 2 * rad, s), src);
        self.paint_in(R::new(r.x + rad, r.bottom() - s, r.w - 2 * rad, s), src);
        self.paint_in(R::new(r.x, r.y + m, s, r.h - 2 * m), src);
        self.paint_in(R::new(r.right() - s, r.y + m, s, r.h - 2 * m), src);
        self.round_corners(r, rad, rad - s, src, true);
    }

    pub fn pxbox(&mut self, r: R, st: &BoxStyle) {
        if self.style.corners != Corners::Notch || self.style.shadow != Shadow::Hard {
            return self.box_styled(r, st);
        }
        let n = st.notch;
        // стеклянная панель с тенью — верхний уровень, под ней размытие
        if st.shadow > 0 && st.fill.a() < 255 {
            self.blur_rect(r, n);
        }
        if st.shadow > 0 && !st.pressed {
            self.notched_minus(R::new(r.x + st.shadow, r.y + st.shadow, r.w, r.h), r, n, self.shade);
        }
        self.notched(r, n, st.fill);
        if st.bevel && self.style.bevel {
            let hi = st.fill.lerp_rgb(C(0xffffffff), if st.pressed { 0.0 } else { 0.22 });
            let lo = st.fill.lerp_rgb(C(0xff000000), if st.pressed { 0.1 } else { 0.45 });
            self.fill(R::new(r.x + n, r.y, r.w - 2 * n, 1), hi);
            self.fill(R::new(r.x, r.y + n, 1, r.h - 2 * n), hi);
            self.fill(R::new(r.x + n, r.bottom() - 1, r.w - 2 * n, 1), lo);
            self.fill(R::new(r.right() - 1, r.y + n, 1, r.h - 2 * n), lo);
        }
        let s = st.stroke;
        if s > 0 && st.outline.a() > 0 {
            let o = st.outline;
            self.fill(R::new(r.x + n, r.y, r.w - 2 * n, s), o);
            self.fill(R::new(r.x + n, r.bottom() - s, r.w - 2 * n, s), o);
            self.fill(R::new(r.x, r.y + n, s, r.h - 2 * n), o);
            self.fill(R::new(r.right() - s, r.y + n, s, r.h - 2 * n), o);
            if n > s {
                let k = n - s;
                self.fill(R::new(r.x + s, r.y + s, k, k), o);
                self.fill(R::new(r.right() - n, r.y + s, k, k), o);
                self.fill(R::new(r.x + s, r.bottom() - n, k, k), o);
                self.fill(R::new(r.right() - n, r.bottom() - n, k, k), o);
            }
        }
    }

    /// pxbox не пиксельных стилей: те же стекло и обводка, а углы и тень — из стиля
    fn box_styled(&mut self, r: R, st: &BoxStyle) {
        let n = if self.style.corners == Corners::Square { 0 } else { st.notch };
        let rad = self.rad(r, n);
        if st.shadow > 0 && st.fill.a() < 255 {
            self.blur_rect(r, n);
        }
        if st.shadow > 0 && !st.pressed {
            match self.style.shadow {
                Shadow::Hard => self.notched_minus(R::new(r.x + st.shadow, r.y + st.shadow, r.w, r.h), r, n, self.shade),
                Shadow::Soft => self.soft_shadow(r, rad, st.shadow * 3),
                Shadow::Off => {}
            }
        }
        self.notched(r, n, st.fill);
        if st.bevel && self.style.bevel {
            let hi = st.fill.lerp_rgb(C(0xffffffff), if st.pressed { 0.0 } else { 0.22 });
            let lo = st.fill.lerp_rgb(C(0xff000000), if st.pressed { 0.1 } else { 0.45 });
            let m = n.max(rad);
            self.fill(R::new(r.x + m, r.y, r.w - 2 * m, 1), hi);
            self.fill(R::new(r.x, r.y + m, 1, r.h - 2 * m), hi);
            self.fill(R::new(r.x + m, r.bottom() - 1, r.w - 2 * m, 1), lo);
            self.fill(R::new(r.right() - 1, r.y + m, 1, r.h - 2 * m), lo);
        }
        let s = st.stroke;
        if s > 0 && st.outline.a() > 0 {
            match self.style.corners {
                Corners::Round if rad > s => self.round_ring(r, rad, s, st.outline),
                Corners::Notch => {
                    let o = st.outline;
                    self.fill(R::new(r.x + n, r.y, r.w - 2 * n, s), o);
                    self.fill(R::new(r.x + n, r.bottom() - s, r.w - 2 * n, s), o);
                    self.fill(R::new(r.x, r.y + n, s, r.h - 2 * n), o);
                    self.fill(R::new(r.right() - s, r.y + n, s, r.h - 2 * n), o);
                    if n > s {
                        let k = n - s;
                        self.fill(R::new(r.x + s, r.y + s, k, k), o);
                        self.fill(R::new(r.right() - n, r.y + s, k, k), o);
                        self.fill(R::new(r.x + s, r.bottom() - n, k, k), o);
                        self.fill(R::new(r.right() - n, r.bottom() - n, k, k), o);
                    }
                }
                _ => self.round_ring(r, 0, s, st.outline),
            }
        }
    }

    /// иконка 7×7 из битмапа в единой пиксельной сетке с Tiny5 (в сглаженных стилях — вектор/скругление)
    pub fn icon(&mut self, name: &str, x: i32, y: i32, cell: i32, c: C) {
        if self.style.smooth {
            return self.icon_smooth(name, x, y, cell, c);
        }
        if let Some(rows) = icon7(name) {
            for (j, row) in rows.iter().enumerate() {
                for (i, ch) in row.bytes().enumerate() {
                    if ch == b'#' {
                        self.fill(R::new(x + i as i32 * cell, y + j as i32 * cell, cell, cell), c);
                    }
                }
            }
        }
    }
    fn icon_smooth(&mut self, name: &str, x: i32, y: i32, cell: i32, c: C) {
        if cell <= 0 || cell > 64 {
            return;
        }
        let src = self.eff(c);
        let size = self.ml(7 * cell);
        let (x, y, cl) = (self.mx(x + self.ox), self.my(y + self.oy), self.mr(self.clip));
        ICONS.with(|m| {
            let mut m = m.borrow_mut();
            // у экранов с дробным масштабом свои размеры; больше десятка разом — остатки прошлых
            if m.len() > 12 && !m.contains_key(&size) {
                m.clear();
            }
            let by_size = m.entry(size).or_default();
            if by_size.len() > 256 {
                by_size.clear();
            }
            if !by_size.contains_key(name) {
                let cov = smooth_vector(name, size)
                    .or_else(|| icon7(name).map(|rows| smooth_glyph(rows, size)))
                    .unwrap_or_default();
                by_size.insert(name.to_string(), cov);
            }
            let Some(cov) = by_size.get(name) else { return };
            if cov.len() != (size * size) as usize {
                return;
            }
            for j in 0..size {
                for i in 0..size {
                    let v = cov[(j * size + i) as usize];
                    if v > 0 {
                        self.dot(&cl, x + i, y + j, if v == 255 { src } else { scale_premul(src, v as f32 / 255.0) });
                    }
                }
            }
        });
    }

    /// батарейка: в пиксельном виде — клетками 10×7 с фасками и «пипкой», в гладком (#57) — скруглённый корпус
    #[allow(clippy::too_many_arguments)]
    pub fn battery(&mut self, x: i32, y: i32, cell: i32, frac: f32, body: C, fill: C, empty: C) {
        if self.style.smooth {
            let (bw, bh) = (10 * cell, 7 * cell);
            let t = (cell / 2).max(1);
            self.rounded(R::new(x, y, bw, bh), cell, body);
            self.rounded(R::new(x + t, y + t, (bw - t * 2).max(1), (bh - t * 2).max(1)), (cell - 1).max(0), empty);
            self.rounded(R::new(x + bw, y + 2 * cell, cell, 3 * cell), (cell / 2).max(1), body);
            let inner_w = (bw - t * 4).max(0);
            let fw = ((inner_w as f32 * frac.clamp(0.0, 1.0)).round() as i32).clamp(0, inner_w);
            if fw > 0 {
                self.rounded(R::new(x + t * 2, y + t * 2, fw, (bh - t * 4).max(1)), (cell / 2).max(0), fill);
            }
            return;
        }
        let c = |i: i32, j: i32, w: i32, h: i32| R::new(x + i * cell, y + j * cell, w * cell, h * cell);
        for r in [c(1, 0, 8, 1), c(1, 6, 8, 1), c(0, 1, 1, 5), c(9, 1, 1, 5), c(10, 2, 1, 3)] {
            self.fill(r, body);
        }
        let lit = if frac <= 0.0 { 0 } else { ((frac.min(1.0) * 6.0).ceil() as i32).max(1) };
        for k in 0..6 {
            self.fill(c(2 + k, 2, 1, 3), if k < lit { fill } else { empty });
        }
    }
    /// иконка по центру прямоугольника
    pub fn icon_in(&mut self, name: &str, r: R, cell: i32, c: C) {
        let s = 7 * cell;
        self.icon(name, r.x + (r.w - s) / 2, r.y + (r.h - s) / 2, cell, c);
    }

    pub fn image(&mut self, img: &Img, x: i32, y: i32, k: f32) {
        if img.w <= 0 || img.h <= 0 || (img.w as usize).checked_mul(img.h as usize).is_none_or(|n| img.px.len() < n) {
            return;
        }
        if self.hi() && self.style.smooth {
            return self.image_linear(img, R::new(x, y, img.w, img.h), k);
        }
        let k = k * self.opacity;
        for j in 0..img.h {
            for i in 0..img.w {
                let p = img.px[(j * img.w + i) as usize];
                if p >> 24 == 0 {
                    continue;
                }
                let p = if k >= 1.0 { p } else { scale_premul(p, k) };
                self.put(x + i, y + j, p);
            }
        }
    }

    /// снимок в прямоугольник r — без клеток, при любом масштабе экрана
    pub fn photo(&mut self, p: &std::rc::Rc<crate::photo::Photo>, r: R) {
        self.photo_if(p, r, |_, _| true);
    }

    /// то же, но только точки, для которых keep(x, y) от угла снимка: круг, срезанные углы, проявление клетками
    pub fn photo_if(&mut self, p: &std::rc::Rc<crate::photo::Photo>, r: R, keep: impl Fn(i32, i32) -> bool) {
        if r.empty() {
            return;
        }
        let to = self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h));
        let (img, k, cl) = (p.at(to.w, to.h), self.opacity, self.mr(self.clip));
        for y in 0..to.h {
            let ly = y * r.h / to.h;
            for x in 0..to.w {
                if keep(x * r.w / to.w, ly) {
                    let c = img.px[(y * to.w + x) as usize];
                    self.dot(&cl, to.x + x, to.y + y, if k >= 1.0 { c } else { scale_premul(c, k) });
                }
            }
        }
    }

    /// картинка в r с плавным переходом между точками: гладкие стили на экране с масштабом
    fn image_linear(&mut self, img: &Img, r: R, k: f32) {
        let to = self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h));
        let d = to.inter(&self.mr(self.clip));
        let k = k * self.opacity;
        if d.empty() || k <= 0.0 {
            return;
        }
        let cols: Vec<_> = (d.x..d.right()).map(|x| lerp_at(x - to.x, to.w, img.w)).collect();
        for y in d.y..d.bottom() {
            let (ya, yb, ty) = lerp_at(y - to.y, to.h, img.h);
            let w = img.w as usize;
            let (ra, rb) = (&img.px[ya * w..ya * w + w], &img.px[yb * w..yb * w + w]);
            let row = (y * self.pw + d.x) as usize;
            for (i, &(xa, xb, tx)) in cols.iter().enumerate() {
                let p = lerp_px(lerp_px(ra[xa], ra[xb], tx), lerp_px(rb[xa], rb[xb], tx), ty);
                if p >> 24 != 0 {
                    self.blend_at(row + i, if k >= 1.0 { p } else { scale_premul(p, k) });
                }
            }
        }
    }

    /// непрозрачная картинка 1:1 — построчным копированием (замороженный экран)
    pub fn blit(&mut self, img: &Img, x: i32, y: i32) {
        if img.w <= 0 || img.h <= 0 || (img.w as usize).checked_mul(img.h as usize).is_none_or(|n| img.px.len() < n) {
            return;
        }
        if self.hi() {
            return self.image_fast(img, R::new(x, y, img.w, img.h));
        }
        let x = x + self.ox;
        let y = y + self.oy;
        let c = self.clip.inter(&R::new(x, y, img.w, img.h));
        if c.empty() {
            return;
        }
        let w = self.w as usize;
        for row in c.y..c.bottom() {
            let sy = (row - y) as usize;
            let sx = (c.x - x) as usize;
            let src = &img.px[sy * img.w as usize + sx..sy * img.w as usize + sx + c.w as usize];
            let d = row as usize * w + c.x as usize;
            self.buf[d..d + c.w as usize].copy_from_slice(src);
        }
    }

    /// картинка, растянутая без сглаживания в прямоугольник (обои, обложки)
    pub fn image_scaled(&mut self, img: &Img, r: R, k: f32) {
        if img.w <= 0 || img.h <= 0 || r.empty() || (img.w as usize).checked_mul(img.h as usize).is_none_or(|n| img.px.len() < n) {
            return;
        }
        let k = k * self.opacity;
        let iw = img.w as usize;
        let (r, cl) = (self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h)), self.mr(self.clip));
        let xs: Vec<usize> = (0..r.w).map(|i| ((i as i64 * img.w as i64 / r.w as i64) as usize).min(iw - 1)).collect();
        for j in 0..r.h {
            let sy = ((j as i64 * img.h as i64 / r.h as i64) as usize).min(img.h as usize - 1);
            let row = &img.px[sy * iw..(sy + 1) * iw];
            for (i, &sx) in xs.iter().enumerate() {
                let p = row[sx];
                if p >> 24 == 0 {
                    continue;
                }
                let p = if k >= 1.0 { p } else { scale_premul(p, k) };
                self.dot(&cl, r.x + i as i32, r.y + j, p);
            }
        }
    }

    /// картинка в дробный прямоугольник (x, y, w, h): каждый пиксель холста — среднее исходника по своей
    /// площади. Значок дока растёт на доли пикселя за кадр и не дрожит, а у пиксельного значка клетки
    /// остаются клетками: сглажены только их границы
    pub fn image_smooth_at(&mut self, img: &Img, (x, y): (f32, f32), (w, h): (f32, f32), k: f32) {
        let k = k * self.opacity;
        if img.w <= 0 || img.h <= 0 || k <= 0.0 || !(w >= 0.5 && h >= 0.5) || (img.w as usize).checked_mul(img.h as usize).is_none_or(|n| img.px.len() < n) {
            return;
        }
        // дальше всё — в физических пикселях буфера
        let (kx, ky) = (self.pw as f32 / self.w.max(1) as f32, self.ph as f32 / self.h.max(1) as f32);
        let (x, y, w, h) = ((x + self.ox as f32) * kx, (y + self.oy as f32) * ky, w * kx, h * ky);
        let cl = self.mr(self.clip);
        let (sx, sy) = (img.w as f32 / w, img.h as f32 / h);
        // веса пикселей исходника на каждый столбец и строку холста: одним массивом на ось
        type Spans = (Vec<std::ops::Range<usize>>, Vec<(usize, f32)>);
        let spans = |d0: i32, d1: i32, o: f32, scale: f32, n: i32| -> Spans {
            let (mut ranges, mut weights) = (Vec::with_capacity((d1 - d0) as usize), Vec::with_capacity((d1 - d0 + n) as usize));
            for d in d0..d1 {
                let a = ((d as f32 - o) * scale).max(0.0);
                let b = ((d as f32 + 1.0 - o) * scale).min(n as f32);
                let start = weights.len();
                for i in a as i32..(b.ceil() as i32).min(n) {
                    let part = b.min(i as f32 + 1.0) - a.max(i as f32);
                    if part > 0.0 {
                        weights.push((i as usize, part));
                    }
                }
                ranges.push(start..weights.len());
            }
            (ranges, weights)
        };
        let (x0, x1) = ((x.floor() as i32).max(cl.x), ((x + w).ceil() as i32).min(cl.right()));
        let (y0, y1) = ((y.floor() as i32).max(cl.y), ((y + h).ceil() as i32).min(cl.bottom()));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (cols, cw) = spans(x0, x1, x, sx, img.w);
        let (rows, rw) = spans(y0, y1, y, sy, img.h);
        // площадь пикселя холста в пикселях исходника: недобор — прозрачный край
        let area = sx * sy;
        for (dy, rv) in rows.iter().enumerate() {
            let dst = (y0 as usize + dy) * self.pw as usize + x0 as usize;
            for (dx, cv) in cols.iter().enumerate() {
                let mut s = [0.0f32; 4];
                for &(iy, wy) in &rw[rv.clone()] {
                    let row = iy * img.w as usize;
                    for &(ix, wx) in &cw[cv.clone()] {
                        let p = img.px[row + ix];
                        if p == 0 {
                            continue;
                        }
                        let q = wx * wy;
                        for (v, sh) in s.iter_mut().zip([24, 16, 8, 0]) {
                            *v += (p >> sh & 255) as f32 * q;
                        }
                    }
                }
                if s[0] < area * 0.5 {
                    continue;
                }
                let p = s.iter().fold(0u32, |p, v| p << 8 | ((v / area).round() as u32).min(255));
                self.blend_at(dst + dx, if k >= 1.0 { p } else { scale_premul(p, k) });
            }
        }
    }

    /// плашка с круглыми углами лесенкой: клетка ступеньки `cell`, радиус `rad` — в пикселях. Так
    /// скругляют в пиксельном рисунке: крупный радиус, но без единого полупрозрачного пикселя
    pub fn stepped(&mut self, r: R, cell: i32, rad: i32, st: &BoxStyle) {
        let cell = cell.max(1);
        let n = (rad.min(r.w / 2).min(r.h / 2) / cell).max(0);
        // на сколько отступает от края строка y плашки r (внутри углов — по кругу, целыми клетками)
        let cut = |r: R, y: i32| -> i32 {
            let row = (y - r.y).min(r.bottom() - 1 - y) / cell;
            if row >= n {
                return 0;
            }
            let d = n as f32 - 0.5 - row as f32;
            (n - ((n * n) as f32 - d * d).max(0.0).sqrt().round() as i32) * cell
        };
        let span = |r: R, y: i32| (y >= r.y && y < r.bottom()).then(|| (r.x + cut(r, y), r.right() - cut(r, y)));
        if st.shadow > 0 && st.fill.a() < 255 {
            self.blur_stepped(r, cell, rad);
        }
        if st.shadow > 0 && !st.pressed {
            let sh = R::new(r.x + st.shadow, r.y + st.shadow, r.w, r.h);
            for y in sh.y..sh.bottom() {
                let Some((a0, a1)) = span(sh, y) else { continue };
                let (p0, p1) = span(r, y).unwrap_or((a1, a1));
                self.fill(R::new(a0, y, p0.min(a1) - a0, 1), self.shade);
                self.fill(R::new(p1.max(a0), y, a1 - p1.max(a0), 1), self.shade);
            }
        }
        for y in r.y..r.bottom() {
            let Some((x0, x1)) = span(r, y) else { continue };
            self.fill(R::new(x0, y, x1 - x0, 1), st.fill);
            if st.outline.a() == 0 || st.stroke <= 0 {
                continue;
            }
            let s = st.stroke;
            // край строки и то, чем она выступает за соседние: рамка без разрывов на ступеньках
            let (up, down) = (span(r, y - s), span(r, y + s));
            let (Some(u), Some(d)) = (up, down) else {
                self.fill(R::new(x0, y, x1 - x0, 1), st.outline);
                continue;
            };
            let left = (x0 + s).max(u.0).max(d.0).min(x1);
            let right = (x1 - s).min(u.1).min(d.1).max(left);
            self.fill(R::new(x0, y, left - x0, 1), st.outline);
            self.fill(R::new(right, y, x1 - right, 1), st.outline);
        }
    }

    /// размытие фона ровно под плашкой `stepped`
    pub fn blur_stepped(&mut self, r: R, cell: i32, rad: i32) {
        let cell = cell.max(1);
        let n = (rad.min(r.w / 2).min(r.h / 2) / cell).max(0);
        let r = R::new(r.x + self.ox, r.y + self.oy, r.w, r.h);
        self.blur.push(R::new(r.x, r.y + n * cell, r.w, r.h - 2 * n * cell));
        for row in 0..n {
            let d = n as f32 - 0.5 - row as f32;
            let cut = (n - ((n * n) as f32 - d * d).max(0.0).sqrt().round() as i32) * cell;
            self.blur.push(R::new(r.x + cut, r.y + row * cell, r.w - 2 * cut, cell));
            self.blur.push(R::new(r.x + cut, r.bottom() - (row + 1) * cell, r.w - 2 * cut, cell));
        }
    }

    /// картинка ближайшим соседом на r без смешивания и прозрачности (обои на весь экран):
    /// строка картинки пересчитывается один раз, её повтор — копия готовой строки, при равной
    /// ширине — копия строки целиком. На 1080p это ~1 мс против ~10 у image_scaled
    pub fn image_fast(&mut self, img: &Img, r: R) {
        if img.w <= 0 || img.h <= 0 || r.empty() || (img.w as usize).checked_mul(img.h as usize).is_none_or(|n| img.px.len() < n) {
            return;
        }
        let o = self.mr(R::new(r.x + self.ox, r.y + self.oy, r.w, r.h));
        let d = o.inter(&self.mr(self.clip));
        if d.empty() {
            return;
        }
        let (w, n, iw) = (self.pw as usize, d.w as usize, img.w as usize);
        let same = img.w == o.w;
        let xs: Vec<usize> = if same { vec![] } else { (d.x..d.right()).map(|x| (((x - o.x) as i64 * img.w as i64 / o.w as i64) as usize).min(iw - 1)).collect() };
        let mut prev: Option<(i32, usize)> = None;
        for y in d.y..d.bottom() {
            let sy = (((y - o.y) as i64 * img.h as i64 / o.h as i64) as i32).clamp(0, img.h - 1);
            let row = y as usize * w + d.x as usize;
            if let Some((py, prow)) = prev.filter(|p| p.0 == sy) {
                self.buf.copy_within(prow..prow + n, row);
                prev = Some((py, row));
                continue;
            }
            let src = &img.px[sy as usize * iw..(sy as usize + 1) * iw];
            if same {
                let a = (d.x - o.x) as usize;
                self.buf[row..row + n].copy_from_slice(&src[a..a + n]);
            } else {
                for (p, &sx) in self.buf[row..row + n].iter_mut().zip(&xs) {
                    *p = src[sx];
                }
            }
            prev = Some((sy, row));
        }
    }

    // ── текст ───────────────────────────────────────────────────────────────
    /// строка от левого края; y — верх строки высотой face.line(). Возвращает ширину.
    pub fn text(&mut self, fonts: &mut Fonts, face: Face, x: i32, y: i32, s: &str, c: C) -> i32 {
        if let Some(sh) = self.text_shade {
            // сдвиг — на «пиксель» шрифта: у Tiny5 это 1/8 кегля, у мелкого текста — 1 px
            let d = (fonts.line(face) / 16).max(1);
            self.glyphs(fonts, face, x + d, y + d, s, sh);
        }
        let w = self.glyphs(fonts, face, x, y, s, c);
        if w > 0 {
            self.reach = self.reach.max(y + fonts.line(face));
        }
        if WATCH.load(std::sync::atomic::Ordering::Relaxed) && w > 0 {
            let r = R::new(x + self.ox, y + self.oy, w, fonts.line(face));
            if let Ok(mut l) = LAID.lock() {
                l.push(Laid { r, clip: self.clip, buf: self.buf.as_ptr() as usize, s: s.to_string(), cut: false, fit: 0, layer: LAYER.load(std::sync::atomic::Ordering::Relaxed) });
            }
        }
        w
    }

    fn glyphs(&mut self, fonts: &mut Fonts, face: Face, x: i32, y: i32, s: &str, c: C) -> i32 {
        let col = self.eff(c);
        let mut pen = x;
        let base = y + fonts.ascent(face);
        let hi = self.hi();
        for ch in s.chars() {
            if ch == '\n' {
                continue;
            }
            if hi {
                // буква — в размере экрана; место под неё — логическое, как у вёрстки
                let adv = fonts.advance(face, ch);
                if let Some(g) = fonts.glyph_at(face, ch, self.k) {
                    let slot = ((adv as f32 * self.k - g.adv as f32) / 2.0).round() as i32;
                    self.stamp(g, self.mx(pen + self.ox) + slot, self.my(base + self.oy), col);
                    pen += adv;
                    continue;
                }
            }
            let g = fonts.glyph(face, ch);
            if let Some(g) = g {
                let gx = pen + g.left;
                let gy = base + g.top;
                if !g.rgba.is_empty() {
                    let op = self.opacity;
                    for j in 0..g.h {
                        for i in 0..g.w {
                            let p = g.rgba[(j * g.w + i) as usize];
                            if (p >> 24) == 0 {
                                continue;
                            }
                            let p = if op < 1.0 { scale_premul(p, op) } else { p };
                            self.put(gx + i, gy + j, p);
                        }
                    }
                } else {
                    for j in 0..g.h {
                        for i in 0..g.w {
                            let cov = g.cov[(j * g.w + i) as usize];
                            if cov == 0 {
                                continue;
                            }
                            let p = if cov == 255 { col } else { scale_premul(col, cov as f32 / 255.0) };
                            self.put(gx + i, gy + j, p);
                        }
                    }
                }
                pen += g.adv;
            }
        }
        pen - x
    }

    /// готовый знак в физических пикселях: x — перо, base — базовая линия
    fn stamp(&mut self, g: &crate::font::Glyph, x: i32, base: i32, col: u32) {
        let (cl, x, y, op) = (self.mr(self.clip), x + g.left, base + g.top, self.opacity);
        for j in 0..g.h {
            for i in 0..g.w {
                let at = (j * g.w + i) as usize;
                let p = if g.rgba.is_empty() {
                    match g.cov[at] {
                        0 => continue,
                        255 => col,
                        cov => scale_premul(col, cov as f32 / 255.0),
                    }
                } else if op < 1.0 {
                    scale_premul(g.rgba[at], op)
                } else {
                    g.rgba[at]
                };
                self.dot(&cl, x + i, y + j, p);
            }
        }
    }

    /// цифры своим шрифтом (digits.rs): base — базовая линия, big — кегль шелла, под высоту которого они встают
    pub fn digits(&mut self, d: &mut crate::digits::Digits, big: u16, (x, base): (i32, i32), s: &str, c: C) -> i32 {
        let passes = [self.text_shade.map(|sh| (sh, (big as i32 / 14).max(1))), Some((c, 0))];
        let mut w = 0;
        for (c, off) in passes.into_iter().flatten() {
            let col = self.eff(c);
            let mut pen = x + off;
            for ch in s.chars() {
                if self.hi() && !d.is_pixel() {
                    let adv = d.glyph(big, ch).adv;
                    let g = d.glyph_at(big, self.k, ch);
                    let slot = ((adv as f32 * self.k - g.adv as f32) / 2.0).round() as i32;
                    self.stamp(g, self.mx(pen + self.ox) + slot, self.my(base + off + self.oy), col);
                    pen += adv;
                    continue;
                }
                let g = d.glyph(big, ch);
                for (i, cov) in g.cov.iter().enumerate().filter(|(_, v)| **v > 0) {
                    let p = if *cov == 255 { col } else { scale_premul(col, *cov as f32 / 255.0) };
                    self.put(pen + g.left + i as i32 % g.w, base + off + g.top + i as i32 / g.w, p);
                }
                pen += g.adv;
            }
            w = pen - x - off;
        }
        self.reach = self.reach.max(base);
        w
    }

    /// текст, отцентрированный по вертикали в r; обрезается многоточием по ширине r
    pub fn text_in(&mut self, fonts: &mut Fonts, face: Face, r: R, s: &str, c: C) -> i32 {
        let sw = fonts.width(face, s);
        self.text_in_w(fonts, face, r, s, sw, c)
    }
    /// то же с заранее посчитанной шириной `sw` (без повторного обхода строки)
    pub fn text_in_w(&mut self, fonts: &mut Fonts, face: Face, r: R, s: &str, sw: i32, c: C) -> i32 {
        let y = r.y + (r.h - fonts.line(face)) / 2;
        if sw <= r.w {
            self.text(fonts, face, r.x, y, s, c)
        } else {
            let e = fonts.elide(face, s, r.w);
            let w = self.text(fonts, face, r.x, y, &e, c);
            if w > 0 {
                laid_cut(s);
            }
            w
        }
    }
    pub fn text_center(&mut self, fonts: &mut Fonts, face: Face, r: R, s: &str, c: C) -> i32 {
        let sw = fonts.width(face, s);
        let w = sw.min(r.w);
        self.text_in_w(fonts, face, R::new(r.x + (r.w - w) / 2, r.y, w, r.h), s, sw, c)
    }
    pub fn text_right(&mut self, fonts: &mut Fonts, face: Face, r: R, s: &str, c: C) -> i32 {
        let sw = fonts.width(face, s);
        let w = sw.min(r.w);
        self.text_in_w(fonts, face, R::new(r.right() - w, r.y, w, r.h), s, sw, c)
    }
    /// перенос по словам; возвращает высоту
    pub fn text_wrap(&mut self, fonts: &mut Fonts, face: Face, r: R, s: &str, c: C, max_lines: usize) -> i32 {
        let lines = fonts.wrap(face, s, r.w, max_lines);
        let lh = fonts.line(face) + 2;
        for (i, l) in lines.iter().enumerate() {
            self.text(fonts, face, r.x, r.y + i as i32 * lh, l, c);
        }
        // не влезло в max_lines: хвост пропал
        let solid = |t: &str| t.chars().filter(|c| !c.is_whitespace()).count();
        if WATCH.load(std::sync::atomic::Ordering::Relaxed) && lines.iter().map(|l| solid(l)).sum::<usize>() < solid(s) {
            laid_cut(s);
        }
        lines.len() as i32 * lh
    }

    // ── составные элементы ───────────────────────────────────────────────
    /// шапка окна: матовая полоса и линия снизу
    pub fn header(&mut self, t: &Theme, r: R) {
        let rad = self.rad(r, 2).saturating_sub(1).min(r.h.saturating_sub(1)).max(0);
        if rad > 0 {
            let br = R::new(r.x + self.ox, r.y + self.oy, r.w, r.h);
            let covered = self.blur.iter().any(|b| b.x <= br.x && b.y <= br.y && b.right() >= br.right() && b.bottom() >= br.bottom());
            if !covered {
                self.blur.push(R::new(br.x, br.y + rad, br.w, br.h - rad));
                for j in 0..rad {
                    let d = rad as f32 - 0.5 - j as f32;
                    let cut = rad - ((rad * rad) as f32 - d * d).max(0.0).sqrt().round() as i32;
                    self.blur.push(R::new(br.x + cut, br.y + j, br.w - 2 * cut, 1));
                }
            }
            let src = self.eff(t.glass_panel());
            let (p, rad) = (self.mr(br), self.ml(rad));
            self.paint_in(R::new(p.x, p.y + rad, p.w, p.h - rad), src);
            self.paint_in(R::new(p.x + rad, p.y, p.w - 2 * rad, rad), src);
            self.round_corners(p, rad, 0, src, false);
        } else {
            self.blur_rect(r, 0);
            self.fill(r, t.glass_panel());
        }
        self.fill(R::new(r.x, r.bottom() - 1, r.w, 1), t.border);
    }

    /// сегментная шкала с блеском сверху; пустые клетки видны
    pub fn gauge(&mut self, r: R, segments: i32, value: f32, c: C, empty: C, gap: i32) {
        let v = value.clamp(0.0, 1.0);
        if !self.style.cells {
            self.notched(r, 2, empty);
            let fw = (r.w as f32 * v).round() as i32;
            if fw > 0 {
                // обрезаем по fw полную форму, чтобы при малых значениях заливка не вылезала за углы пустой шкалы
                self.push_clip(R::new(r.x, r.y, fw, r.h));
                self.notched(r, 2, c);
                self.pop_clip();
            }
            return;
        }
        let segs = segments.max(1);
        let usable = (r.w - gap * (segs - 1)).max(segs);
        let base = usable / segs;
        let rem = usable % segs;
        let mut x = r.x;
        for i in 0..segs {
            let cw = base + i32::from(i < rem);
            let cell = R::new(x, r.y, cw, r.h);
            self.fill(cell, empty);
            let amount = (v * segs as f32 - i as f32).clamp(0.0, 1.0);
            let fw = (cell.w as f32 * amount).round() as i32;
            if fw > 0 {
                self.fill(R::new(x, r.y, fw, r.h), c);
                self.fill(R::new(x, r.y, fw, 1), c.lerp_rgb(C(0xffffffff), 0.35));
            }
            x += cw + gap;
        }
    }

    /// пунктирный разделитель бара
    pub fn sep(&mut self, x: i32, cy: i32, c: C) {
        for i in 0..4 {
            self.fill(R::new(x, cy - 8 + i * 4, 2, 2), c);
        }
    }
}

/// src поверх d (оба предумножены)
#[inline]
pub fn over(d: u32, src: u32) -> u32 {
    let sa = src >> 24;
    if sa == 255 {
        return src;
    }
    if sa == 0 {
        return d;
    }
    let inv = 255 - sa;
    let ch = |s: u32| {
        let sv = (src >> s) & 255;
        let dv = (d >> s) & 255;
        ((sv + (dv * inv + 127) / 255).min(255)) << s
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}

#[inline]
pub fn scale_premul(p: u32, k: f32) -> u32 {
    let m = |s: u32| ((((p >> s) & 255) as f32 * k).round() as u32).min(255) << s;
    m(24) | m(16) | m(8) | m(0)
}

thread_local! {
    /// сглаженные значки: размер в физических пикселях → (имя → покрытие); поиск по &str без аллокации String на попадании
    static ICONS: std::cell::RefCell<std::collections::HashMap<i32, std::collections::HashMap<String, Vec<u8>>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// битмап 7×7 → сглаженное покрытие: маска с запасом, размытие и порог (углы круглятся), затем
/// усреднение до размера значка
fn smooth_glyph(rows: &[&str; 7], size: i32) -> Vec<u8> {
    const OVER: i32 = 4;
    let size = size.max(1);
    let cell = (size + 6) / 7;
    let n = 7 * cell * OVER;
    let mut mask = vec![0u8; (n * n) as usize];
    for (j, row) in rows.iter().enumerate() {
        for (i, ch) in row.bytes().enumerate() {
            if ch != b'#' {
                continue;
            }
            let (x0, y0) = (i as i32 * cell * OVER, j as i32 * cell * OVER);
            for y in y0..y0 + cell * OVER {
                let a = (y * n + x0) as usize;
                mask[a..a + (cell * OVER) as usize].fill(1);
            }
        }
    }
    // сумма по окну (две суммы по осям: окно размером с треть клетки)
    let rad = (cell * OVER / 3).max(1);
    let wide = 2 * rad + 1;
    let mut acc = vec![0u32; ((n + 1) * (n + 1)) as usize];
    for y in 0..n {
        let mut line = 0u32;
        for x in 0..n {
            line += mask[(y * n + x) as usize] as u32;
            acc[((y + 1) * (n + 1) + x + 1) as usize] = acc[(y * (n + 1) + x + 1) as usize] + line;
        }
    }
    let area = |x0: i32, y0: i32, x1: i32, y1: i32| -> u32 {
        let (x0, y0, x1, y1) = (x0.clamp(0, n), y0.clamp(0, n), x1.clamp(0, n), y1.clamp(0, n));
        let at = |x: i32, y: i32| acc[(y * (n + 1) + x) as usize];
        at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0)
    };
    // размер не кратен семи (дробный масштаб экрана): маска чуть крупнее, точки берутся пропорционально
    let at = |v: i32| ((2 * v + 1) * n) / (2 * size * OVER);
    let mut out = vec![0u8; (size * size) as usize];
    for j in 0..size {
        for i in 0..size {
            let mut hit = 0;
            for sy in 0..OVER {
                for sx in 0..OVER {
                    let (px, py) = (at(i * OVER + sx), at(j * OVER + sy));
                    if area(px - rad, py - rad, px - rad + wide, py - rad + wide) * 2 >= (wide * wide) as u32 {
                        hit += 1;
                    }
                }
            }
            out[(j * size + i) as usize] = (hit * 255 / (OVER * OVER)) as u8;
        }
    }
    out
}

type SegFn<'a> = &'a dyn Fn(f32, f32, f32, f32, f32, f32) -> f32;
type BoxFn<'a> = &'a dyn Fn(f32, f32, f32, f32, f32, f32, f32) -> f32;
type SdfIcon = fn(f32, f32, SegFn<'_>, BoxFn<'_>) -> f32;

/// гладкие векторные значки для нейтрального вида (#57): 4× суперсэмплинг по SDF, без пиксельной сетки
fn smooth_vector(name: &str, size: i32) -> Option<Vec<u8>> {
    if !(7..=1024).contains(&size) {
        return None;
    }
    let sd_seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let (pax, pay, bax, bay) = (px - ax, py - ay, bx - ax, by - ay);
        let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay).max(1e-6)).clamp(0.0, 1.0);
        (pax - bax * h).dist(pay - bay * h)
    };
    let sd_box = |px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32| -> f32 {
        let qx = (px - cx).abs() - hx + r;
        let qy = (py - cy).abs() - hy + r;
        qx.max(0.0).dist(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    };
    let eval: SdfIcon = match name {
        "power" => |x, y, seg, _| {
            let r = (x - 0.5).dist(y - 0.54);
            let ring = (r - 0.34).abs() - 0.075;
            let gap = if y < 0.48 && (x - 0.5).abs() < 0.16 { 1.0 } else { ring };
            gap.min(seg(x, y, 0.5, 0.12, 0.5, 0.48) - 0.075)
        },
        "gear" => |x, y, _, _| {
            let (dx, dy) = (x - 0.5, y - 0.5);
            let r = dx.dist(dy);
            let ang = dy.atan2(dx);
            let teeth = 0.055 * (ang * 6.0).cos();
            let outer = r - (0.37 + teeth);
            let hole = 0.16 - r;
            outer.max(hole)
        },
        "menu" => |x, y, seg, _| {
            seg(x, y, 0.14, 0.24, 0.86, 0.24)
                .min(seg(x, y, 0.14, 0.50, 0.86, 0.50))
                .min(seg(x, y, 0.14, 0.76, 0.86, 0.76))
                - 0.068
        },
        "search" => |x, y, seg, _| {
            let ring = ((x - 0.42).dist(y - 0.42) - 0.24).abs() - 0.07;
            ring.min(seg(x, y, 0.60, 0.60, 0.86, 0.86) - 0.075)
        },
        "close" => |x, y, seg, _| seg(x, y, 0.20, 0.20, 0.80, 0.80).min(seg(x, y, 0.80, 0.20, 0.20, 0.80)) - 0.075,
        "check" => |x, y, seg, _| seg(x, y, 0.16, 0.54, 0.40, 0.78).min(seg(x, y, 0.40, 0.78, 0.84, 0.24)) - 0.08,
        "plus" => |x, y, seg, _| seg(x, y, 0.5, 0.16, 0.5, 0.84).min(seg(x, y, 0.16, 0.5, 0.84, 0.5)) - 0.075,
        "sun" => |x, y, seg, _| {
            let mut d = (x - 0.5).dist(y - 0.5) - 0.20;
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (c, s) = (a.cos(), a.sin());
                d = d.min(seg(x, y, 0.5 + c * 0.30, 0.5 + s * 0.30, 0.5 + c * 0.44, 0.5 + s * 0.44) - 0.055);
            }
            d
        },
        "moon" => |x, y, _, _| {
            let a = (x - 0.48).dist(y - 0.50) - 0.34;
            let b = 0.29 - (x - 0.64).dist(y - 0.40);
            a.max(b)
        },
        "lock" => |x, y, _, bx| {
            let body = bx(x, y, 0.5, 0.66, 0.32, 0.22, 0.07);
            let sh = (((x - 0.5).dist(y - 0.38) - 0.19).abs() - 0.065).max(y - 0.48);
            body.min(sh)
        },
        "up" => |x, y, seg, _| seg(x, y, 0.20, 0.66, 0.50, 0.34).min(seg(x, y, 0.50, 0.34, 0.80, 0.66)) - 0.075,
        "down" => |x, y, seg, _| seg(x, y, 0.20, 0.34, 0.50, 0.66).min(seg(x, y, 0.50, 0.66, 0.80, 0.34)) - 0.075,
        "left" => |x, y, seg, _| seg(x, y, 0.66, 0.20, 0.34, 0.50).min(seg(x, y, 0.34, 0.50, 0.66, 0.80)) - 0.075,
        "right" => |x, y, seg, _| seg(x, y, 0.34, 0.20, 0.66, 0.50).min(seg(x, y, 0.66, 0.50, 0.34, 0.80)) - 0.075,
        "speaker" => |x, y, seg, _| {
            let cone = seg(x, y, 0.22, 0.50, 0.48, 0.26).min(seg(x, y, 0.22, 0.50, 0.48, 0.74)).min(seg(x, y, 0.48, 0.26, 0.48, 0.74)) - 0.075;
            let fill = if (0.20..=0.50).contains(&x) && (y - 0.5).abs() <= 0.14 + (x - 0.20).max(0.0) * 0.42 { -0.05 } else { cone };
            let r = (x - 0.54).dist(y - 0.5);
            let w1 = if x > 0.58 && (y - 0.5).abs() < (x - 0.52) * 1.1 { (r - 0.17).abs() - 0.055 } else { 1.0 };
            let w2 = if x > 0.64 && (y - 0.5).abs() < (x - 0.52) * 1.2 { (r - 0.31).abs() - 0.055 } else { 1.0 };
            fill.min(w1).min(w2)
        },
        "mute" => |x, y, seg, _| {
            let cone: f32 = if (0.18..=0.48).contains(&x) && (y - 0.5).abs() <= 0.13 + (x - 0.18).max(0.0) * 0.42 { -0.05 } else { 1.0 };
            let cross = seg(x, y, 0.58, 0.34, 0.84, 0.66).min(seg(x, y, 0.84, 0.34, 0.58, 0.66)) - 0.065;
            cone.min(cross)
        },
        "wifi" => |x, y, _, _| {
            let r = (x - 0.5).dist(y - 0.78);
            let dot = r - 0.085;
            let ang = (x - 0.5).abs() <= (0.78 - y) * 1.15 && y < 0.76;
            let a1 = if ang { (r - 0.28).abs() - 0.058 } else { 1.0 };
            let a2 = if ang { (r - 0.49).abs() - 0.058 } else { 1.0 };
            dot.min(a1).min(a2)
        },
        "bell" => |x, y, seg, bx| {
            let dome = ((x - 0.5).dist((y - 0.44) * 0.9) - 0.24).max(y - 0.62);
            let brim = seg(x, y, 0.18, 0.66, 0.82, 0.66) - 0.06;
            let clapper = (x - 0.5).dist(y - 0.80) - 0.08;
            let body = bx(x, y, 0.5, 0.53, 0.24, 0.13, 0.04);
            dome.min(body).min(brim).min(clapper)
        },
        "bellx" => |x, y, seg, bx| {
            let dome = ((x - 0.5).dist((y - 0.44) * 0.9) - 0.23).max(y - 0.62);
            let brim = seg(x, y, 0.20, 0.66, 0.80, 0.66) - 0.055;
            let body = bx(x, y, 0.5, 0.53, 0.23, 0.12, 0.04);
            let slash = seg(x, y, 0.16, 0.16, 0.84, 0.84) - 0.07;
            dome.min(body).min(brim).min(slash)
        },
        "clock" => |x, y, seg, _| {
            let ring = ((x - 0.5).dist(y - 0.5) - 0.36).abs() - 0.065;
            let hands = seg(x, y, 0.5, 0.5, 0.5, 0.26).min(seg(x, y, 0.5, 0.5, 0.69, 0.56)) - 0.06;
            ring.min(hands)
        },
        "eye" => |x, y, _, _| {
            let upper = (x - 0.5).dist(y - 0.72) - 0.46;
            let lower = (x - 0.5).dist(y - 0.28) - 0.46;
            let almond = upper.max(lower);
            let ring = almond.abs() - 0.06;
            let pupil = (x - 0.5).dist(y - 0.5) - 0.13;
            ring.min(pupil)
        },
        "eye_off" => |x, y, seg, _| {
            let upper = (x - 0.5).dist(y - 0.72) - 0.46;
            let lower = (x - 0.5).dist(y - 0.28) - 0.46;
            let ring = upper.max(lower).abs() - 0.06;
            let slash = seg(x, y, 0.16, 0.82, 0.84, 0.18) - 0.07;
            ring.min(slash)
        },
        "play" => |x, y, _, _| {
            let in_tri = (0.24..=0.82).contains(&x) && (y - 0.5).abs() <= (0.82 - x) * 0.56;
            if in_tri { -0.05 } else { 0.05 }
        },
        "pause" => |x, y, _, bx| bx(x, y, 0.34, 0.5, 0.10, 0.30, 0.04).min(bx(x, y, 0.66, 0.5, 0.10, 0.30, 0.04)),
        "folder" => |x, y, _, bx| bx(x, y, 0.5, 0.58, 0.36, 0.24, 0.07).min(bx(x, y, 0.32, 0.32, 0.18, 0.10, 0.05)),
        "shield" => |x, y, _, bx| {
            let top = bx(x, y, 0.5, 0.38, 0.30, 0.22, 0.06);
            let bot = (x - 0.5).dist((y - 0.50) * 0.85) - 0.32;
            top.min(bot.max(0.45 - y))
        },
        "rotate" | "reload" | "reboot" => |x, y, seg, _| {
            let r = (x - 0.5).dist(y - 0.5);
            let arc = ((r - 0.33).abs() - 0.065).max(if x > 0.55 && y < 0.45 { 0.1 } else { -1.0 });
            let arr = seg(x, y, 0.58, 0.18, 0.78, 0.24).min(seg(x, y, 0.78, 0.24, 0.70, 0.42)) - 0.06;
            arc.min(arr)
        },
        "bolt" => |x, y, seg, _| {
            seg(x, y, 0.58, 0.12, 0.28, 0.52)
                .min(seg(x, y, 0.28, 0.52, 0.54, 0.52))
                .min(seg(x, y, 0.54, 0.52, 0.42, 0.88))
                - 0.08
        },
        "bt" => |x, y, seg, _| {
            seg(x, y, 0.48, 0.14, 0.48, 0.86)
                .min(seg(x, y, 0.48, 0.14, 0.74, 0.32))
                .min(seg(x, y, 0.74, 0.32, 0.26, 0.66))
                .min(seg(x, y, 0.26, 0.34, 0.74, 0.68))
                .min(seg(x, y, 0.74, 0.68, 0.48, 0.86))
                - 0.062
        },
        "cloud" => |x, y, _, bx| {
            let b = bx(x, y, 0.52, 0.62, 0.32, 0.16, 0.14);
            let c1 = (x - 0.36).dist(y - 0.52) - 0.20;
            let c2 = (x - 0.56).dist(y - 0.44) - 0.23;
            b.min(c1).min(c2)
        },
        "music" => |x, y, seg, _| {
            let n1 = (x - 0.32).dist(y - 0.74) - 0.12;
            let n2 = (x - 0.70).dist(y - 0.66) - 0.12;
            let s1 = seg(x, y, 0.42, 0.72, 0.42, 0.24) - 0.055;
            let s2 = seg(x, y, 0.80, 0.64, 0.80, 0.18) - 0.055;
            let bar = seg(x, y, 0.42, 0.24, 0.80, 0.18) - 0.068;
            n1.min(n2).min(s1).min(s2).min(bar)
        },
        "dots" => |x, y, _, _| {
            ((x - 0.22).dist(y - 0.5) - 0.10)
                .min((x - 0.50).dist(y - 0.5) - 0.10)
                .min((x - 0.78).dist(y - 0.5) - 0.10)
        },
        "user" => |x, y, _, _| {
            let head = (x - 0.5).dist(y - 0.30) - 0.16;
            let body = ((x - 0.5).dist((y - 0.84) * 0.85) - 0.34).max(y - 0.86);
            head.min(body)
        },
        "screen" | "monitor" => |x, y, seg, bx| {
            let frame = bx(x, y, 0.5, 0.42, 0.38, 0.26, 0.06).abs() - 0.055;
            let stand = seg(x, y, 0.5, 0.68, 0.5, 0.84).min(seg(x, y, 0.30, 0.84, 0.70, 0.84)) - 0.06;
            frame.min(stand)
        },
        "dropper" => |x, y, seg, _| (seg(x, y, 0.72, 0.28, 0.80, 0.20) - 0.13).min(seg(x, y, 0.50, 0.32, 0.68, 0.50) - 0.055).min((seg(x, y, 0.30, 0.70, 0.55, 0.45) - 0.10).abs() - 0.045),
        "litter" => |x, y, seg, bx| {
            let lid = seg(x, y, 0.20, 0.24, 0.80, 0.24).min(seg(x, y, 0.40, 0.16, 0.60, 0.16)) - 0.055;
            let body = bx(x, y, 0.5, 0.56, 0.26, 0.28, 0.05).abs() - 0.055;
            lid.min(body).min(bx(x, y, 0.5, 0.64, 0.14, 0.12, 0.02))
        },
        "trash" => |x, y, seg, bx| {
            let lid = seg(x, y, 0.20, 0.24, 0.80, 0.24).min(seg(x, y, 0.40, 0.16, 0.60, 0.16)) - 0.055;
            let body = bx(x, y, 0.5, 0.56, 0.26, 0.28, 0.05).abs() - 0.055;
            lid.min(body)
        },
        "grid" => |x, y, _, bx| {
            bx(x, y, 0.30, 0.30, 0.14, 0.14, 0.04)
                .min(bx(x, y, 0.70, 0.30, 0.14, 0.14, 0.04))
                .min(bx(x, y, 0.30, 0.70, 0.14, 0.14, 0.04))
                .min(bx(x, y, 0.70, 0.70, 0.14, 0.14, 0.04))
        },
        "coffee" => |x, y, seg, bx| {
            let cup = bx(x, y, 0.44, 0.56, 0.24, 0.24, 0.06);
            let h = ((x - 0.70).dist(y - 0.54) - 0.12).abs() - 0.05;
            let saucer = seg(x, y, 0.20, 0.84, 0.72, 0.84) - 0.05;
            cup.min(h).min(saucer)
        },
        "phone" => |x, y, _, bx| {
            let body = bx(x, y, 0.5, 0.5, 0.24, 0.38, 0.07).abs() - 0.055;
            let dot = (x - 0.5).dist(y - 0.76) - 0.055;
            body.min(dot)
        },
        "term" => |x, y, seg, bx| {
            let frame = bx(x, y, 0.5, 0.5, 0.38, 0.32, 0.06).abs() - 0.05;
            let gt = seg(x, y, 0.26, 0.38, 0.42, 0.50).min(seg(x, y, 0.42, 0.50, 0.26, 0.62)) - 0.055;
            let bar = seg(x, y, 0.50, 0.62, 0.72, 0.62) - 0.055;
            frame.min(gt).min(bar)
        },
        "min" => |x, y, seg, _| seg(x, y, 0.20, 0.50, 0.80, 0.50) - 0.075,
        "max" => |x, y, _, bx| bx(x, y, 0.5, 0.5, 0.32, 0.32, 0.06).abs() - 0.06,
        "restore" => |x, y, _, bx| {
            let a = bx(x, y, 0.42, 0.58, 0.24, 0.24, 0.05).abs() - 0.055;
            let b = bx(x, y, 0.58, 0.42, 0.24, 0.24, 0.05).abs() - 0.055;
            let cut = bx(x, y, 0.42, 0.58, 0.20, 0.20, 0.04);
            a.min(b.max(-cut))
        },
        "file" => |x, y, seg, bx| {
            let body = bx(x, y, 0.5, 0.5, 0.28, 0.36, 0.05).abs() - 0.055;
            let l1 = seg(x, y, 0.34, 0.46, 0.66, 0.46) - 0.045;
            let l2 = seg(x, y, 0.34, 0.64, 0.58, 0.64) - 0.045;
            body.min(l1).min(l2)
        },
        "sliders" => |x, y, seg, _| {
            let l1 = seg(x, y, 0.14, 0.30, 0.86, 0.30) - 0.05;
            let l2 = seg(x, y, 0.14, 0.70, 0.86, 0.70) - 0.05;
            let k1 = (x - 0.36).dist(y - 0.30) - 0.12;
            let k2 = (x - 0.64).dist(y - 0.70) - 0.12;
            l1.min(l2).min(k1).min(k2)
        },
        "layers" => |x, y, seg, _| {
            let top = seg(x, y, 0.50, 0.16, 0.84, 0.36)
                .min(seg(x, y, 0.84, 0.36, 0.50, 0.56))
                .min(seg(x, y, 0.50, 0.56, 0.16, 0.36))
                .min(seg(x, y, 0.16, 0.36, 0.50, 0.16))
                - 0.055;
            let bot = seg(x, y, 0.16, 0.62, 0.50, 0.82).min(seg(x, y, 0.50, 0.82, 0.84, 0.62)) - 0.055;
            top.min(bot)
        },
        "locate" => |x, y, seg, _| {
            let ring = ((x - 0.5).dist(y - 0.5) - 0.26).abs() - 0.055;
            let dot = (x - 0.5).dist(y - 0.5) - 0.09;
            let ticks = seg(x, y, 0.5, 0.10, 0.5, 0.22)
                .min(seg(x, y, 0.5, 0.78, 0.5, 0.90))
                .min(seg(x, y, 0.10, 0.5, 0.22, 0.5))
                .min(seg(x, y, 0.78, 0.5, 0.90, 0.5))
                - 0.05;
            ring.min(dot).min(ticks)
        },
        "undo" => |x, y, seg, _| {
            let r = (x - 0.52).dist(y - 0.56);
            let arc = ((r - 0.26).abs() - 0.06).max(if x < 0.45 && y < 0.52 { 0.1 } else { -1.0 });
            let arr = seg(x, y, 0.20, 0.36, 0.42, 0.20).min(seg(x, y, 0.20, 0.36, 0.42, 0.52)) - 0.055;
            arc.min(arr)
        },
        "brush" | "pen" => |x, y, seg, _| {
            let stem = seg(x, y, 0.26, 0.74, 0.78, 0.22) - 0.08;
            let tip = seg(x, y, 0.16, 0.84, 0.28, 0.72) - 0.05;
            stem.min(tip)
        },
        "lasso" => |x, y, seg, _| {
            let loop_d = (((x - 0.48) * 1.05).dist((y - 0.42) * 1.18) - 0.30).abs() - 0.06;
            let knot = (x - 0.50).dist(y - 0.72) - 0.075;
            let tail = seg(x, y, 0.52, 0.74, 0.82, 0.84) - 0.055;
            loop_d.min(knot).min(tail)
        },
        "eraser" => |x, y, seg, bx| {
            let body = bx(x, y, 0.52, 0.46, 0.26, 0.18, 0.06).abs() - 0.055;
            let line = seg(x, y, 0.18, 0.78, 0.82, 0.78) - 0.055;
            body.min(line)
        },
        "rain" => |x, y, seg, bx| {
            let c = bx(x, y, 0.50, 0.42, 0.28, 0.13, 0.11).min((x - 0.40).dist(y - 0.34) - 0.16).min((x - 0.58).dist(y - 0.30) - 0.18);
            let d1 = seg(x, y, 0.32, 0.66, 0.26, 0.84) - 0.05;
            let d2 = seg(x, y, 0.52, 0.66, 0.46, 0.84) - 0.05;
            let d3 = seg(x, y, 0.72, 0.66, 0.66, 0.84) - 0.05;
            c.min(d1).min(d2).min(d3)
        },
        "snow" => |x, y, _, bx| {
            let c = bx(x, y, 0.50, 0.40, 0.28, 0.13, 0.11).min((x - 0.40).dist(y - 0.32) - 0.16).min((x - 0.58).dist(y - 0.28) - 0.18);
            let f1 = (x - 0.30).dist(y - 0.74) - 0.07;
            let f2 = (x - 0.52).dist(y - 0.78) - 0.07;
            let f3 = (x - 0.72).dist(y - 0.72) - 0.07;
            c.min(f1).min(f2).min(f3)
        },
        "storm" => |x, y, seg, bx| {
            let c = bx(x, y, 0.50, 0.36, 0.28, 0.12, 0.10).min((x - 0.40).dist(y - 0.28) - 0.15).min((x - 0.58).dist(y - 0.26) - 0.17);
            let b = seg(x, y, 0.54, 0.52, 0.38, 0.70).min(seg(x, y, 0.38, 0.70, 0.56, 0.70)).min(seg(x, y, 0.56, 0.70, 0.44, 0.88)) - 0.055;
            c.min(b)
        },
        "fog" => |x, y, seg, _| {
            seg(x, y, 0.16, 0.30, 0.76, 0.30)
                .min(seg(x, y, 0.24, 0.52, 0.86, 0.52))
                .min(seg(x, y, 0.18, 0.74, 0.72, 0.74))
                - 0.06
        },
        "desk" => |x, y, _, bx| {
            let frame = bx(x, y, 0.5, 0.5, 0.38, 0.30, 0.06).abs() - 0.05;
            let i1 = bx(x, y, 0.30, 0.36, 0.08, 0.08, 0.02);
            let i2 = bx(x, y, 0.30, 0.60, 0.08, 0.08, 0.02);
            frame.min(i1).min(i2)
        },
        _ => return None,
    };
    const OVER: i32 = 4;
    let mut out = vec![0u8; (size * size) as usize];
    let inv = 1.0 / (size as f32 * OVER as f32);
    for j in 0..size {
        for i in 0..size {
            let mut hit = 0u32;
            for sy in 0..OVER {
                for sx in 0..OVER {
                    let px = (i * OVER + sx) as f32 * inv + 0.5 * inv;
                    let py = (j * OVER + sy) as f32 * inv + 0.5 * inv;
                    if eval(px, py, &sd_seg, &sd_box) <= 0.0 {
                        hit += 1;
                    }
                }
            }
            out[(j * size + i) as usize] = (hit * 255 / (OVER * OVER) as u32) as u8;
        }
    }
    Some(out)
}

#[derive(Clone, Copy)]
pub struct BoxStyle {
    pub fill: C,
    pub outline: C,
    pub notch: i32,
    pub stroke: i32,
    pub shadow: i32,
    pub bevel: bool,
    pub pressed: bool,
}

impl BoxStyle {
    pub fn new(fill: C, outline: C) -> BoxStyle {
        BoxStyle { fill, outline, notch: 2, stroke: 1, shadow: 0, bevel: false, pressed: false }
    }
    pub fn shadow(mut self, s: i32) -> Self {
        self.shadow = s;
        self
    }
    pub fn bevel(mut self, b: bool) -> Self {
        self.bevel = b;
        self
    }
    pub fn pressed(mut self, b: bool) -> Self {
        self.pressed = b;
        self
    }
}

/// каноническая таблица всех пиксельных иконок 7×7 (единая сетка с Tiny5)
pub const ICONS7: &[(&str, [&str; 7])] = &[
    ("sliders", ["..#....", "#######", "..#....", ".......", "....#..", "#######", "....#.."]),
    ("keys", [".......", "#######", "#.#.#.#", "#######", "##...##", "#######", "......."]),
    ("copy", ["####...", "#..#...", "#.####.", "#.#..#.", "###..#.", "..#..#.", "..####."]),
    ("send", ["#......", "###....", "#####..", "#######", "#####..", "###....", "#......"]),
    ("stop", [".......", ".#####.", ".#####.", ".#####.", ".#####.", ".#####.", "......."]),
    ("plus", ["...#...", "...#...", "...#...", "#######", "...#...", "...#...", "...#..."]),
    ("gear", ["#.###.#", ".#####.", "##...##", "##...##", "##...##", ".#####.", "#.###.#"]),
    ("close", [".......", ".#...#.", "..#.#..", "...#...", "..#.#..", ".#...#.", "......."]),
    ("max", [".......", ".#####.", ".#...#.", ".#...#.", ".#...#.", ".#####.", "......."]),
    ("restore", ["..#####", "..#...#", "#####.#", "#...###", "#...#..", "#####..", "......."]),
    ("min", [".......", ".......", ".......", ".......", ".......", ".#####.", "......."]),
    ("search", [".###...", "#...#..", "#...#..", "#...#..", ".####..", "....##.", ".....##"]),
    ("down", ["...#...", "...#...", "...#...", "...#...", ".#####.", "..###..", "...#..."]),
    ("up", ["...#...", "..###..", ".#####.", "...#...", "...#...", "...#...", "...#..."]),
    ("left", [".......", "..#....", ".##....", "#######", ".##....", "..#....", "......."]),
    ("right", [".......", "....#..", "....##.", "#######", "....##.", "....#..", "......."]),
    ("check", ["......#", ".....##", "#...##.", "##.##..", ".###...", "..#....", "......."]),
    ("folder", ["###....", "#..####", "#.....#", "#.....#", "#.....#", "#######", "......."]),
    ("trash", ["..###..", "#######", ".#.#.#.", ".#.#.#.", ".#.#.#.", ".#.#.#.", "..###.."]),
    ("dropper", ["....##.", "...####", "..#.###", ".#.#.#.", "#...#..", "#..#...", ".##...."]),
    ("litter", ["..###..", "#######", ".#...#.", ".#####.", ".#####.", ".#####.", "..###.."]),
    ("pin", ["..###..", ".#####.", ".#####.", "..###..", "...#...", "...#...", "...#..."]),
    ("drop", ["...#...", "..###..", ".#####.", ".##.##.", "##.####", "#######", ".#####."]),
    ("image", ["#######", "#.....#", "#.#...#", "#...#.#", "#..####", "#.#####", "#######"]),
    ("power", ["...#...", ".#.#.#.", "#..#..#", "#.....#", "#.....#", ".#...#.", "..###.."]),
    ("user", ["..###..", "..###..", "..###..", ".......", ".#####.", "#######", "#######"]),
    ("bolt", ["....##.", "...##..", "..##...", ".#####.", "...##..", "..##...", ".##...."]),
    ("leaf", ["....###", "..#####", ".###..#", ".##..##", "#.#.##.", "#..##..", "#......"]),
    ("gauge", [".......", "..###..", ".#...#.", "#..#..#", "#.#...#", "#.....#", "#######"]),
    ("lock", ["..###..", ".#...#.", ".#...#.", "#######", "###.###", "###.###", "#######"]),
    ("speaker", ["...#...", "..##.#.", "####..#", "####..#", "####..#", "..##.#.", "...#..."]),
    ("mute", ["..#....", ".##....", "###.#.#", "###..#.", "###.#.#", ".##....", "..#...."]),
    ("mic", ["..###..", "..###..", "..###..", "#.###.#", ".#####.", "...#...", "..###.."]),
    ("float", ["####...", "#..#...", "#.#####", "###...#", "..#...#", "..#...#", "..#####"]),
    ("tile", ["###.###", "#.#.#.#", "#.#.#.#", "#.#.#.#", "#.#.#.#", "#.#.#.#", "###.###"]),
    ("moon", ["..####.", ".##....", "##.....", "##.....", "##.....", ".##....", "..####."]),
    ("sun", ["...#...", ".#...#.", "..###..", "#.###.#", "..###..", ".#...#.", "...#..."]),
    ("coffee", [".#.#...", ".......", "#####..", "#...###", "#...#.#", "#######", ".#####."]),
    ("finger", [".#####.", "#.....#", "#.###.#", "#.#.#.#", "#.#...#", ".#..#.#", "..##..."]),
    ("calc", ["#######", "#.....#", "#######", "#.#.#.#", "#######", "#.#.#.#", "#######"]),
    ("qr", ["###.###", "#.#.#.#", "###.###", ".......", "###.#.#", "#.#..#.", "###.#.#"]),
    ("term", [".......", "#......", ".#.....", "..#....", ".#.....", "#..###.", "......."]),
    ("reboot", ["..####.", ".#...##", "#...###", "#......", "#.....#", ".#...#.", "..###.."]),
    ("exit", ["####...", "#......", "#...#..", "#.#####", "#...#..", "#......", "####..."]),
    ("top", ["#######", ".......", "...#...", "..###..", ".#.#.#.", "...#...", "...#..."]),
    ("shade", ["#######", "#######", ".......", ".......", ".......", ".......", "......."]),
    ("sticky", ["..####.", "..#..#.", "####.#.", "#..###.", "#..#...", "####...", "......."]),
    ("wifi", [".#####.", "#.....#", "..###..", ".#...#.", "...#...", "..#.#..", "...#..."]),
    ("net", ["...#...", "..###..", ".#.#.#.", "...#...", "...#...", "...#...", "#######"]),
    // погода (weather.rs): единая форма облака с двумя куполами, чёткие осадки и молния
    ("cloud", [".......", "..##...", ".####..", ".######", "#######", ".#####.", "......."]),
    ("cloudsun", ["#.#....", ".#.##..", "..####.", ".######", "#######", ".#####.", "......."]),
    ("rain", ["..##...", ".####..", "#######", ".#####.", ".......", ".#.#.#.", "#.#.#.."]),
    ("snow", ["..##...", ".####..", "#######", ".#####.", ".#...#.", "...#...", ".#...#."]),
    ("storm", ["..##...", ".####..", "#######", "....#..", "..###..", "...#...", "..#...."]),
    ("fog", [".......", "#####..", ".......", ".######", ".......", "#####..", "......."]),
    // проводная сеть: узел и два компьютера (модуль `net` бара)
    ("lan", ["..###..", "..###..", "...#...", ".#####.", ".#...#.", "###.###", "###.###"]),
    ("bt", ["...##..", "#..#.#.", ".#.#.#.", "..##...", ".#.#.#.", "#..#.#.", "...##.."]),
    // телефон (yami-connect): корпус, экран, кнопка снизу; звено — сопряжение
    ("phone", [".#####.", ".#...#.", ".#...#.", ".#...#.", ".#...#.", ".#####.", ".##.##."]),
    ("link", ["###....", "#.#....", "####...", "..###..", "...####", "....#.#", "....###"]),
    ("play", ["..#....", "..##...", "..###..", "..####.", "..###..", "..##...", "..#...."]),
    ("pause", [".##.##.", ".##.##.", ".##.##.", ".##.##.", ".##.##.", ".##.##.", ".##.##."]),
    ("next", ["#....#.", "##...#.", "###..#.", "####.#.", "###..#.", "##...#.", "#....#."]),
    ("prev", [".#....#", ".#...##", ".#..###", ".#.####", ".#..###", ".#...##", ".#....#"]),
    ("bell", ["...#...", "..###..", ".#####.", ".#####.", ".#####.", "#######", "...#..."]),
    ("bellx", ["#..#...", ".####..", ".##.##.", ".###.#.", ".####.#", "#######", "...#..."]),
    ("cpu", [".#.#.#.", "#######", ".#...#.", "##.#.##", ".#...#.", "#######", ".#.#.#."]),
    ("temp", ["..###..", "..#.#..", "..###..", "..###..", ".#####.", ".#####.", "..###.."]),
    ("ram", ["#######", "#.#.#.#", "#.#.#.#", "#######", ".#.#.#.", ".#.#.#.", "......."]),
    ("clock", ["..###..", ".#.#.#.", "#..#..#", "#..##.#", "#.....#", ".#...#.", "..###.."]),
    ("cal", ["#.#.#.#", "#######", "#.....#", "#.#.#.#", "#.....#", "#.#.#.#", "#######"]),
    ("grid", [".......", ".##.##.", ".##.##.", ".......", ".##.##.", ".##.##.", "......."]),
    ("drag", ["#.#.#.#", ".......", "#.#.#.#", ".......", "#.#.#.#", ".......", "#.#.#.#"]),
    ("eye", [".......", "..###..", ".#...#.", "#..#..#", ".#...#.", "..###..", "......."]),
    ("eye_off", [".......", ".......", "#.....#", ".#####.", ".#.#.#.", ".......", "......."]),
    ("spark", ["...#...", "...#...", "..###..", "#######", "..###..", "...#...", "...#..."]),
    ("emoji", [".#####.", "#.....#", "#.#.#.#", "#.....#", "#.#.#.#", "#..#..#", ".#####."]),
    ("gamepad", [".......", ".#####.", "#.#.#.#", "###.###", "#.....#", "##...##", "......."]),
    ("file", ["#####..", "#...##.", "#.###.#", "#.....#", "#.###.#", "#.....#", "#######"]),
    ("rotate", ["..####.", ".#...##", "#....##", "#......", "#.....#", ".#...#.", "..###.."]),
    ("dock", [".......", ".......", ".......", "#######", "#.#.#.#", "#######", "......."]),
    ("tree", ["...#...", "..###..", "...#...", "..###..", ".#####.", "#######", "...#..."]),
    ("bulb", ["..###..", ".#...#.", "#.....#", ".#...#.", "..###..", "..###..", "...#..."]),
    ("shield", ["..###..", "#######", "#.....#", "#..#..#", ".#...#.", "..#.#..", "...#..."]),
    ("layers", ["...#...", "..###..", ".#####.", ".......", ".#...#.", "..###..", "...#..."]),
    ("music", ["...####", "..##..#", "..#...#", "..#...#", "###..##", "###..##", "......."]),
    ("about", [".#####.", "#.....#", "#.#.#.#", "#.....#", ".#.#.#.", "..###..", "......."]),
    ("chart", ["......#", ".....##", "...#.##", "..##.##", "#.##.##", "#.##.##", "#######"]),
    ("menu", [".......", "#######", ".......", "#######", ".......", "#######", "......."]),
    ("dots", [".......", ".......", ".......", "#..#..#", ".......", ".......", "......."]),
    // скриншотер
    ("camera", [".......", "..##...", "#######", "#..#..#", "#.#.#.#", "#..#..#", "#######"]),
    ("cursor", ["#......", "##.....", "###....", "####...", "#####..", "##.....", "#.#...."]),
    ("pen", [".....##", "....###", "...###.", "..###..", ".###...", "##.....", "#......"]),
    ("lasso", ["..###..", ".#...#.", "#.....#", "#.....#", ".#...#.", "..###..", "...#.##"]),
    ("rect", [".......", "#######", "#.....#", "#.....#", "#.....#", "#######", "......."]),
    ("arrow", ["...####", ".....##", "....#.#", "...#..#", "..#....", ".#.....", "#......"]),
    ("marker", [".......", ".......", "#######", "#######", "#######", ".......", "......."]),
    ("mosaic", ["##..##.", "##..##.", "..##..#", "..##..#", "##..##.", "##..##.", "..##..#"]),
    ("count", [".#####.", "##.#.##", "#..#..#", "##.#.##", "#..#..#", "##...##", ".#####."]),
    ("text", ["#######", "#..#..#", "...#...", "...#...", "...#...", "...#...", "..###.."]),
    ("window", ["#######", "#######", "#.....#", "#.....#", "#.....#", "#.....#", "#######"]),
    ("screen", ["#######", "#.....#", "#.....#", "#.....#", "#######", "...#...", "..###.."]),
    ("timer", ["..###..", "...#...", ".#####.", "#..#..#", "#..##.#", "#.....#", ".#####."]),
    // просмотрщик и редактор маски
    ("rotl", [".####..", "#....#.", "#.....#", "###...#", ".#....#", "......#", "..####."]),
    ("rotr", ["..####.", ".#....#", "#.....#", "#...###", "#....#.", "#......", ".####.."]),
    ("fliph", ["...#...", "#..#..#", "##.#.##", "####.##", "##.#.##", "#..#..#", "...#..."]),
    ("fit", ["##...##", "#.....#", "..###..", "..###..", "..###..", "#.....#", "##...##"]),
    ("one", ["...#...", "..##...", "...#...", "...#...", "...#...", "...#...", "..###.."]),
    ("full", ["###.###", "#.....#", "#.....#", ".......", "#.....#", "#.....#", "###.###"]),
    ("zoomin", [".###...", "#.#.#..", "#####..", "#.#.#..", ".####..", "....##.", ".....##"]),
    ("zoomout", [".###...", "#...#..", "#####..", "#...#..", ".####..", "....##.", ".....##"]),
    ("crop", [".#.....", ".######", ".#...#.", ".#...#.", ".#...#.", "######.", ".....#."]),
    ("save", ["######.", "#....##", "#.....#", "#######", "#.###.#", "#.###.#", "#######"]),
    ("slides", ["#######", "#.....#", "#.#...#", "#.##..#", "#.#...#", "#.....#", "#######"]),
    ("redo", [".......", "...#...", "....#..", "#######", "....#..", "...#...", "......."]),
    ("undo", ["..#....", ".##....", "######.", ".##...#", "..#...#", "......#", "..####."]),
    ("eraser", ["...###.", "..#####", ".#####.", "#####..", ".###...", "#######", "......."]),
    ("locate", ["...#...", "..###..", ".#...#.", "###.###", ".#...#.", "..###..", "...#..."]),
    ("desk", ["#######", "#.....#", "#.#.#.#", "#.....#", "#.#...#", "#.....#", "#######"]),
    ("home", ["...#...", "..###..", ".#####.", "#######", ".#...#.", ".#.#.#.", ".#####."]),
];

/// список всех канонических имён 7×7 иконок (для тестов и `shot pxicons`)
pub fn icon7_names() -> impl Iterator<Item = &'static str> {
    ICONS7.iter().map(|(n, _)| *n)
}

/// иконки 7×7 (px.rs Icon); алиасы ("reload", "monitor", "brush") резолвятся в канонические имена
pub fn icon7(name: &str) -> Option<&'static [&'static str; 7]> {
    let key = match name {
        "reload" => "rotate",
        "monitor" => "screen",
        "brush" => "pen",
        _ => name,
    };
    ICONS7.iter().find(|(n, _)| *n == key).map(|(_, rows)| rows)
}

/// grim -t ppm: P6, ширина, высота, 255, RGB
fn parse_ppm(b: &[u8]) -> Option<Img> {
    let mut fields = vec![];
    let mut i = 0;
    while fields.len() < 4 && i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) == Some(&b'#') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let s = i;
        while i < b.len() && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        fields.push(String::from_utf8_lossy(&b[s..i]).to_string());
    }
    i += 1;
    if fields.first().map(|f| f != "P6").unwrap_or(true) || fields.get(3).map(|f| f != "255").unwrap_or(true) {
        return None;
    }
    let w: i32 = fields.get(1)?.parse().ok()?;
    let h: i32 = fields.get(2)?.parse().ok()?;
    if w <= 0 || h <= 0 || w > 32768 || h > 32768 {
        return None;
    }
    let nbytes = (w as usize).checked_mul(h as usize)?.checked_mul(3)?;
    let end = i.checked_add(nbytes)?;
    let data = b.get(i..end)?;
    let px = data.as_chunks::<3>().0.iter().map(|p| 0xff000000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect();
    Some(Img { w, h, px })
}

/// снимок монитора через grim (скриншотер, шторка трансляций)
pub fn grab_output(out: &str) -> Option<Img> {
    let o = std::process::Command::new("grim").args(["-o", out, "-t", "ppm", "-"]).output().ok()?;
    if !o.status.success() {
        return None;
    }
    parse_ppm(&o.stdout)
}

/// Размер буфера в физических пикселях для логического w×h при масштабе вывода `scale`
/// (1.0, 1.25, 2.0 — из wp_fractional_scale, preferred_scale / 120).
pub fn phys(w: i32, h: i32, scale: f64) -> (i32, i32) {
    (((w as f64) * scale).round().max(1.0) as i32, ((h as f64) * scale).round().max(1.0) as i32)
}

/// Пиксельно-точное увеличение (ближайший сосед) логического холста src (w×h) в буфер dst
/// (pw×ph): на 4K с масштабом 2 каждый пиксель шелла — ровно 2×2, без мыла от
/// билинейного растяжения композитором. Дробный масштаб даёт чуть неровные клетки, но чётко.
pub fn upscale(src: &[u32], w: i32, h: i32, dst: &mut [u32], pw: i32, ph: i32) {
    if crate::style::current().smooth {
        return upscale_smooth(src, w, h, dst, pw, ph);
    }
    if w <= 0 || h <= 0 || pw <= 0 || ph <= 0 {
        return;
    }
    let (w, h, pw, ph) = (w as usize, h as usize, pw as usize, ph as usize);
    let (Some(sn), Some(dn)) = (w.checked_mul(h), pw.checked_mul(ph)) else { return };
    if src.len() < sn || dst.len() < dn {
        return;
    }
    if pw % w == 0 && ph % h == 0 && pw / w == ph / h {
        // целый масштаб: строку растянуть один раз, потом копировать
        let k = pw / w;
        for y in 0..h {
            let row = &src[y * w..y * w + w];
            let first = y * k * pw;
            {
                let out = &mut dst[first..first + pw];
                for (x, &p) in row.iter().enumerate() {
                    out[x * k..x * k + k].fill(p);
                }
            }
            for r in 1..k {
                dst.copy_within(first..first + pw, first + r * pw);
            }
        }
        return;
    }
    let xs: Vec<usize> = (0..pw).map(|x| (x * w / pw).min(w - 1)).collect();
    let mut last = usize::MAX;
    for y in 0..ph {
        let sy = (y * h / ph).min(h - 1);
        let out = y * pw;
        if sy == last {
            dst.copy_within(out - pw..out, out);
            continue;
        }
        last = sy;
        let row = &src[sy * w..sy * w + w];
        for (x, &sx) in xs.iter().enumerate() {
            dst[out + x] = row[sx];
        }
    }
}

/// соседи точки i из m на ряду из n и доля правого (0–256)
fn lerp_at(i: i32, m: i32, n: i32) -> (usize, usize, u32) {
    let f = ((i as f32 + 0.5) * n as f32 / m as f32 - 0.5).clamp(0.0, (n - 1) as f32);
    let a = f as usize;
    (a, (a + 1).min(n as usize - 1), ((f - a as f32) * 256.0) as u32)
}

#[inline]
fn lerp_px(a: u32, b: u32, t: u32) -> u32 {
    let it = 256 - t;
    let rb = ((a & 0x00ff_00ff) * it + (b & 0x00ff_00ff) * t) >> 8 & 0x00ff_00ff;
    let ag = ((a >> 8 & 0x00ff_00ff) * it + (b >> 8 & 0x00ff_00ff) * t) >> 8 & 0x00ff_00ff;
    ag << 8 | rb
}

/// Увеличение билинейно: для сглаженных стилей, где ступеньки ближайшего соседа заметнее мягкости
fn upscale_smooth(src: &[u32], w: i32, h: i32, dst: &mut [u32], pw: i32, ph: i32) {
    if w <= 0 || h <= 0 || pw <= 0 || ph <= 0 {
        return;
    }
    let (w, h, pw, ph) = (w as usize, h as usize, pw as usize, ph as usize);
    let (Some(sn), Some(dn)) = (w.checked_mul(h), pw.checked_mul(ph)) else { return };
    if src.len() < sn || dst.len() < dn {
        return;
    }
    // соседи и доля для каждого столбца: считаются один раз на кадр
    let map = |n: usize, m: usize| -> Vec<(usize, usize, u32)> { (0..m).map(|i| lerp_at(i as i32, m as i32, n as i32)).collect() };
    let (xs, ys) = (map(w, pw), map(h, ph));
    for (y, &(ya, yb, ty)) in ys.iter().enumerate() {
        let (ra, rb) = (&src[ya * w..ya * w + w], &src[yb * w..yb * w + w]);
        let out = &mut dst[y * pw..y * pw + pw];
        for (p, &(xa, xb, tx)) in out.iter_mut().zip(&xs) {
            *p = lerp_px(lerp_px(ra[xa], ra[xb], tx), lerp_px(rb[xa], rb[xb], tx), ty);
        }
    }
}

/// Наложить логический холст src (w×h, предумноженный ARGB, прозрачное — 0) поверх физического
/// буфера dst (pw×ph) с увеличением ближайшим соседом: интерфейс плеера поверх кадра видео,
/// который уже нарисован в полном разрешении. Прозрачные клетки пропускаются целиком.
pub fn overlay_up(src: &[u32], w: i32, h: i32, dst: &mut [u32], pw: i32, ph: i32) {
    if w <= 0 || h <= 0 || pw <= 0 || ph <= 0 {
        return;
    }
    let (w, h, pw, ph) = (w as usize, h as usize, pw as usize, ph as usize);
    let (Some(sn), Some(dn)) = (w.checked_mul(h), pw.checked_mul(ph)) else { return };
    if src.len() < sn || dst.len() < dn {
        return;
    }
    let xs: Vec<usize> = (0..pw).map(|x| (x * w / pw).min(w - 1)).collect();
    for y in 0..ph {
        let row = &src[(y * h / ph).min(h - 1) * w..][..w];
        if row.iter().all(|&p| p >> 24 == 0) {
            continue;
        }
        let out = &mut dst[y * pw..y * pw + pw];
        for (x, &sx) in xs.iter().enumerate() {
            let s = row[sx];
            let a = s >> 24;
            if a == 255 {
                out[x] = s;
            } else if a > 0 {
                let d = out[x];
                let inv = 255 - a;
                let ch = |sh: u32| (((s >> sh) & 255) + (((d >> sh) & 255) * inv + 127) / 255).min(255) << sh;
                out[x] = 0xff00_0000 | ch(16) | ch(8) | ch(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// каждый узор: в начале почти ничего, дальше только прибавляется, в конце — всё
    #[test]
    fn every_reveal_pattern_grows_from_nothing_to_everything() {
        let _one = crate::style::test_lock();
        for (w, h) in [(120, 64), (64, 200), (31, 9), (4, 4)] {
            for (id, style) in Reveal::ALL {
                let shown = |k: f32| {
                    let mut buf = vec![0xffffffffu32; (w * h) as usize];
                    Canvas::new(&mut buf, w, h).dissolve_rect_as(R::new(0, 0, w, h), k, 2, style, 1);
                    buf.iter().map(|p| p >> 24 != 0).collect::<Vec<_>>()
                };
                let mut was = shown(0.0);
                let share = |v: &[bool]| v.iter().filter(|x| **x).count() as f32 / v.len() as f32;
                if w > 60 {
                    assert!(share(&was) < 0.08, "{id} {w}x{h}: {}", share(&was));
                    let half = share(&shown(0.5));
                    assert!((0.1..0.9).contains(&half), "{id} {w}x{h}: {half} at half");
                }
                for i in 1..=20 {
                    let now = shown(i as f32 / 20.0);
                    assert!(was.iter().zip(&now).all(|(a, b)| !*a || *b), "{id} {w}x{h} step {i}");
                    was = now;
                }
                assert!(was.iter().all(|x| *x), "{id}");
                // последний кадр перед концом: недостающего — считаные клетки, без скачка
                if w > 60 {
                    assert!(share(&shown(0.99)) > 0.9, "{id} {w}x{h}: {}", share(&shown(0.99)));
                }
            }
        }
    }

    /// пиксельный вид на экране с масштабом — ровно тот же рисунок, увеличенный целыми клетками
    #[test]
    fn a_scaled_canvas_draws_the_pixel_look_cell_for_cell() {
        let _one = crate::style::test_lock();
        crate::style::set(Style::PIXEL);
        fn scene(cv: &mut Canvas, f: &mut Fonts) {
            cv.style = Style::PIXEL;
            let mut st = BoxStyle::new(C(0xb0203040), C(0xffaabbcc)).bevel(true);
            (st.notch, st.shadow) = (3, 4);
            cv.pxbox(R::new(5, 6, 70, 40), &st);
            (cv.ox, cv.oy) = (2, -1);
            cv.push_clip(R::new(8, 8, 50, 60));
            cv.icon("gear", 10, 11, 2, C(0xffff8800));
            cv.text(f, crate::font::PX, 9, 30, "Тест 42 yami", C(0xffffffff));
            cv.pop_clip();
            cv.battery(60, 60, 1, 0.5, C(0xffffffff), C(0xff00ff00), C(0x80222222));
            cv.erase(R::new(20, 20, 3, 3));
            cv.gauge(R::new(4, 72, 60, 6), 7, 0.4, C(0xffff0000), C(0x40ffffff), 1);
            cv.scanlines(0.2);
        }
        let (w, h) = (97, 83);
        let mut f = Fonts::new();
        for (pw, ph) in [(194, 166), (291, 249), (121, 104), (146, 125)] {
            let (mut low, mut a, mut b) = (vec![0u32; (w * h) as usize], vec![0u32; (pw * ph) as usize], vec![0u32; (pw * ph) as usize]);
            scene(&mut Canvas::new(&mut low, w, h), &mut f);
            upscale(&low, w, h, &mut a, pw, ph);
            scene(&mut Canvas::scaled(&mut b, (w, h), (pw, ph)), &mut f);
            assert!(low.iter().any(|p| *p != 0) && a == b, "{pw}×{ph}");
        }
    }

    /// гладкий вид на экране с масштабом рисуется в его пикселях: углы и значки ровно там, где без масштаба
    #[test]
    fn a_scaled_canvas_keeps_smooth_shapes_in_place() {
        for (pw, ph) in [(160, 120), (240, 180), (100, 75), (120, 90)] {
            let mut b = vec![0u32; (pw * ph) as usize];
            let mut cv = Canvas::scaled(&mut b, (80, 60), (pw, ph));
            cv.style = Style::PLAIN;
            cv.rounded(R::new(10, 10, 60, 40), 8, C(0xffffffff));
            cv.icon("gear", 30, 20, 2, C(0xff000000));
            cv.image(&Img { w: 4, h: 4, px: vec![0xffff0000; 16] }, 50, 30, 1.0);
            let k = pw as f32 / 80.0;
            let at = |x: f32, y: f32| b[((y * k) as i32 * pw + (x * k) as i32) as usize];
            assert_eq!((at(10.5, 10.5), at(40.0, 12.0), at(9.0, 30.0), at(68.0, 30.0)), (0, 0xffffffff, 0, 0xffffffff), "{k}");
            assert_eq!(at(52.0, 32.0), 0xffff0000, "{k}");
            assert!(b.contains(&0xff000000), "{k}");
        }
        // буфер меньше обещанного — не рисуем, но и не падаем
        let mut small = vec![0u32; 10];
        let mut cv = Canvas::scaled(&mut small, (80, 60), (160, 120));
        cv.rounded(R::new(0, 0, 80, 60), 8, C(0xffffffff));
        cv.fill(R::new(0, 0, 80, 60), C(0xffffffff));
        cv.icon("gear", 0, 0, 2, C(0xffffffff));
    }

    #[test]
    fn smooth_image_fills_its_box_and_nothing_else() {
        let mut buf = vec![0u32; 16 * 16];
        let img = Img { w: 4, h: 4, px: vec![0xffff0000; 16] };
        Canvas::new(&mut buf, 16, 16).image_smooth_at(&img, (4.0, 4.0), (8.0, 8.0), 1.0);
        assert_eq!((buf[5 * 16 + 5], buf[11 * 16 + 11], buf[3 * 16 + 5], buf[12 * 16 + 5]), (0xffff0000, 0xffff0000, 0, 0));
        // за краем холста и с битой картинкой — без паники
        let bad = Img { w: 9, h: 9, px: vec![] };
        let mut cv = Canvas::new(&mut buf, 16, 16);
        cv.image_smooth_at(&img, (-3.5, 13.2), (8.7, 8.7), 1.0);
        cv.image_smooth_at(&bad, (0.0, 0.0), (8.0, 8.0), 1.0);
    }

    #[test]
    fn stepped_corners_are_whole_cells() {
        let mut buf = vec![0u32; 40 * 40];
        Canvas::new(&mut buf, 40, 40).stepped(R::new(0, 0, 40, 40), 2, 12, &BoxStyle::new(C(0xff112233), C(0xff445566)));
        let at = |x: usize, y: usize| buf[y * 40 + x];
        assert_eq!((at(0, 0), at(20, 20)), (0, 0xff112233));
        assert!((0..40).step_by(2).all(|y| (0..40).step_by(2).all(|x| (at(x, y) == 0) == (at(x + 1, y + 1) == 0))));
        assert!(buf.iter().all(|p| p >> 24 == 0 || p >> 24 == 255));
    }

    #[test]
    fn notched_minus_ignores_negative_size() {
        let mut buf = vec![0u32; 64 * 64];
        let mut cv = Canvas::new(&mut buf, 64, 64);
        cv.notched_minus(R::new(10, 10, 20, -5), R::new(10, 10, 20, 20), 2, C(0xffff0000));
        assert!(buf.iter().all(|&p| p == 0));
    }

    #[test]
    fn pxbox_respects_style_bevel_false() {
        let mut a = vec![0u32; 40 * 40];
        let mut b = vec![0u32; 40 * 40];
        let mut st = BoxStyle::new(C(0xff404040), C(0)).bevel(true);
        st.notch = 2;
        {
            let mut cv = Canvas::new(&mut a, 40, 40);
            cv.style = Style { bevel: true, ..Style::PIXEL };
            cv.pxbox(R::new(4, 4, 20, 20), &st);
        }
        {
            let mut cv = Canvas::new(&mut b, 40, 40);
            cv.style = Style { bevel: false, ..Style::PIXEL };
            cv.pxbox(R::new(4, 4, 20, 20), &st);
        }
        // верхняя грань с бликом и без должна отличаться
        assert_ne!(a[4 * 40 + 10], b[4 * 40 + 10]);
        assert_eq!(b[4 * 40 + 10], C(0xff404040).premul());
    }

    #[test]
    fn header_keeps_rounded_top_corners_transparent() {
        let mut buf = vec![0u32; 120 * 40];
        let t = Theme::new(0x3584e4, 0.6, 1.0, 0.25, 1.0, false).apply();
        let mut cv = Canvas::new(&mut buf, 120, 40);
        cv.style = Style::PLAIN;
        cv.header(&t, R::new(1, 1, 118, 30));
        // угол (1, 1) не закрашен и не попал в область размытия
        assert!(!cv.blur.iter().any(|r| r.contains(1.0, 1.0)));
        drop(cv);
        assert_eq!(buf[120 + 1], 0);
    }

    #[test]
    fn icons_have_exact_grid_dimensions() {
        let mut seen = std::collections::HashSet::new();
        for n in icon7_names().chain(["reload", "monitor", "brush"]) {
            let r7 = icon7(n).unwrap_or_else(|| panic!("missing icon7: {n}"));
            if !matches!(n, "reload" | "monitor" | "brush") {
                assert!(seen.insert(n), "duplicate icon7 name: {n}");
            }
            for row in r7 {
                assert_eq!(row.len(), 7, "icon7 {n} row width");
                assert!(row.bytes().all(|b| b == b'.' || b == b'#'), "icon7 {n} char");
            }
            // проверка отрисовки в обоих режимах (yami 7×7 и plain-вектор) без выхода за границы
            for (cell, plain) in [(1, false), (2, false), (4, false), (2, true)] {
                let mut buf = vec![0u32; 40 * 40];
                let mut cv = Canvas::new(&mut buf, 40, 40);
                if plain {
                    cv.style = Style::PLAIN;
                }
                cv.icon(n, 6, 6, cell, C(0xffff_ffff));
                assert!(buf.iter().any(|&p| p != 0), "icon {n} (cell={cell}, plain={plain}) drew nothing");
            }
        }
        // battery уважает локальный cv.style.smooth, а не только глобальный style::current()
        let (mut a, mut b) = (vec![0u32; 40 * 30], vec![0u32; 40 * 30]);
        {
            let mut cv = Canvas::new(&mut a, 40, 30);
            cv.style = Style::PIXEL;
            cv.battery(4, 4, 2, 0.5, C(0xffffffff), C(0xff00ff00), C(0xff222222));
        }
        {
            let mut cv = Canvas::new(&mut b, 40, 30);
            cv.style = Style::PLAIN;
            cv.battery(4, 4, 2, 0.5, C(0xffffffff), C(0xff00ff00), C(0xff222222));
        }
        assert_ne!(a, b);
    }
}
