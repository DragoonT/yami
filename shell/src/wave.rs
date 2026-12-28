// Коррозия темы (настройки → анимации, `themeWave`): новая палитра или обои разъедают прежний экран. Зараза
// выходит из-под курсора, бежит по прожилкам, быстрее всего — по бару, доку и окнам шелла, а впереди неё
// проступают свои пятна. Прежний экран снимается одним кадром (grim) и ложится поверх всего; под ним всё —
// бар, док, обои, окна — уже перекрашено, и каждая клетка снимка искрит, вспыхивает, темнеет и осыпается.
// Пока кадр снимается, шелл не рисует: на снимке не бывает смеси старого и нового. Вне самой коррозии нет
// ни слоя, ни буфера, ни таймера.

use yami_px::Dist;
use crate::app::{App, Msg, SKind};
use crate::gfx::{Img, C, R};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use wayland_client::protocol::wl_shm;

/// клетка коррозии, логических px (каждая — рисунок 4×4), и больше скольких в ряд не бывает
const CELL: f32 = 8.0;
const COLS_MAX: i32 = 320;
/// от первой искры до последней осыпавшейся клетки, мс (на скорость анимаций)
const RUN: f32 = 2300.0;
/// сколько клетка живёт в каждом виде: искрит, вспыхнула, корка, крошки — и её нет
const BURN: [f32; 4] = [55.0, 45.0, 60.0, 60.0];
const BURN_ALL: f32 = BURN[0] + BURN[1] + BURN[2] + BURN[3];
/// клетки больше нет
const GONE: u8 = 5;
/// дольше ни снимок, ни первый кадр не ждём: темы важнее красоты
const HOLD_MAX: Duration = Duration::from_millis(700);
/// сколько ждать перекраску программ и обои под уже лежащим снимком
const READY_MAX: Duration = Duration::from_millis(450);
/// погасший монитор кадров не просит: что осталось — убрать
const LIFE_MAX: Duration = Duration::from_millis(2500);

/// снимок ещё не сделан: перекраске программ рано (prefs.rs ждёт в своей нити)
static SHOOTING: AtomicBool = AtomicBool::new(false);

/// из нити перекраски: дождаться снимка прежнего экрана
pub fn settle() {
    let t0 = Instant::now();
    while SHOOTING.load(Ordering::Acquire) && t0.elapsed() < HOLD_MAX {
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    /// экран снимается
    Shoot,
    /// снимок ложится поверх; рисовать под ним ещё рано
    Cover,
    /// под снимком всё рисуется, ждём перекраску и обои
    Wait,
    Run,
}

pub struct Wave {
    n: u64,
    step: Step,
    at: Instant,
    /// откуда идёт, в общих координатах мониторов
    from: (f32, f32),
    /// recolor ещё работает
    recolor: bool,
    lives: HashMap<u32, Live>,
}

/// снимок одного монитора
struct Live {
    img: Option<Img>,
    size: (i32, i32),
    /// угол монитора и физических px в логическом
    pos: (f32, f32),
    scale: f32,
    /// когда зараза дойдёт до каждой клетки, мс от начала
    due: Vec<f32>,
    /// что сейчас на экране и в каждом из буферов, по клеткам
    last: Vec<u8>,
    bufs: Vec<(Buffer, Vec<u8>)>,
    /// снимок показан
    shown: bool,
}

fn hash(x: i32, y: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ salt.wrapping_mul(0xc2b2_ae3d);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

/// гладкий шум 0..1: по нему ложатся прожилки и пятна
fn noise(x: f32, y: f32, salt: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let ease = |v: f32| v * v * (3.0 - 2.0 * v);
    let (fx, fy) = (ease(x - ix), ease(y - iy));
    let at = |dx: i32, dy: i32| (hash(ix as i32 + dx, iy as i32 + dy, salt) & 0xffff) as f32 / 65535.0;
    let (a, b) = (at(0, 0) + (at(1, 0) - at(0, 0)) * fx, at(0, 1) + (at(1, 1) - at(0, 1)) * fx);
    a + (b - a) * fy
}

/// растекание из очагов (клетка, фора) по сетке с ценой каждой клетки: когда зараза дойдёт до каждой
fn spread(cols: i32, rows: i32, cost: &[u32], seeds: &[(usize, u32)]) -> Vec<u32> {
    let mut due = vec![u32::MAX; cost.len()];
    let mut heap = BinaryHeap::new();
    for (i, t) in seeds {
        due[*i] = due[*i].min(*t);
        heap.push(Reverse((*t, *i as u32)));
    }
    while let Some(Reverse((t, i))) = heap.pop() {
        if t > due[i as usize] {
            continue;
        }
        let (x, y) = (i as i32 % cols, i as i32 / cols);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= cols || ny >= rows {
                continue;
            }
            let j = (ny * cols + nx) as usize;
            // наискосок — в √2 дальше
            let next = t.saturating_add(if dx != 0 && dy != 0 { cost[j] * 181 / 128 } else { cost[j] });
            if next < due[j] {
                due[j] = next;
                heap.push(Reverse((next, j as u32)));
            }
        }
    }
    due
}

/// когда зараза дойдёт до каждой клетки, 0..1. from — откуда (бывает и за краем: курсор на другом мониторе),
/// quick — места, по которым она бежит быстрее (клетки), late — фора: сколько она идёт до этого монитора
fn infect(cols: i32, rows: i32, from: (i32, i32), quick: &[R], late: f32, salt: u32) -> Vec<f32> {
    let n = (cols * rows) as usize;
    let mut cost = Vec::with_capacity(n);
    for y in 0..rows {
        for x in 0..cols {
            // прожилки: гребни шума; пятна: одни места сдаются раньше других
            let vein = (noise(x as f32 / 9.0, y as f32 / 9.0, salt) - 0.5).abs() * 2.0;
            let patch = noise(x as f32 / 34.0, y as f32 / 34.0, salt ^ 0x55);
            let grain = (hash(x, y, salt ^ 0xaa) & 255) as f32 / 255.0;
            let mut c = 12.0 + 260.0 * vein + 60.0 * patch + 40.0 * grain;
            if quick.iter().any(|r| r.contains(x as f64 + 0.5, y as f64 + 0.5)) {
                c *= 0.4;
            }
            cost.push(c as u32 + 1);
        }
    }
    let start = (from.1.clamp(0, rows - 1) * cols + from.0.clamp(0, cols - 1)) as usize;
    let mut seeds = vec![(start, 0)];
    // свои очаги проступают впереди: чем дальше от курсора, тем раньше общей волны
    let first = spread(cols, rows, &cost, &seeds);
    for k in 0..(n / 900).min(48) as i32 {
        let i = hash(k, 7, salt) as usize % n;
        seeds.push((i, (first[i] as f32 * (0.35 + 0.5 * (hash(k, 11, salt) & 255) as f32 / 255.0)) as u32));
    }
    let due = spread(cols, rows, &cost, &seeds);
    // время — по порядку заражения: площадь растёт с разгоном и нигде не застревает
    let mut order: Vec<u32> = (0..n as u32).collect();
    order.sort_unstable_by_key(|i| due[*i as usize]);
    let mut out = vec![0.0; n];
    for (k, i) in order.into_iter().enumerate() {
        out[i as usize] = late + (1.0 - late) * (k as f32 / n as f32).powf(0.55);
    }
    out
}

/// какой у клетки вид через age мс после заражения: 0 — прежний экран … GONE — нет
fn look(age: f32) -> u8 {
    if age < 0.0 {
        return 0;
    }
    let mut end = 0.0;
    for (i, d) in BURN.iter().enumerate() {
        end += d;
        if age < end {
            return i as u8 + 1;
        }
    }
    GONE
}

/// рисунок клетки 4×4 по битам: где горит (остальное: у искр — прежний экран, дальше — уже новый)
const SPARKS: [u16; 4] = [0b0000_0100_0001_0000, 0b0010_0000_0100_0001, 0b1000_0001_0000_0100, 0b0000_1000_0010_0000];
const CRUST: [u16; 4] = [0b0111_1101_1110_0110, 0b1011_1110_0111_1101, 0b1110_0111_1101_1010, 0b0110_1111_1011_1110];
const CRUMBS: [u16; 4] = [0b0001_0000_0100_0000, 0b0000_0010_0000_1000, 0b0100_0000_0010_0000, 0b0000_1000_0000_0001];

impl Live {
    /// сторона клетки в px снимка: всегда четыре целых пикселя рисунка
    fn cell(&self) -> i32 {
        let px = ((CELL * self.scale / 4.0).round() as i32).max(1);
        px.max((self.size.0 + 4 * COLS_MAX - 1) / (4 * COLS_MAX)) * 4
    }
    fn grid(&self) -> (i32, i32) {
        let c = self.cell();
        ((self.size.0 + c - 1) / c, (self.size.1 + c - 1) / c)
    }
    /// рассчитать заражение; panels — бар, док и окна шелла в координатах монитора, логических
    fn seed(&mut self, from: (f32, f32), panels: &[R], salt: u32) {
        let (cols, rows) = self.grid();
        let step = self.cell() as f32 / self.scale;
        let at = |v: f32| (v / step).floor() as i32;
        let (fx, fy) = (from.0 - self.pos.0, from.1 - self.pos.1);
        let (w, h) = (self.size.0 as f32 / self.scale, self.size.1 as f32 / self.scale);
        // соседний монитор заражается, когда до него дошло
        let away = (fx - fx.clamp(0.0, w)).dist(fy - fy.clamp(0.0, h));
        let late = (away / (w + h)).min(0.4);
        let quick: Vec<R> = panels.iter().map(|r| R::new(at(r.x as f32), at(r.y as f32), at(r.w as f32) + 1, at(r.h as f32) + 1)).collect();
        self.due = infect(cols, rows, (at(fx), at(fy)), &quick, late, salt);
        for d in self.due.iter_mut() {
            *d *= RUN - BURN_ALL;
        }
    }
    /// вид всех клеток через ms от начала
    fn cells(&self, ms: f32) -> Vec<u8> {
        self.due.iter().map(|d| look(ms - d)).collect()
    }
}

/// перекрасить клетки, что изменились; клетки идут только вперёд, прежний экран не возвращается
fn paint(px: &mut [u32], (w, h): (i32, i32), cell: i32, was: &mut [u8], now: &[u8], tones: [u32; 3]) {
    let cols = (w + cell - 1) / cell;
    let q = cell / 4;
    for (i, (a, b)) in was.iter_mut().zip(now).enumerate() {
        if *b <= *a {
            continue;
        }
        *a = *b;
        let (cx, cy) = (i as i32 % cols, i as i32 / cols);
        let kind = (hash(cx, cy, 3) & 3) as usize;
        let (bits, on, off) = match *b {
            1 => (SPARKS[kind], tones[0], None),
            2 => (0xffff, tones[1], None),
            3 => (CRUST[kind], tones[2], Some(0)),
            4 => (CRUMBS[kind], tones[0], Some(0)),
            _ => (0, 0, Some(0)),
        };
        for y in cy * cell..((cy + 1) * cell).min(h) {
            let row = bits >> (((y - cy * cell) / q) * 4);
            for k in 0..4 {
                let (x0, x1) = (cx * cell + k * q, (cx * cell + (k + 1) * q).min(w));
                if x0 >= x1 {
                    break;
                }
                if let Some(c) = if row >> k & 1 == 1 { Some(on) } else { off } {
                    px[(y * w + x0) as usize..(y * w + x1) as usize].fill(c);
                }
            }
        }
    }
}

/// что композитору пересобрать: полосами по четыре ряда клеток — куски, где сменилось; близкие слиты
fn damage(was: &[u8], now: &[u8], cols: i32, cell: i32) -> Vec<R> {
    const BAND: usize = 4;
    let mut out: Vec<R> = vec![];
    let n = cols as usize;
    for (band, (a, b)) in was.chunks(n * BAND).zip(now.chunks(n * BAND)).enumerate() {
        let mut run: Option<(i32, i32)> = None;
        let mut push = |(s, e): (i32, i32)| out.push(R::new(s * cell, (band * BAND) as i32 * cell, (e - s) * cell, (a.len() / n) as i32 * cell));
        for cx in (0..n).filter(|c| (*c..a.len()).step_by(n).any(|i| b[i] > a[i])).map(|c| c as i32) {
            run = match run {
                Some((s, e)) if cx - e <= 6 => Some((s, cx + 1)),
                Some(r) => {
                    push(r);
                    Some((cx, cx + 1))
                }
                None => Some((cx, cx + 1)),
            };
        }
        run.into_iter().for_each(&mut push);
    }
    out
}

impl App {
    /// палитра или обои сейчас сменятся: снять прежний экран. Зовётся до первой перерисовки
    pub fn wave_begin(&mut self, recolor: bool) {
        if let Some(w) = self.wave.as_mut() {
            w.recolor |= recolor;
            return;
        }
        let st = &self.st;
        let ok = st.set.theme_wave && st.set.anim() && !st.locked && !st.game.fullscreen && !st.game.game && st.curtain.is_none();
        // первые секунды шелл сам ещё собирается по частям: снимать нечего
        if !ok || self.viewporter.is_none() || st.started.elapsed() < Duration::from_secs(3) || !crate::proc::have("grim") {
            return;
        }
        let outs = self.output_names();
        if outs.is_empty() {
            return;
        }
        let from = self.wave_from();
        self.wave_n += 1;
        let (n, tx) = (self.wave_n, self.tx.clone());
        self.wave = Some(Wave { n, step: Step::Shoot, at: Instant::now(), from, recolor, lives: HashMap::new() });
        SHOOTING.store(true, Ordering::Release);
        std::thread::spawn(move || {
            let imgs: HashMap<String, Img> = std::thread::scope(|s| {
                let jobs: Vec<_> = outs.iter().map(|o| s.spawn(move || crate::gfx::grab_output(o).map(|i| (o.clone(), i)))).collect();
                jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
            });
            SHOOTING.store(false, Ordering::Release);
            let _ = tx.send(Msg::Wave(n, imgs));
        });
        // сторож: снимок не вышел или монитор погас — шелл не должен ждать волну
        use calloop::timer::{TimeoutAction, Timer};
        let mut late = false;
        let life = LIFE_MAX + Duration::from_millis((RUN * self.st.set.anim_speed.max(0.1)) as u64);
        let _ = self.handle.insert_source(Timer::from_duration(HOLD_MAX), move |_, _, app: &mut App| {
            if app.wave.as_ref().is_some_and(|w| w.n == n && (late || matches!(w.step, Step::Shoot | Step::Cover))) {
                app.wave_end();
            }
            if late || app.wave.as_ref().is_none_or(|w| w.n != n) {
                return TimeoutAction::Drop;
            }
            late = true;
            TimeoutAction::ToDuration(life)
        });
    }

    /// бар, док и окна шелла на этом мониторе, в его координатах: по ним зараза бежит быстрее
    fn wave_panels(&self, out: &str) -> Vec<R> {
        let mut all: Vec<R> = self.bar_rect(out).into_iter().collect();
        for (id, s) in self.surfs.iter().filter(|(_, s)| s.output == out && !s.closing) {
            if let Some((x, y)) = self.wave_spot(*id, s) {
                all.push(R::new(x, y, s.w, s.h));
            }
        }
        all
    }

    /// угол поверхности шелла на её мониторе; обои, бар и слои на весь экран — None
    fn wave_spot(&self, sid: u32, s: &crate::app::Surf) -> Option<(i32, i32)> {
        let (ow, oh) = self.output_size(&s.output);
        Some(match s.kind {
            SKind::Modal => self.modal_at.filter(|m| m.0 == sid).map_or(((ow - s.w) / 2, (oh - s.h) / 2), |m| m.1),
            SKind::Dock => {
                let (_, x, y, _) = self.dock_origin(sid);
                (x, y)
            }
            SKind::Popup | SKind::Menu | SKind::Widget(_) | SKind::Shelf => s.margin,
            _ => return None,
        })
    }

    /// курсор был не над шеллом, и снимок поймал его сам: волна — отсюда, а мышь — обратно окнам
    pub(crate) fn wave_pointer(&mut self, sid: u32, e: &PointerEvent) {
        let PointerEventKind::Enter { serial } = e.kind else { return };
        if serial != 0 {
            self.enter_serial = serial;
            self.cursor_now = None;
            self.set_cursor(crate::ui::Cur::Default);
        }
        let Some((x, y)) = self.surfs.get(&sid).map(|s| self.output_pos(&s.output)) else { return };
        let from = (x as f32 + e.position.0 as f32, y as f32 + e.position.1 as f32);
        if let Some(w) = self.wave.as_mut().filter(|w| w.step != Step::Run) {
            w.from = from;
        }
        self.wave_through();
    }

    /// снимки мышь не ловят
    fn wave_through(&mut self) {
        for s in self.surfs.values_mut().filter(|s| s.kind == SKind::Wave && s.input_set.is_none()) {
            if let Ok(r) = smithay_client_toolkit::compositor::Region::new(&self.compositor) {
                s.layer.wl_surface().set_input_region(Some(r.wl_region()));
                s.layer.commit();
                s.input_set = Some(vec![]);
            }
        }
    }

    /// где курсор, в общих координатах мониторов; не над шеллом — пока середина экрана (дальше wave_pointer)
    fn wave_from(&self) -> (f32, f32) {
        let at = self.ptr.and_then(|(sid, x, y)| {
            let s = self.surfs.get(&sid)?;
            let (sx, sy) = match s.kind {
                SKind::Bar => self.bar_rect(&s.output).map_or((0, 0), |r| (r.x, r.y)),
                _ => self.wave_spot(sid, s).unwrap_or((0, 0)),
            };
            let (px, py) = self.output_pos(&s.output);
            Some(((px + sx) as f32 + x as f32, (py + sy) as f32 + y as f32))
        });
        at.unwrap_or_else(|| {
            let o = self.focus_out();
            let ((x, y), (w, h)) = (self.output_pos(&o), self.output_size(&o));
            (x as f32 + w as f32 / 2.0, y as f32 + h as f32 / 2.0)
        })
    }

    /// снимок ещё не лёг на экран: рисовать новое рано
    pub fn wave_holds(&self) -> bool {
        self.wave.as_ref().is_some_and(|w| matches!(w.step, Step::Shoot | Step::Cover))
    }

    /// снимки готовы (Msg::Wave): положить их поверх экранов
    pub fn wave_shot(&mut self, n: u64, imgs: HashMap<String, Img>) {
        if self.wave.as_ref().is_none_or(|w| w.n != n || w.step != Step::Shoot) {
            return;
        }
        let mut lives = HashMap::new();
        for (out, img) in imgs {
            let ((x, y), (lw, _)) = (self.output_pos(&out), self.output_size(&out));
            if img.w <= 0 || img.h <= 0 || lw <= 0 || !self.output_names().contains(&out) {
                continue;
            }
            let id = self.mk(SKind::Wave, &out, Layer::Overlay, "yami-wave", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
            if let Some(s) = self.surfs.get_mut(&id) {
                s.input = Some(vec![]);
            }
            let mut l = Live { size: (img.w, img.h), pos: (x as f32, y as f32), scale: img.w as f32 / lw as f32, img: Some(img), due: vec![], last: vec![], bufs: vec![], shown: false };
            let (cols, rows) = l.grid();
            l.last = vec![0; (cols * rows) as usize];
            lives.insert(id, l);
        }
        if lives.is_empty() {
            return self.wave_end();
        }
        if let Some(w) = self.wave.as_mut() {
            (w.lives, w.step) = (lives, Step::Cover);
        }
        // где курсор, уже известно — мышь у окон не отнимаем
        if self.ptr.is_some() {
            self.wave_through();
        }
    }

    /// recolor закончил (Msg::Theme)
    pub fn wave_recolored(&mut self) {
        if let Some(w) = self.wave.as_mut() {
            w.recolor = false;
        }
    }

    /// убрать волну: кончилась, прервана замком или игрой, не вышла
    pub fn wave_end(&mut self) {
        if self.wave.take().is_none() {
            return;
        }
        for id in self.find(&SKind::Wave) {
            self.destroy(id);
        }
        yami_px::trim_heap();
    }

    /// из flush: шаг волны и её кадры
    pub fn wave_flush(&mut self) {
        let wall_due = self.wall_got != self.wall_job;
        let speed = self.st.set.anim_speed.max(0.1);
        if self.st.locked || self.st.game.fullscreen {
            return self.wave_end();
        }
        let Some(mut w) = self.wave.take() else { return };
        // монитор отключили — его снимка нет
        w.lives.retain(|id, _| self.surfs.contains_key(id));
        // композитор попросил следующий кадр — значит, снимок уже на экране
        for (id, l) in w.lives.iter_mut() {
            l.shown |= !l.bufs.is_empty() && self.surfs.get(id).is_some_and(|s| !s.frame_pending);
        }
        if w.step == Step::Cover && w.lives.values().all(|l| l.shown) {
            (w.step, w.at) = (Step::Wait, Instant::now());
        }
        // ждём и первую перерисовку шелла: она идёт этим же flush, волна — со следующего кадра
        if w.step == Step::Wait && w.at.elapsed() > Duration::from_millis(30) && ((!w.recolor && !wall_due) || w.at.elapsed() > READY_MAX) {
            for (id, l) in w.lives.iter_mut() {
                let out = self.surfs.get(id).map(|s| s.output.clone()).unwrap_or_default();
                l.seed(w.from, &self.wave_panels(&out), w.n as u32 ^ *id);
            }
            (w.step, w.at) = (Step::Run, Instant::now());
            self.wave_through();
        }
        let ms = if w.step == Step::Run { w.at.elapsed().as_secs_f32() * 1000.0 / speed } else { -1.0 };
        let t = &self.st.t;
        let tones = [t.red, t.ember, t.blood].map(|c| c.premul());
        let ids: Vec<u32> = w.lives.keys().copied().collect();
        for id in ids {
            let Some(l) = w.lives.get_mut(&id) else { continue };
            if !self.wave_frame(id, l, ms, tones) {
                w.lives.remove(&id);
                self.destroy(id);
            }
        }
        let done = w.lives.is_empty() && w.step != Step::Shoot;
        self.wave = Some(w);
        if done {
            self.wave_end();
        }
    }

    /// кадр одного монитора; false — снимок стёрт весь (или показать его не вышло)
    fn wave_frame(&mut self, id: u32, l: &mut Live, ms: f32, tones: [u32; 3]) -> bool {
        let Some(s) = self.surfs.get_mut(&id) else { return false };
        if !s.configured || s.frame_pending {
            return true;
        }
        if l.last.iter().all(|c| *c == GONE) {
            return false;
        }
        let (w, h) = l.size;
        // до начала — снимок как есть
        let now = if l.due.is_empty() { l.last.clone() } else { l.cells(ms) };
        let Some(need) = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4)).map(|n| n.next_multiple_of(64)) else { return false };
        if s.pool.is_none() {
            s.pool = SlotPool::new(need, &self.shm).ok();
        }
        let Some(pool) = s.pool.as_mut() else { return false };
        let i = match l.bufs.iter().position(|b| pool.canvas(&b.0).is_some()) {
            Some(i) => i,
            None if l.bufs.len() < 2 => {
                let Some(img) = l.img.as_ref() else { return true };
                let Ok((buf, px)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { return false };
                // SAFETY: любые байты — верные u32; align_to отдаёт только выровненную середину
                let (pre, dst, _) = unsafe { px.align_to_mut::<u32>() };
                let n = img.px.len();
                if !pre.is_empty() || dst.len() < n || n != (w as usize) * (h as usize) {
                    return false;
                }
                dst[..n].copy_from_slice(&img.px);
                l.bufs.push((buf, vec![0; now.len()]));
                // второй буфер — последний: сам снимок больше не нужен
                if l.bufs.len() == 2 {
                    l.img = None;
                }
                l.bufs.len() - 1
            }
            // оба у композитора: подождать его кадра
            None => {
                let surf = s.layer.wl_surface().clone();
                surf.frame(&self.qh, surf.clone());
                s.frame_pending = true;
                s.layer.commit();
                return true;
            }
        };
        let cell = l.cell();
        let cols = l.grid().0;
        let (buf, was) = &mut l.bufs[i];
        let Some(bytes) = pool.canvas(buf) else { return true };
        // SAFETY: слот выровнен SlotPool до 64 байт; align_to сам отдаёт только выровненную середину
        let (pre, px, _) = unsafe { bytes.align_to_mut::<u32>() };
        if !pre.is_empty() || px.len() < (w as usize) * (h as usize) {
            return false;
        }
        paint(px, (w, h), cell, was, &now, tones);
        let surf = s.layer.wl_surface().clone();
        if let Some(vp) = &s.viewport {
            vp.set_destination(s.w.max(1), s.h.max(1));
        }
        if l.shown {
            for r in damage(&l.last, &now, cols, cell) {
                surf.damage_buffer(r.x, r.y, r.w, r.h);
            }
        } else {
            surf.damage_buffer(0, 0, w, h);
        }
        for (a, b) in l.last.iter_mut().zip(&now) {
            *a = (*a).max(*b);
        }
        surf.frame(&self.qh, surf.clone());
        s.frame_pending = true;
        let _ = l.bufs[i].0.attach_to(&surf);
        s.layer.commit();
        true
    }
}

/// застывший миг коррозии поверх картинки — снимок `shot fx:wave`; panels — бар и док на ней
pub fn sample(px: &mut [u32], w: i32, h: i32, panels: &[R], tones: [C; 3]) {
    let mut l = Live { img: None, size: (w, h), pos: (0.0, 0.0), scale: 1.0, due: vec![], last: vec![], bufs: vec![], shown: true };
    l.seed((w as f32 * 0.36, h as f32 * 0.55), panels, 5);
    let now = l.cells(RUN * 0.55);
    l.last = vec![0; now.len()];
    paint(px, (w, h), l.cell(), &mut l.last, &now, tones.map(|c| c.premul()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(w: i32, h: i32, scale: f32) -> Live {
        let mut l = Live { img: None, size: (w, h), pos: (0.0, 0.0), scale, due: vec![], last: vec![], bufs: vec![], shown: false };
        l.seed((w as f32 / scale * 0.3, h as f32 / scale * 0.8), &[R::new(0, 0, w, 32)], 9);
        l
    }

    #[test]
    fn cells_only_go_forward_and_all_vanish() {
        for (w, h, k) in [(1280, 720, 1.0), (1921, 1081, 1.25), (64, 33, 2.0), (3840, 2160, 1.0)] {
            let l = live(w, h, k);
            assert!(l.grid().0 <= COLS_MAX && l.cell() % 4 == 0);
            assert!(l.cells(-1.0).iter().all(|c| *c == 0), "starts with the old screen");
            let mut last = l.cells(0.0);
            for i in 1..=40 {
                let now = l.cells(RUN * i as f32 / 40.0);
                assert!(last.iter().zip(&now).all(|(a, b)| a <= b));
                last = now;
            }
            assert!(last.iter().all(|c| *c == GONE), "{w}x{h} at {k}");
        }
    }

    #[test]
    fn it_starts_under_the_pointer_and_runs_along_the_panels() {
        let (cols, rows) = (160, 90);
        let bar = R::new(0, 0, cols, 4);
        let due = infect(cols, rows, (40, 50), &[bar], 0.0, 1);
        assert!(due[(50 * cols + 40) as usize] < 0.01);
        // по бару до дальнего угла зараза добирается раньше, чем без него
        let bare = infect(cols, rows, (40, 50), &[], 0.0, 1);
        let far = |d: &[f32]| (0..4).flat_map(|y| (120..160).map(move |x| (y * cols + x) as usize)).map(|i| d[i]).sum::<f32>();
        assert!(far(&due) < far(&bare));
        // на соседний монитор приходит позже
        assert!(infect(cols, rows, (-30, 50), &[], 0.3, 1).iter().all(|d| *d >= 0.3));
    }

    #[test]
    fn damage_covers_every_changed_cell() {
        let l = live(300, 170, 1.0);
        let (cols, cell) = (l.grid().0, l.cell());
        let (a, b) = (l.cells(900.0), l.cells(960.0));
        let d = damage(&a, &b, cols, cell);
        for (i, _) in a.iter().zip(&b).enumerate().filter(|(_, (x, y))| x != y) {
            let (x, y) = (i as i32 % cols * cell, i as i32 / cols * cell);
            assert!(d.iter().any(|r| r.contains(x as f64 + 0.5, y as f64 + 0.5)), "{x},{y}");
        }
        assert!(damage(&b, &b, cols, cell).is_empty());
    }

    #[test]
    fn paint_reaches_the_ragged_edges() {
        let (w, h) = (37, 23);
        let l = live(w, h, 1.0);
        let mut px = vec![7u32; (w * h) as usize];
        let mut was = vec![0; l.due.len()];
        // искры не трогают прежний экран вокруг себя, а в конце не остаётся ничего
        paint(&mut px, (w, h), l.cell(), &mut was, &vec![1; l.due.len()], [1, 2, 3]);
        assert!(px.contains(&7) && px.contains(&1));
        paint(&mut px, (w, h), l.cell(), &mut was, &vec![GONE; l.due.len()], [1, 2, 3]);
        assert!(px.iter().all(|p| *p == 0));
    }
}
