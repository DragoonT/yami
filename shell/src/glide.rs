// Шапки едут вместе с окнами. На «столе» niri двигает и растягивает окна пружиной (Settings::fx_kdl), а в
// событиях называет сразу конечное место: шапка, поставленная по ним, прыгала бы вперёд окна. Здесь та же
// пружина со стороны шелла: по событию запоминаем, на сколько окно видно в стороне от цели, и каждый кадр
// ставим шапку и ручку туда, где окно сейчас. Ничего не едет — ни кадров, ни записей.
//
// За мышью окно должно идти без пружины, а выключить её одному действию niri не даёт: пока окно в руке, она
// выключена в rules.kdl. Первый сдвиг ждёт ответа niri, что файл перечитан (App::hold_still).

use yami_px::Dist;
use crate::app::{App, SKind};
use crate::config::{GLIDE, GLIDE_KDL, STILL_KDL};
use crate::niri::Win;
use smithay_client_toolkit::shell::WaylandSurface;
use std::time::{Duration, Instant};

/// ближе этого едет незаметно: ставим сразу
const STEP: f32 = 10.0;
/// окно бросили: столько ждём от niri его места и держим пружину выключенной (прилипание к краю — сразу)
const DROP: Duration = Duration::from_millis(150);
/// столько ждём от niri ответа, что конфиг перечитан
const LOAD: Duration = Duration::from_millis(80);

/// доля пути, которая осталась критически затухающей пружине через t секунд; почти приехала — ноль
fn left(t: f32) -> f32 {
    let t = t * GLIDE.sqrt();
    let k = (1.0 + t) * (-t).exp();
    if k < 0.002 { 0.0 } else { k }
}

/// сдвиг от цели (место или размер) в момент at
#[derive(Clone, Copy)]
struct Way {
    to: (i32, i32),
    off: (f32, f32),
    at: Instant,
}

impl Way {
    fn new(to: (i32, i32)) -> Way {
        Way { to, off: (0.0, 0.0), at: Instant::now() }
    }
    /// место через `lead` секунд: нарисованное сейчас покажут следующим кадром
    fn now(&self, lead: f32) -> (i32, i32) {
        let k = left(self.at.elapsed().as_secs_f32() + lead);
        (self.to.0 + (self.off.0 * k).round() as i32, self.to.1 + (self.off.1 * k).round() as i32)
    }
    fn live(&self) -> bool {
        self.off != (0.0, 0.0) && left(self.at.elapsed().as_secs_f32()) > 0.0
    }
    fn aim(&mut self, to: (i32, i32), smooth: bool) {
        if to == self.to {
            return;
        }
        let d = ((self.to.0 - to.0) as f32, (self.to.1 - to.1) as f32);
        if !smooth {
            *self = Way::new(to);
        } else if d.0.dist(d.1) > STEP {
            let k = left(self.at.elapsed().as_secs_f32());
            *self = Way { to, off: (self.off.0 * k + d.0, self.off.1 * k + d.1), at: Instant::now() };
        } else {
            self.to = to;
        }
    }
}

pub struct Glide {
    ws: Option<u64>,
    pos: Way,
    size: Way,
}

impl App {
    /// окна стола — там, где они сейчас видны
    pub(crate) fn glide_wins(&mut self, out: &str, wins: &mut [Win], held: Option<u64>) {
        let smooth = self.st.set.anim() && !self.st.set.lite && self.still.is_none();
        let lead = self.frame_secs(out);
        for w in wins {
            let Some(p) = w.layout.pos else { continue };
            let mut to = (p.0.round() as i32, p.1.round() as i32);
            // бросили только что: событие о последнем сдвиге ещё в пути
            if let Some(d) = self.drop_at.filter(|d| d.0 == w.id) {
                to = d.1;
            }
            let size = (w.layout.size.0.round() as i32, w.layout.size.1.round() as i32);
            // на другой стол окно не едет, а появляется там
            if self.glides.get(&w.id).is_none_or(|g| g.ws != w.ws) {
                self.glides.insert(w.id, Glide { ws: w.ws, pos: Way::new(to), size: Way::new(size) });
            }
            let Some(g) = self.glides.get_mut(&w.id) else { continue };
            g.pos.aim(to, smooth && held != Some(w.id));
            g.size.aim(size, smooth && held != Some(w.id));
            // новый размер поверхности ещё и согласуют с композитором — на кадр дольше
            let (at, size) = (g.pos.now(lead), g.size.now(2.0 * lead));
            w.layout.pos = Some((at.0 as f64, at.1 as f64));
            w.layout.size = (size.0 as f64, size.1 as f64);
        }
        // развёрнуто до краёв (Mod+F): места niri не говорит, но это угол его рабочей области — оттуда окно и вернётся
        let a = self.work_area(out);
        let air = if self.st.set.bar_float { self.st.set.num("bar_margin") } else { 0 };
        let ws = self.st.niri.active_ws(out).map(|x| x.id);
        for w in self.st.niri.wins.iter().filter(|w| w.ws == ws && !w.floating) {
            if let Some(g) = self.glides.get_mut(&w.id) {
                g.pos.aim((a.x - air, a.y - air), smooth);
                g.size.aim((w.layout.size.0.round() as i32, w.layout.size.1.round() as i32), smooth);
            }
        }
    }

    pub(crate) fn gliding(&self, id: u64) -> bool {
        self.glides.get(&id).is_some_and(|g| g.pos.live() || g.size.live()) || self.drop_at.is_some_and(|d| d.0 == id)
    }

    /// окно отпустили в `at`: шапка уже там
    pub(crate) fn glide_drop(&mut self, id: u64, at: (i32, i32)) {
        if let Some(g) = self.glides.get_mut(&id) {
            g.pos = Way::new(at);
        }
        self.drop_at = Some((id, at, Instant::now()));
    }

    /// новый кадр едущих шапок: прошлый показан, и ни одна не ждёт размера
    pub(crate) fn glide_step(&mut self) {
        if !self.glide_on {
            return;
        }
        let wait = self.surfs.values().any(|s| matches!(s.kind, SKind::Title(id) if self.gliding(id)) && (s.dirty || s.frame_pending || s.pending_size.is_some()));
        if !wait {
            self.sync_titles();
        }
    }

    /// едут — попросить у композитора следующий кадр
    pub(crate) fn glide_frame(&mut self) {
        let ids: Vec<u32> = self.surfs.iter().filter(|(_, s)| matches!(s.kind, SKind::Title(id) if self.gliding(id))).map(|(i, _)| *i).collect();
        // последний кадр ставит всё ровно на место
        self.glide_on = !ids.is_empty() || (self.glide_on && self.surfs.values().any(|s| matches!(s.kind, SKind::Title(_)) && s.frame_pending));
        for i in ids {
            let Some(s) = self.surfs.get_mut(&i).filter(|s| s.configured && !s.frame_pending && !s.dirty) else { continue };
            let wl = s.layer.wl_surface();
            wl.frame(&self.qh, wl.clone());
            s.frame_pending = true;
            s.layer.commit();
        }
    }

    /// окно взяли: выключить пружину. true — выключена, можно двигать
    pub(crate) fn hold_still(&mut self) -> bool {
        if let Some((at, n)) = self.still {
            return self.st.niri.loads != n || at.elapsed() > LOAD;
        }
        (self.drop_at, self.held_at) = (None, None);
        self.still = Some((Instant::now(), self.st.niri.loads));
        !self.springs(GLIDE_KDL, STILL_KDL)
    }

    /// niri ответил, а мышь уже замерла: окно — к ней
    pub(crate) fn held_go(&mut self) {
        if self.tdrag.is_none() && self.still.is_some_and(|s| s.1 != self.st.niri.loads) {
            if let Some((x, y)) = self.held_at.take() {
                self.on_drag(x, y);
            }
        }
    }

    /// окно не в руке: вернуть пружину
    pub(crate) fn let_go(&mut self) {
        if self.drop_at.is_some_and(|d| d.2.elapsed() > DROP) {
            self.drop_at = None;
        }
        if self.drop_at.is_none() && self.still.take().is_some() {
            self.springs(STILL_KDL, GLIDE_KDL);
        }
    }

    fn springs(&mut self, from: &str, to: &str) -> bool {
        let p = crate::dirs::niri_dir().join("rules.kdl");
        let Ok(text) = std::fs::read_to_string(&p) else { return false };
        if !self.st.set.anim() || !text.contains(from) || crate::config::write_atomic(&p, &text.replace(from, to)).is_err() {
            return false;
        }
        // файл niri заметил бы и сам, но через полсекунды
        self.st.niri.act(serde_json::json!({"LoadConfigFile": {}}));
        true
    }

    /// длина кадра монитора, секунды
    fn frame_secs(&self, out: &str) -> f32 {
        let hz = self.outputs.outputs().filter_map(|o| self.outputs.info(&o)).find(|i| i.name.as_deref() == Some(out)).and_then(|i| i.modes.iter().find(|m| m.current).map(|m| m.refresh_rate));
        1000.0 / hz.filter(|h| *h > 0).unwrap_or(60_000) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_starts_where_the_window_is_seen_and_ends_on_target() {
        let mut w = Way::new((100, 100));
        w.aim((105, 100), true);
        assert!(!w.live() && w.now(0.0) == (105, 100));
        w.aim((500, 100), true);
        assert!(w.live() && w.now(0.0).0 < 130, "{:?}", w.now(0.0));
        // развернули назад с полпути: без прыжка
        w.at = Instant::now().checked_sub(Duration::from_millis(50)).unwrap();
        let mid = w.now(0.0).0;
        assert!((200..450).contains(&mid), "{mid}");
        w.aim((105, 100), true);
        assert!((w.now(0.0).0 - mid).abs() < 12);
        w.at = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
        assert!(!w.live() && w.now(0.0) == (105, 100));
        w.aim((900, 100), false);
        assert_eq!(w.now(0.0), (900, 100));
    }

    #[test]
    fn the_config_carries_the_same_spring() {
        assert!(GLIDE_KDL.contains(&format!("stiffness={GLIDE} ")));
    }
}
