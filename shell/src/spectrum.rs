// Звук для визуализаторов: нить слушает монитор вывода (parec), считает спектр, форму волны и удар
// баса и шлёт готовые кадры (Msg::Viz) — 60 или 30 в секунду. Пока визуализатор никому не виден или музыка
// стоит, нить спит (park): ни процесса, ни пробуждений. На паузе столбики не пропадают, а плавно
// оседают. `Spectrum` — то же на стороне отрисовки: пики, история, искры и часы, которые идут
// быстрее в громких местах.

use crate::app::Msg;
use calloop::channel::Sender;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const BANDS: usize = 48;
/// точек формы волны в кадре
pub const WAVE: usize = 128;
/// кадров спектра в истории (водопад, следы линии)
pub const HIST: usize = 96;

/// кадр звука: всё 0..1, волна −1..1
#[derive(Clone, Debug)]
pub struct Frame {
    pub bands: [f32; BANDS],
    pub wave: [f32; WAVE],
    /// общая громкость и бас
    pub level: f32,
    pub bass: f32,
    /// удар: 1 в его начале, дальше гаснет
    pub beat: f32,
}

impl Default for Frame {
    fn default() -> Self {
        Frame { bands: [0.0; BANDS], wave: [0.0; WAVE], level: 0.0, bass: 0.0, beat: 0.0 }
    }
}

static ON: AtomicBool = AtomicBool::new(false);
static FPS: AtomicU32 = AtomicU32::new(60);
/// чувствительность и плавность, сотые доли
static GAIN: AtomicU32 = AtomicU32::new(100);
static SMOOTH: AtomicU32 = AtomicU32::new(50);
/// нить спит, пока её кадры никто не видит
static THREAD: OnceLock<std::thread::Thread> = OnceLock::new();

pub fn wanted(on: bool) {
    ON.store(on, Ordering::SeqCst);
    if on {
        if let Some(t) = THREAD.get() {
            t.unpark();
        }
    }
}

/// настройки → музыка: подхватываются на лету, без перезапуска захвата
pub fn tune(fps: i32, gain: f32, smooth: f32) {
    FPS.store(if fps <= 30 { 30 } else { 60 }, Ordering::Relaxed);
    GAIN.store((gain.clamp(0.2, 4.0) * 100.0) as u32, Ordering::Relaxed);
    SMOOTH.store((smooth.clamp(0.0, 1.0) * 100.0) as u32, Ordering::Relaxed);
}

const N: usize = 2048;
const RATE: f32 = 44100.0;
/// отсчётов в куске: 120 кусков в секунду
const CHUNK: usize = 367;
/// тише этого (в единицах спектра) — тишина: её шум не раздувается до полной шкалы
const FLOOR: f32 = 0.6;

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (ar, ai) = (re[i + k], im[i + k]);
                let (br, bi) = (re[i + k + len / 2] * cr - im[i + k + len / 2] * ci, re[i + k + len / 2] * ci + im[i + k + len / 2] * cr);
                re[i + k] = ar + br;
                im[i + k] = ai + bi;
                re[i + k + len / 2] = ar - br;
                im[i + k + len / 2] = ai - bi;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// разбор звука: кольцо отсчётов → кадры
struct Ear {
    ring: Vec<f32>,
    win: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// границы полос в номерах гармоник, дробные
    edges: Vec<f32>,
    peak: f32,
    fall: [f32; BANDS],
    out: Frame,
    /// обычный уровень баса и сколько кадров прошло после удара
    usual: f32,
    was: f32,
    since: u32,
}

impl Ear {
    fn new() -> Ear {
        let edges = (0..=BANDS).map(|i| 42.0 * (15000.0f32 / 42.0).powf(i as f32 / BANDS as f32) / RATE * N as f32).collect();
        let win = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos()).collect();
        Ear { ring: vec![0.0; N], win, re: vec![0.0; N], im: vec![0.0; N], edges, peak: FLOOR, fall: [0.0; BANDS], out: Frame::default(), usual: 0.0, was: 0.0, since: 99 }
    }

    fn feed(&mut self, pcm: &[u8]) {
        let k = (pcm.len() / 2).min(N);
        self.ring.copy_within(k.., 0);
        for (d, b) in self.ring[N - k..].iter_mut().zip(pcm.as_chunks::<2>().0) {
            *d = i16::from_le_bytes(*b) as f32 / 32768.0;
        }
    }

    /// сила гармоники, между целыми — по соседям (внизу полосы уже одной гармоники)
    fn mag(&self, at: f32) -> f32 {
        let i = (at as usize).min(N / 2 - 2);
        let m = |k: usize| (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt();
        let f = at - i as f32;
        m(i) * (1.0 - f) + m(i + 1) * f
    }

    fn frame(&mut self, dt: f32, gain: f32, smooth: f32) -> Frame {
        for i in 0..N {
            self.re[i] = self.ring[i] * self.win[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let mut raw = [0f32; BANDS];
        for (b, v) in raw.iter_mut().enumerate() {
            let (lo, hi) = (self.edges[b], self.edges[b + 1]);
            let mut m = self.mag((lo + hi) / 2.0);
            for k in lo.ceil() as usize..(hi as usize + 1).min(N / 2) {
                m = m.max(self.mag(k as f32));
            }
            // верх тише низа по природе музыки — подтягиваем
            *v = m * (1.0 + b as f32 * 0.09);
        }
        // шкала подстраивается под громкость: вверх сразу, вниз — за несколько секунд
        let mx = raw.iter().copied().fold(0.0, f32::max);
        self.peak = (self.peak * (-dt / 4.0).exp()).max(mx).max(FLOOR);
        let bass = raw[..7].iter().sum::<f32>() / 7.0 / self.peak;
        // подъём за пару кадров, падение — с разгоном, как у предмета
        let rise = 1.0 - (-dt / (0.006 + smooth * 0.05)).exp();
        let g = 9.0 - smooth * 7.5;
        for b in 0..BANDS {
            let near = |i: usize| raw[i.min(BANDS - 1)];
            let v = (near(b) * 0.7 + (near(b.saturating_sub(1)) + near(b + 1)) * 0.15) / self.peak;
            let v = (v.powf(0.62) * gain).min(1.0);
            let o = &mut self.out.bands[b];
            if v >= *o {
                *o += (v - *o) * rise;
                self.fall[b] = 0.0;
            } else {
                self.fall[b] += g * dt;
                *o = (*o - self.fall[b] * dt).max(v);
            }
        }
        // удар — бас заметно выше обычного, не чаще шести раз в секунду
        self.since = self.since.saturating_add(1);
        if bass > self.usual * 1.35 + 0.06 && bass > self.was + 0.02 && self.since as f32 * dt > 0.16 {
            self.since = 0;
            self.out.beat = 1.0;
        } else {
            self.out.beat *= (-dt / 0.14).exp();
        }
        self.was = bass;
        self.usual += (bass - self.usual) * (1.0 - (-dt / 0.35).exp());
        self.out.bass += (bass.min(1.0) - self.out.bass) * (1.0 - (-dt / 0.05).exp());
        self.out.level = self.out.bands.iter().sum::<f32>() / BANDS as f32;
        // волна: последние 1024 отсчёта от перехода через ноль вверх — картинка не скачет
        let tail = &self.ring[N - 1024 - 256..];
        let from = (1..256).find(|&i| tail[i - 1] <= 0.0 && tail[i] > 0.0).unwrap_or(0);
        let top = tail.iter().fold(0.02f32, |m, v| m.max(v.abs()));
        for (i, w) in self.out.wave.iter_mut().enumerate() {
            let s = &tail[from + i * 8..from + i * 8 + 8];
            *w = (s.iter().sum::<f32>() / 8.0 / top * gain).clamp(-1.0, 1.0);
        }
        self.out.clone()
    }

    /// музыка встала: ещё кадр, где всё оседает; false — осело
    fn settle(&mut self) -> bool {
        for v in self.out.bands.iter_mut() {
            *v *= 0.84;
        }
        for v in self.out.wave.iter_mut() {
            *v *= 0.8;
        }
        self.out.level *= 0.84;
        self.out.bass *= 0.8;
        self.out.beat *= 0.7;
        self.out.level > 0.004
    }
}

pub fn spawn(tx: Sender<Msg>) {
    std::thread::Builder::new()
        .name("viz".into())
        .spawn(move || {
            let _ = THREAD.set(std::thread::current());
            let mut wait = 1u64;
            loop {
                if !ON.load(Ordering::SeqCst) {
                    wait = 1;
                    std::thread::park();
                    continue;
                }
                let began = Instant::now();
                listen(&tx);
                // parec сразу умер (звуковой сервер перезапускается, монитора нет) — реже и реже
                if ON.load(Ordering::SeqCst) {
                    if began.elapsed().as_secs() < 2 {
                        std::thread::sleep(Duration::from_secs(wait));
                        wait = (wait * 2).min(10);
                    } else {
                        wait = 1;
                    }
                }
            }
        })
        .ok();
}

/// один захват: до паузы, пропажи звука или пока визуализатор виден
fn listen(tx: &Sender<Msg>) {
    let mut c = Command::new("parec");
    c.args(["--raw", "--format=s16le", "--rate=44100", "--channels=1", "--latency-msec=12", "-d", "@DEFAULT_MONITOR@"]).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut c) = crate::proc::owned(&mut c).spawn() else { return };
    // память разбора живёт, пока звук слушают
    let mut ear = Ear::new();
    if let Some(mut out) = c.stdout.take() {
        let mut buf = [0u8; CHUNK * 2];
        let mut n = 0u32;
        while ON.load(Ordering::SeqCst) && out.read_exact(&mut buf).is_ok() {
            ear.feed(&buf);
            n += 1;
            let every = 120 / FPS.load(Ordering::Relaxed).clamp(30, 60);
            if n < every {
                continue;
            }
            n = 0;
            let f = ear.frame(every as f32 / 120.0, GAIN.load(Ordering::Relaxed) as f32 / 100.0, SMOOTH.load(Ordering::Relaxed) as f32 / 100.0);
            if tx.send(Msg::Viz(Some(Box::new(f)))).is_err() {
                break;
            }
        }
    }
    let _ = c.kill();
    let _ = c.wait();
    while !ON.load(Ordering::SeqCst) && ear.settle() {
        let _ = tx.send(Msg::Viz(Some(Box::new(ear.out.clone()))));
        std::thread::sleep(Duration::from_millis(16));
    }
    let _ = tx.send(Msg::Viz(None));
}

/// искра, что выбил удар: место в долях поля, скорость — долей в секунду
#[derive(Clone, Copy)]
pub struct Spark {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    pub life: f32,
}

/// больше искр одновременно не бывает
const SPARKS: usize = 40;

pub struct Spectrum {
    /// звук слушают; иначе всё ниже — тишина
    pub on: bool,
    pub f: Frame,
    pub peaks: [f32; BANDS],
    hold: [f32; BANDS],
    /// прошлые кадры, кольцом: last — самый свежий
    hist: Box<[[u8; BANDS]; HIST]>,
    last: usize,
    pub sparks: Vec<Spark>,
    /// номер кадра: кому хватает каждого второго
    pub n: u32,
    /// часы музыки: в громких местах идут быстрее, в тишине стоят
    pub t: f32,
    at: Option<Instant>,
    seed: u32,
}

impl Default for Spectrum {
    fn default() -> Self {
        Spectrum { on: false, f: Frame::default(), peaks: [0.0; BANDS], hold: [0.0; BANDS], hist: Box::new([[0; BANDS]; HIST]), last: 0, sparks: vec![], n: 0, t: 0.0, at: None, seed: 7 }
    }
}

impl Spectrum {
    pub fn push(&mut self, f: Option<Box<Frame>>, sparks: bool) {
        let Some(f) = f else {
            let t = self.t;
            *self = Spectrum { t, ..Default::default() };
            return;
        };
        let now = Instant::now();
        let dt = self.at.map_or(1.0 / 60.0, |a| (now - a).as_secs_f32()).clamp(0.004, 0.1);
        self.at = Some(now);
        self.n = self.n.wrapping_add(1);
        self.step(*f, dt, sparks);
    }

    fn step(&mut self, f: Frame, dt: f32, sparks: bool) {
        let hit = f.beat > 0.95 && self.f.beat < 0.95;
        self.on = true;
        self.f = f;
        // не больше часа: у f32 дальше пропадают доли
        self.t = (self.t + dt * (0.25 + self.f.level * 2.2 + self.f.beat * 0.8)) % 3600.0;
        for b in 0..BANDS {
            let v = self.f.bands[b];
            if v >= self.peaks[b] {
                (self.peaks[b], self.hold[b]) = (v, 0.0);
            } else {
                // пик повисит и падает с разгоном
                self.hold[b] += dt;
                let over = (self.hold[b] - 0.28).max(0.0);
                self.peaks[b] = (self.peaks[b] - over * 2.6 * dt).max(v);
            }
        }
        self.last = (self.last + 1) % HIST;
        for (o, v) in self.hist[self.last].iter_mut().zip(self.f.bands) {
            *o = (v * 255.0) as u8;
        }
        for s in self.sparks.iter_mut() {
            s.vy += 1.9 * dt;
            s.x += s.vx * dt;
            s.y += s.vy * dt;
            s.life -= dt * 1.1;
        }
        self.sparks.retain(|s| s.life > 0.0 && s.y < 1.05);
        if hit && sparks {
            for _ in 0..7 {
                if self.sparks.len() >= SPARKS {
                    break;
                }
                let x = self.rnd();
                let (vx, up, life) = (self.rnd() - 0.5, self.rnd(), self.rnd());
                self.sparks.push(Spark { x, y: 1.0 - self.at(x), vx: vx * 0.3, vy: -0.45 - up * 0.6, life: 0.6 + life * 0.5 });
            }
        }
    }

    fn rnd(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8 & 0xffff) as f32 / 65535.0
    }

    fn mix(a: impl Fn(usize) -> f32, x: f32) -> f32 {
        let p = x.clamp(0.0, 1.0) * (BANDS - 1) as f32;
        let i = (p as usize).min(BANDS - 2);
        let f = p - i as f32;
        // сглаженный переход: у широких полей нет изломов между полосами
        let f = f * f * (3.0 - 2.0 * f);
        a(i) * (1.0 - f) + a(i + 1) * f
    }

    /// громкость на доле x шкалы частот
    pub fn at(&self, x: f32) -> f32 {
        Self::mix(|i| self.f.bands[i], x)
    }
    pub fn peak(&self, x: f32) -> f32 {
        Self::mix(|i| self.peaks[i], x)
    }
    /// то же `ago` кадров назад
    pub fn past(&self, x: f32, ago: usize) -> f32 {
        let row = &self.hist[(self.last + HIST - ago.min(HIST - 1)) % HIST];
        Self::mix(|i| row[i] as f32 / 255.0, x)
    }

    /// столбик i из n: самое громкое в его доле шкалы
    pub fn col(&self, i: i32, n: i32) -> f32 {
        let n = n.max(1);
        let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        if n as usize >= BANDS {
            return self.at((a + b) / 2.0);
        }
        let (lo, hi) = ((a * BANDS as f32) as usize, ((b * BANDS as f32).ceil() as usize).min(BANDS));
        self.f.bands[lo.min(BANDS - 1)..hi.max(lo.min(BANDS - 1) + 1)].iter().copied().fold(0.0, f32::max)
    }

    /// снимки и образцы в настройках: правдоподобная музыка в момент t
    pub fn mock(t: f32) -> Spectrum {
        let mut s = Spectrum::default();
        for k in 0..HIST {
            let t = t + k as f32 / 60.0;
            let hit = (t * 2.0).fract();
            let mut f = Frame { beat: (1.0 - hit * 3.0).max(0.0), ..Default::default() };
            for (b, v) in f.bands.iter_mut().enumerate() {
                let x = b as f32 / BANDS as f32;
                let low = (1.0 - x * 2.6).max(0.0) * (1.0 - hit).powi(2);
                let mid = (-(x - 0.38 - 0.1 * (t * 1.3).sin()).powi(2) * 40.0).exp() * (0.55 + 0.3 * (t * 5.0).sin());
                let high = (x * 9.0 + t * 7.0).sin().abs() * 0.34 * (0.5 + 0.5 * (t * 2.1 + x * 4.0).cos());
                *v = (low * 0.95 + mid.max(0.0) + high + 0.06).min(1.0);
            }
            for (i, w) in f.wave.iter_mut().enumerate() {
                let x = i as f32 / WAVE as f32 * std::f32::consts::TAU;
                *w = ((x * 2.0).sin() * 0.55 + (x * 5.0 + t).sin() * 0.25 + (x * 11.0 + t * 3.0).sin() * 0.12) * (0.6 + 0.4 * (1.0 - hit));
            }
            f.level = f.bands.iter().sum::<f32>() / BANDS as f32;
            f.bass = f.bands[..7].iter().sum::<f32>() / 7.0;
            s.step(f, 1.0 / 60.0, true);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amp: f32) -> Vec<u8> {
        (0..N * 2).flat_map(|i| (((i as f32 * hz / RATE * std::f32::consts::TAU).sin() * amp * 32000.0) as i16).to_le_bytes()).collect()
    }
    fn hear(ear: &mut Ear, pcm: &[u8]) -> Frame {
        let mut f = Frame::default();
        for c in pcm.as_chunks::<{ CHUNK * 2 }>().0 {
            ear.feed(c);
            f = ear.frame(1.0 / 60.0, 1.0, 0.0);
        }
        f
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        let mut last = 0;
        // и соседние низкие ноты — в разных полосах, хотя гармоника у них почти одна
        for hz in [60.0, 110.0, 440.0, 2000.0, 9000.0] {
            let f = hear(&mut Ear::new(), &tone(hz, 0.5));
            let top = (0..BANDS).max_by(|a, b| f.bands[*a].total_cmp(&f.bands[*b])).unwrap();
            let want = ((hz / 42.0f32).ln() / (15000.0f32 / 42.0).ln() * BANDS as f32) as usize;
            assert!(top.abs_diff(want) <= 1, "{hz} Hz: band {top}, expected {want}");
            assert!(top > last || last == 0);
            assert!(f.bands[top] > 0.7, "{hz} Hz: {}", f.bands[top]);
            // волна из 128 точек: высокие ноты в ней сглажены
            assert!(hz > 500.0 || f.wave.iter().any(|w| *w > 0.8), "{hz} Hz");
            last = top;
        }
    }

    #[test]
    fn silence_and_hiss_stay_down() {
        let f = hear(&mut Ear::new(), &vec![0; N * 4]);
        assert!(f.level == 0.0 && f.beat < 0.01, "{} {}", f.level, f.beat);
        let f = hear(&mut Ear::new(), &tone(1000.0, 0.0002));
        assert!(f.level < 0.2, "{}", f.level);
    }

    #[test]
    fn a_kick_is_a_beat_once_and_the_pause_settles() {
        let mut ear = Ear::new();
        hear(&mut ear, &vec![0; N * 4]);
        let mut hits = 0;
        let mut was = 0.0;
        for c in tone(70.0, 0.8).as_chunks::<{ CHUNK * 2 }>().0 {
            ear.feed(c);
            let b = ear.frame(1.0 / 60.0, 1.0, 0.5).beat;
            hits += u32::from(b == 1.0 && was < 1.0);
            was = b;
        }
        assert_eq!(hits, 1);
        assert!((0..200).any(|_| !ear.settle()));
    }

    #[test]
    fn peaks_fall_and_sparks_are_bounded() {
        let mut s = Spectrum::mock(0.0);
        assert!(s.on && !s.sparks.is_empty());
        for i in 0..2000 {
            s.step(Frame { beat: (i % 2) as f32, ..Default::default() }, 1.0 / 60.0, true);
            assert!(s.sparks.len() <= SPARKS);
        }
        assert!(s.peaks.iter().all(|p| *p < 0.01));
        assert!((0..=10).all(|i| s.at(i as f32 / 10.0).is_finite() && s.past(1.0, 999) < 0.01));
        s.push(None, true);
        assert!(!s.on && s.sparks.is_empty());
    }
}
