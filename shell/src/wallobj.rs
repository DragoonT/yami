// Поверхность переднего плана обоев (SKind::WallObj) для часов «за объектом»:
// на Layer::Background поверх виджета часов с depth_behind=true рисуется вырезанный объект
// с прозрачным фоном (input region пустой — мышь проходит сквозь него к часам).
// В режиме расстановки часы поднимаются на Layer::Top над объектом; по завершении возвращаются назад.
// Когда ни одни часы не стоят за объектом, поверхность уничтожается, а буфер освобождается.

use crate::app::{App, Modal, Msg, SKind, State};
use crate::cutout::{self, MaskParams};
use crate::gfx::Img;
use crate::ui::Ui;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use std::rc::Rc;

/// есть ли активный виджет часов в режиме «за объектом»
pub fn has_depth_clock(st: &State) -> bool {
    !st.locked && st.set.widgets.iter().any(|w| w.on && w.kind == "clock" && w.depth_behind)
}

/// рисование поверхности переднего плана (один раз после расчёта, затем буфер освобождается)
pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32) {
    let Some(img) = &st.wall_obj else { return };
    crate::wall::cover(ui, img, w, h);
}

impl App {
    /// пересчитать передний план обоев и синхронизировать поверхность SKind::WallObj
    pub fn sync_wall_obj(&mut self) {
        let want_surface = has_depth_clock(&self.st);
        let want_preview = self.st.modal == Some(Modal::Settings) && self.st.stab == "wall";
        if !want_surface {
            for sid in self.find(&SKind::WallObj) {
                self.destroy(sid);
            }
            if self.st.wall_obj.take().is_some() {
                yami_px::trim_heap();
            }
        }
        if !want_surface && !want_preview {
            self.st.wall_obj_prev = None;
            self.wall_obj_key.clear();
            return;
        }
        // пока тянут ползунок порога — ждём отпускания (или пересчитаем в on_drag_end)
        if matches!(&self.press, Some(p) if matches!(p.act, crate::ui::Act::SSlider(k, ..) if k.starts_with("wall_mask"))) {
            return;
        }
        // если обои припаркованы (уменьшены до 640px), для живой поверхности подгружаем полные
        if want_surface && self.st.wall_parked {
            self.wall_need();
            return;
        }
        let Some(wall_rc) = self.st.wall.as_ref() else { return };
        let params = MaskParams::from_settings(&self.st.set);
        let wkey = format!("{}|{}x{}|{}", self.st.wall_stamp, wall_rc.w, wall_rc.h, self.st.set.wallpaper);
        let full_key = params.key(&wkey);
        if full_key == self.wall_obj_key && (want_surface == self.st.wall_obj.is_some()) {
            // если нужно перестекировать WallObj поверх часов — сделаем
            if want_surface && self.find(&SKind::WallObj).is_empty() {
                self.mount_wall_obj();
            }
            return;
        }
        self.wall_obj_key = full_key.clone();
        self.wall_obj_job += 1;
        let job_id = self.wall_obj_job;
        let img_copy = (**wall_rc).clone();
        let tx = self.tx.clone();

        struct Req {
            id: u64,
            wall: Img,
            params: MaskParams,
            key: String,
            want_fg: bool,
            tx: calloop::channel::Sender<Msg>,
        }
        type Slot = std::sync::Arc<(std::sync::Mutex<Option<Req>>, std::sync::Condvar)>;
        static WORKER: std::sync::OnceLock<Slot> = std::sync::OnceLock::new();
        let slot = WORKER.get_or_init(|| {
            let s: Slot = std::sync::Arc::new((std::sync::Mutex::new(None), std::sync::Condvar::new()));
            let w = s.clone();
            let _ = std::thread::Builder::new().name("wall-cutout".into()).spawn(move || loop {
                let req = {
                    let (mu, cv) = &*w;
                    let mut g = mu.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if let Some(r) = g.take() {
                            break r;
                        }
                        g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
                    }
                };
                let res = cutout::build_foreground(&req.wall, &req.params, &req.key);
                drop(req.wall);
                let (fg, prev) = match res {
                    Some((fg, prev)) => (if req.want_fg { Some(fg) } else { None }, Some(prev)),
                    None => (None, None),
                };
                yami_px::trim_heap();
                let _ = req.tx.send(Msg::WallObj(req.id, fg, prev));
            });
            s
        });
        let (mu, cv) = &**slot;
        *mu.lock().unwrap_or_else(|e| e.into_inner()) = Some(Req { id: job_id, wall: img_copy, params, key: full_key, want_fg: want_surface, tx });
        cv.notify_one();
    }

    pub fn wall_obj_ready(&mut self, id: u64, fg: Option<Img>, prev: Option<Img>) {
        if id != self.wall_obj_job {
            return;
        }
        self.st.wall_obj_prev = prev.map(Rc::new);
        if has_depth_clock(&self.st) {
            self.st.wall_obj = fg.map(Rc::new);
            self.mount_wall_obj();
        } else {
            self.st.wall_obj = None;
            for sid in self.find(&SKind::WallObj) {
                self.destroy(sid);
            }
        }
        self.dirty(&SKind::Modal);
    }

    /// (пере)создать SKind::WallObj поверх виджетов depth_behind на Layer::Background
    pub fn mount_wall_obj(&mut self) {
        if !has_depth_clock(&self.st) || self.st.wall_obj.is_none() {
            return;
        }
        let out = self.focus_out();
        if out.is_empty() {
            return;
        }
        // пересоздаём после depth-виджетов, чтобы композитор положил оверлей поверх цифр часов
        for sid in self.find(&SKind::WallObj) {
            self.destroy(sid);
        }
        let sid = self.mk(SKind::WallObj, &out, Layer::Background, "yami-wall-obj", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
        if let Some(s) = self.surfs.get_mut(&sid) {
            // мышь проходит насквозь к виджету часов под объектом
            s.input = Some(vec![]);
            s.dirty = true;
        }
    }
}
