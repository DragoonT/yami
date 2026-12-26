// Волна темы (настройки → анимации, `themeWave`): новая палитра или обои расходятся от курсора по всем
// мониторам. Прежний экран снимается одним кадром (grim) и ложится поверх всего; под ним всё — бар,
// док, обои, окна — уже перекрашено, а волна стирает снимок клетками, край горит новым акцентом.
// Пока кадр снимается, шелл не рисует: на снимке не бывает смеси старого и нового. Вне самой волны нет
// ни слоя, ни буфера, ни таймера.

use crate::app::{App, Msg, SKind};
use crate::gfx::{Img, BAYER, C, R};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use wayland_client::protocol::wl_shm;

/// клетка волны и ширина тающего края, логических px
const CELL: f32 = 10.0;
const EDGE: f32 = 190.0;
/// от курсора до дальнего угла, мс (на скорость анимаций)
const RUN: f32 = 950.0;
/// дольше ни снимок, ни первый кадр не ждём: темы важнее красоты
const HOLD_MAX: Duration = Duration::from_millis(700);
/// сколько ждать перекраску программ и обои под уже лежащим снимком
const READY_MAX: Duration = Duration::from_millis(450);
/// погасший монитор кадров не просит: что осталось — убрать
const LIFE_MAX: Duration = Duration::from_millis(5000);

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
    /// откуда идёт, в общих координатах мониторов, и сколько до самого дальнего угла
    from: (f32, f32),
    reach: f32,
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
    /// что сейчас на экране и в каждом из буферов, по клеткам
    last: Vec<u8>,
    bufs: Vec<(Buffer, Vec<u8>)>,
    /// снимок показан
    shown: bool,
}

/// клетка на расстоянии d, когда фронт прошёл front: 0 — ещё прежний экран, 1 и 2 — горит, 3 — стёрта
fn cell_at(front: f32, d: f32, cx: i32, cy: i32) -> u8 {
    let v = (front - d) / EDGE;
    if v <= 0.0 {
        return 0;
    }
    if v >= 1.0 {
        return 3;
    }
    let j = (BAYER[(cy & 3) as usize][(cx & 3) as usize] as f32 + 0.5) / 16.0;
    match j - v {
        x if x < 0.0 => 3,
        x if x < 0.1 => 2,
        x if x < 0.24 => 1,
        _ => 0,
    }
}

/// фронт в момент t (0..1): от курсора сразу, к краям разгоняется
fn front(t: f32, reach: f32) -> f32 {
    (0.45 * t + 0.55 * t * t) * (reach + EDGE)
}

impl Live {
    fn cell(&self) -> i32 {
        ((CELL * self.scale).round() as i32).max(2)
    }
    fn grid(&self) -> (i32, i32) {
        let c = self.cell();
        ((self.size.0 + c - 1) / c, (self.size.1 + c - 1) / c)
    }
    /// все клетки при таком фронте
    fn cells(&self, from: (f32, f32), front: f32) -> Vec<u8> {
        let (cols, rows) = self.grid();
        let step = self.cell() as f32 / self.scale;
        let (ox, oy) = (self.pos.0 + step / 2.0 - from.0, self.pos.1 + step / 2.0 - from.1);
        let mut out = Vec::with_capacity((cols * rows) as usize);
        for cy in 0..rows {
            let dy = oy + cy as f32 * step;
            for cx in 0..cols {
                let dx = ox + cx as f32 * step;
                out.push(cell_at(front, (dx * dx + dy * dy).sqrt(), cx, cy));
            }
        }
        out
    }
}

/// перекрасить клетки, что изменились; клетки идут только вперёд, прежний экран не возвращается
fn paint(px: &mut [u32], (w, h): (i32, i32), cell: i32, was: &mut [u8], now: &[u8], tones: [u32; 2]) {
    let cols = (w + cell - 1) / cell;
    for (i, (a, b)) in was.iter_mut().zip(now).enumerate() {
        if *b <= *a {
            continue;
        }
        *a = *b;
        let (x, y) = (i as i32 % cols * cell, i as i32 / cols * cell);
        let c = match *b {
            1 => tones[0],
            2 => tones[1],
            _ => 0,
        };
        let (x1, y1) = ((x + cell).min(w), (y + cell).min(h));
        for row in y..y1 {
            px[(row * w + x) as usize..(row * w + x1) as usize].fill(c);
        }
    }
}

/// что композитору пересобрать: в каждом ряду клеток — куски, где сменилось; близкие слиты
fn damage(was: &[u8], now: &[u8], cols: i32, cell: i32) -> Vec<R> {
    let mut out: Vec<R> = vec![];
    for (cy, (a, b)) in was.chunks(cols as usize).zip(now.chunks(cols as usize)).enumerate() {
        let mut run: Option<(i32, i32)> = None;
        for cx in (0..cols).filter(|c| b[*c as usize] > a[*c as usize]) {
            run = match run {
                Some((s, e)) if cx - e <= 6 => Some((s, cx + 1)),
                Some((s, e)) => {
                    out.push(R::new(s * cell, cy as i32 * cell, (e - s) * cell, cell));
                    Some((cx, cx + 1))
                }
                None => Some((cx, cx + 1)),
            };
        }
        if let Some((s, e)) = run {
            out.push(R::new(s * cell, cy as i32 * cell, (e - s) * cell, cell));
        }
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
        let reach = self.wave_reach(from);
        self.wave_n += 1;
        let (n, tx) = (self.wave_n, self.tx.clone());
        self.wave = Some(Wave { n, step: Step::Shoot, at: Instant::now(), from, reach, recolor, lives: HashMap::new() });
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
        let _ = self.handle.insert_source(Timer::from_duration(HOLD_MAX), move |_, _, app: &mut App| {
            if app.wave.as_ref().is_some_and(|w| w.n == n && (late || matches!(w.step, Step::Shoot | Step::Cover))) {
                app.wave_end();
            }
            if late || app.wave.as_ref().is_none_or(|w| w.n != n) {
                return TimeoutAction::Drop;
            }
            late = true;
            TimeoutAction::ToDuration(LIFE_MAX)
        });
    }

    /// сколько от точки до самого дальнего угла
    fn wave_reach(&self, from: (f32, f32)) -> f32 {
        self.output_names().iter().fold(0f32, |m, o| {
            let ((x, y), (w, h)) = (self.output_pos(o), self.output_size(o));
            [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].iter().fold(m, |m, c| m.max((c.0 as f32 - from.0).hypot(c.1 as f32 - from.1)))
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
        let reach = self.wave_reach(from);
        if let Some(w) = self.wave.as_mut().filter(|w| w.step != Step::Run) {
            (w.from, w.reach) = (from, reach);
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
            let (ow, oh) = self.output_size(&s.output);
            let (sx, sy) = match s.kind {
                SKind::Modal => self.modal_at.filter(|m| m.0 == sid).map_or(((ow - s.w) / 2, (oh - s.h) / 2), |m| m.1),
                SKind::Dock => {
                    let (_, x, y, _) = self.dock_origin(sid);
                    (x, y)
                }
                SKind::Bar => self.bar_rect(&s.output).map_or((0, 0), |r| (r.x, r.y)),
                SKind::Popup | SKind::Menu | SKind::Widget(_) => s.margin,
                _ => (0, 0),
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
            let mut l = Live { size: (img.w, img.h), pos: (x as f32, y as f32), scale: img.w as f32 / lw as f32, img: Some(img), last: vec![], bufs: vec![], shown: false };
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
            (w.step, w.at) = (Step::Run, Instant::now());
            self.wave_through();
        }
        let t = if w.step == Step::Run { (w.at.elapsed().as_secs_f32() * 1000.0 / (RUN * speed)).min(1.0) } else { 0.0 };
        let tones = [self.st.t.red.premul(), self.st.t.ember.premul()];
        let ids: Vec<u32> = w.lives.keys().copied().collect();
        for id in ids {
            let Some(l) = w.lives.get_mut(&id) else { continue };
            if !self.wave_frame(id, l, w.from, front(t, w.reach), tones) {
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
    fn wave_frame(&mut self, id: u32, l: &mut Live, from: (f32, f32), front: f32, tones: [u32; 2]) -> bool {
        let Some(s) = self.surfs.get_mut(&id) else { return false };
        if !s.configured || s.frame_pending {
            return true;
        }
        if l.last.iter().all(|c| *c == 3) {
            return false;
        }
        let (w, h) = l.size;
        let now = l.cells(from, front);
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

/// застывшая середина волны поверх картинки — снимок `shot fx:wave`
pub fn sample(px: &mut [u32], w: i32, h: i32, tones: [C; 2]) {
    let mut l = Live { img: None, size: (w, h), pos: (0.0, 0.0), scale: 1.0, last: vec![], bufs: vec![], shown: true };
    let now = l.cells((w as f32 * 0.36, h as f32 * 0.55), w as f32 * 0.42);
    l.last = vec![0; now.len()];
    paint(px, (w, h), l.cell(), &mut l.last, &now, tones.map(|c| c.premul()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(w: i32, h: i32, scale: f32) -> Live {
        Live { img: None, size: (w, h), pos: (0.0, 0.0), scale, last: vec![], bufs: vec![], shown: false }
    }

    #[test]
    fn cells_only_go_forward_and_all_vanish() {
        for (w, h, k) in [(1280, 720, 1.0), (1921, 1081, 1.25), (64, 33, 2.0)] {
            let l = live(w, h, k);
            let from = (w as f32 / k * 0.3, h as f32 / k * 0.8);
            let reach = (w as f32 / k).hypot(h as f32 / k);
            assert!(l.cells(from, front(0.0, reach)).iter().all(|c| *c == 0), "starts with the old screen");
            let mut last = l.cells(from, 0.0);
            for i in 1..=40 {
                let now = l.cells(from, front(i as f32 / 40.0, reach));
                assert!(last.iter().zip(&now).all(|(a, b)| a <= b));
                last = now;
            }
            assert!(last.iter().all(|c| *c == 3), "{w}x{h} at {k}");
        }
    }

    #[test]
    fn damage_covers_every_changed_cell() {
        let l = live(300, 170, 1.0);
        let (cols, cell) = (l.grid().0, l.cell());
        let (a, b) = (l.cells((90.0, 60.0), 200.0), l.cells((90.0, 60.0), 240.0));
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
        let mut was = vec![0; l.cells((0.0, 0.0), 0.0).len()];
        let now = vec![3; was.len()];
        paint(&mut px, (w, h), l.cell(), &mut was, &now, [1, 2]);
        assert!(px.iter().all(|p| *p == 0));
    }
}
