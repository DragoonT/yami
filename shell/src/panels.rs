// Открытие и закрытие панелей шелла: модальные (лаунчер, питание, настройки, пароль, выбор
// экрана, ответ), всплывашки бара и пиксельное меню.

use crate::app::*;
use crate::gfx::R;
use crate::icons::{self};
use crate::{launcher, menu, net, popups};

use smithay_client_toolkit::shell::{
    wlr_layer::{Anchor, KeyboardInteractivity, Layer},
    WaylandSurface,
};

impl App {
    // ── модальные панели: лаунчер, питание, настройки ───────────────────────
    /// лаунчер с уже набранным запросом (`msg launcher ТЕКСТ`: `?тема`, `/отчёт`, `>htop`); открытый
    /// не закрывается, запрос в нём заменяется
    pub fn launcher_with(&mut self, q: &str) {
        if self.st.modal != Some(Modal::Launcher) || self.st.launcher.clip {
            self.toggle_modal(Modal::Launcher, false);
        }
        if self.st.modal != Some(Modal::Launcher) {
            return;
        }
        self.st.launcher.field.set(q);
        self.launcher_typed();
        self.dirty(&SKind::Modal);
    }

    pub fn toggle_modal(&mut self, m: Modal, clip: bool) {
        if self.st.locked {
            return;
        }
        let same = self.st.modal == Some(m) && (m != Modal::Launcher || self.st.launcher.clip == clip);
        if self.st.modal.is_some() && !same && m == Modal::Launcher && self.st.modal == Some(Modal::Launcher) {
            // переключение программы ↔ буфер без закрытия
            self.st.launcher.set_mode(clip, &self.st.apps, &self.st.niri.wins);
            if clip {
                launcher::load_clip(self.tx.clone(), &mut self.st.launcher, true);
            }
            self.dirty(&SKind::Modal);
            return;
        }
        // та же клавиша при открытом мастере: спросить, а не закрыть молча
        if same && m == Modal::Settings && self.st.welcome.is_some() {
            self.welcome_ask();
            return;
        }
        self.close_all();
        if same {
            return;
        }
        let out = self.focus_out();
        let (w, h) = match m {
            Modal::Launcher => self.st.launcher.fit(&self.st.set, self.output_size(&out)),
            Modal::Emoji => crate::emoji::SIZE,
            Modal::Power => crate::power::SIZE,
            Modal::Settings => crate::settings::size(&self.st.set, self.output_size(&out)),
            Modal::Reply => crate::reply::SIZE,
            Modal::Walls => {
                self.st.walls.grid = crate::walls::Grid::fit(&self.st.set, self.output_size(&out));
                self.st.walls.grid.size()
            }
            Modal::MaskEdit => (0, 0),
        };
        self.st.modal = Some(m);
        match m {
            Modal::Launcher => {
                icons::refresh_apps(&mut self.st.apps, &mut self.st.apps_stamp);
                self.st.launcher.open(clip, &self.st.apps, &self.st.niri.wins);
                if clip {
                    launcher::load_clip(self.tx.clone(), &mut self.st.launcher, true);
                }
            }
            Modal::Power => self.st.power_cur = 0,
            Modal::Emoji => self.st.emoji.open(),
            Modal::Reply | Modal::Walls | Modal::MaskEdit => {}
            Modal::Settings => {
                self.st.mods_here = crate::welcome::Here::probe();
                self.st.portal_ours = crate::portals::is_ours();
                self.st.portal_test = None;
                if self.st.finger.probed {
                    self.st.mods_here.hw.fingerprint = self.st.finger.present;
                } else if self.st.mods_here.hw.fingerprint {
                    self.finger_probe();
                }
                self.phone_start();
                self.tab_probe();
                self.st.hex.set(&self.st.set.accent.clone());
                if self.st.sel_widget == 0 {
                    self.st.sel_widget = self.st.set.widgets.first().map(|w| w.id).unwrap_or(0);
                }
            }
        }
        // лаунчер у края экрана: с отступом, а на низком экране — сколько влезет
        let gap = ((self.output_size(&out).1 - h) / 2).clamp(0, 56);
        let (anchor, margin) = match self.st.set.launcher_place.as_str() {
            "top" if m == Modal::Launcher => (Anchor::TOP, (gap, 0, 0, 0)),
            "bottom" if m == Modal::Launcher => (Anchor::BOTTOM, (0, 0, gap, 0)),
            _ => (Anchor::empty(), (0, 0, 0, 0)),
        };
        self.mk(SKind::Dim, &out, Layer::Overlay, "yami-dim", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
        self.mk(SKind::Modal, &out, Layer::Overlay, match m {
            Modal::Launcher => "yami-launcher",
            Modal::Power => "yami-power",
            Modal::Emoji => "yami-emoji",
            Modal::Settings => "yami-settings",
            Modal::Reply => "yami-reply",
            Modal::Walls => "yami-walls",
            Modal::MaskEdit => "yami-maskedit",
        }, anchor, (w, h + 12), margin, -1, KeyboardInteractivity::Exclusive);
        // мастер, который закрыли не пройдя: настройки возвращают в него
        if m == Modal::Settings {
            self.welcome_unpark();
        }
    }

    /// тащим настройки за заголовок: окно открывается по центру (без якоря), при первом сдвиге
    /// получает якорь сверху слева и дальше едет полями. Заголовок не уходит за край экрана
    pub fn modal_drag(&mut self, sid: u32, dx: f64, dy: f64) {
        let Some((w, h, out)) = self.surfs.get(&sid).map(|s| (s.w, s.h, s.output.clone())) else { return };
        let (ow, oh) = self.output_size(&out);
        let at = self.modal_at.filter(|m| m.0 == sid).map(|m| m.1);
        let start = *self.mdrag.get_or_insert(at.unwrap_or(((ow - w) / 2, (oh - h) / 2)));
        let min_x = (80 - w).min(ow - 80);
        let max_x = (ow - 80).max(min_x);
        let nx = (start.0 + dx.round() as i32).clamp(min_x, max_x);
        let ny = (start.1 + dy.round() as i32).clamp(0, (oh - 40).max(0));
        self.modal_pin(sid, nx, ny);
    }

    /// окно стоит левым верхним углом в (x, y), а не по центру экрана
    fn modal_pin(&mut self, sid: u32, x: i32, y: i32) {
        if self.modal_at.is_none_or(|m| m.0 != sid) {
            if let Some(s) = self.surfs.get(&sid) {
                s.layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            }
        }
        self.modal_at = Some((sid, (x, y)));
        self.move_surface(sid, x, y);
    }

    /// тащим край или угол окна настроек: левый верхний угол стоит на месте, окно не выходит за экран
    pub fn modal_resize(&mut self, sid: u32, side: u8, start: (i32, i32), dx: f64, dy: f64) {
        use crate::settings::{MIN, RISE, SIZE};
        let Some((w, h, out)) = self.surfs.get(&sid).map(|s| (s.w, s.h, s.output.clone())) else { return };
        let (ow, oh) = self.output_size(&out);
        let (x, y) = self.modal_at.filter(|m| m.0 == sid).map_or(((ow - w) / 2, (oh - h) / 2), |m| m.1);
        let step = |on: bool, from: i32, d: f64, usual: i32, min: i32, room: i32| {
            if on {
                crate::settings::stretch(from + d.round() as i32, usual, min, room)
            } else {
                from
            }
        };
        let nw = step(side & 1 != 0, start.0, dx, SIZE.0, SIZE.0.min(start.0), ow - x);
        let nh = step(side & 2 != 0, start.1, dy, SIZE.1, MIN.1, oh - y - RISE);
        if (nw, nh + RISE) == (w, h) {
            return;
        }
        self.modal_pin(sid, x, y);
        if let Some(s) = self.surfs.get_mut(&sid) {
            s.layer.set_size(nw as u32, (nh + RISE) as u32);
            s.layer.commit();
        }
        self.scroll_rein();
    }

    /// окну настроек — обычный размер, по центру экрана
    pub fn modal_usual(&mut self) {
        let Some((sid, out)) = self.surfs.iter().find(|(_, s)| s.kind == SKind::Modal && !s.closing).map(|(id, s)| (*id, s.output.clone())) else { return };
        let ((w, h), (ow, oh)) = (crate::settings::size(&self.st.set, self.output_size(&out)), self.output_size(&out));
        self.modal_pin(sid, (ow - w) / 2, (oh - h - crate::settings::RISE) / 2);
        if let Some(s) = self.surfs.get_mut(&sid) {
            s.layer.set_size(w as u32, (h + crate::settings::RISE) as u32);
            s.layer.commit();
        }
        self.scroll_rein();
    }

    /// край отпустили: размер запоминается (обычный — нулём), прокрутка не остаётся за концом вкладки
    pub fn modal_resized(&mut self, sid: u32, side: u8) {
        let Some((w, h)) = self.surfs.get(&sid).map(|s| (s.w, s.h - crate::settings::RISE)) else { return };
        let keep = |v: i32, usual: i32| if v == usual { 0 } else { v };
        // только ту сторону, которую тянули: другая могла быть урезана экраном
        if side & 1 != 0 {
            self.st.set.settings_w = keep(w, crate::settings::SIZE.0);
        }
        if side & 2 != 0 {
            self.st.set.settings_h = keep(h, crate::settings::SIZE.1);
        }
        self.scroll_rein();
    }

    /// все клавиши — шеллу (запись сочетания): niri не ловит свои бинды, пока фокус у настроек
    pub fn inhibit_shortcuts(&mut self, on: bool) {
        if let Some(i) = self.ksi.take() {
            i.destroy();
        }
        if !on {
            return;
        }
        let surf = self.surfs.values().find(|s| s.kind == SKind::Modal).map(|s| s.layer.wl_surface().clone());
        let seat = self.seat.seats().next();
        if let (Some(mgr), Some(surf), Some(seat)) = (&self.ksi_mgr, surf, seat) {
            self.ksi = Some(mgr.inhibit_shortcuts(&surf, &seat, &self.qh, ()));
        }
    }

    /// окно держит клавиатуру монопольно; пока поверх него снимают экран — отдаёт её yami-shot
    pub fn modal_keys(&mut self, on: bool) {
        let kb = if on { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None };
        for s in self.surfs.values().filter(|s| s.kind == SKind::Modal && !s.closing) {
            s.layer.set_keyboard_interactivity(kb);
            s.layer.commit();
        }
    }

    pub fn close_modal(&mut self) {
        if self.st.modal.is_none() {
            return;
        }
        // следующее окно снова откроется по центру
        self.modal_at = None;
        self.keys_capture(None);
        if self.st.modal == Some(Modal::Walls) {
            self.walls_free();
        }
        if self.st.modal == Some(Modal::Settings) {
            self.flow_commit();
            self.sets_free();
            self.st.news.free();
            self.st.logs.free();
            self.dial_close();
            self.search_close();
            self.welcome_park();
            self.st.wifi_target.clear();
            self.st.wifi_pass.wipe();
        }
        if self.st.modal == Some(Modal::Launcher) {
            self.st.launcher.thumbs_free();
        }
        if self.st.modal == Some(Modal::Reply) {
            self.st.reply.field.wipe();
        }
        if self.st.modal == Some(Modal::MaskEdit) {
            self.st.mask_ed = None;
            yami_px::trim_heap();
        }
        // код настроек и выбора обоев велик, а нужен изредка: через полминуты — из памяти. После
        // лаунчера и прочих частых окон — нет: выгрузка задевает и горячий код (бар, тик), а он
        // тут же читается с диска обратно
        if matches!(self.st.modal, Some(Modal::Settings | Modal::Walls | Modal::Emoji)) {
            self.shed_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            yami_px::trim_heap();
        }
        self.st.modal = None;
        self.st.field_focus = None;
        self.close_kind(&SKind::Modal);
        self.close_kind(&SKind::Dim);
    }

    // ── всплывашки бара ─────────────────────────────────────────────────────
    /// всплывашка бара; at — точка на мониторе у модуля, который её открыл (x — середина у
    /// верхнего и нижнего бара, y — у бокового)
    pub fn open_popup(&mut self, kind: &'static str, out: &str, at: (i32, i32)) {
        let same = self.st.popup_is(kind);
        self.close_popup();
        self.close_menu();
        if same {
            return;
        }
        self.close_modal();
        self.st.popup = Some(Popup { kind, at: (out.to_string(), at.0, at.1), back: None });
        self.lyrics_want();
        // модули бара рисуют, открыта ли их всплывашка (стрелка трея, календарь)
        self.dirty(&SKind::Bar);
        match kind {
            "net" => net::refresh_wifi(self.tx.clone()),
            "bt" => net::refresh_bt(self.tx.clone()),
            "profile" => {
                crate::profile::refresh(None, self.tx.clone());
                if self.st.sys.bat.is_some() && !self.st.bat_hist.loaded {
                    self.st.bat_hist.load_async(&self.tx);
                }
            }
            "cal" => self.st.cal_month = 0,
            "bright" | "control" => self.ddc_want(true),
            _ => {}
        }
        self.viz_sync();
        let (w, h) = popups::size(kind, &self.st);
        // всплывашка по наведению ничего не ловит и клавиатуру не берёт
        let peek = kind == "peek";
        if !peek {
            self.mk_catcher(out);
        }
        let (x, top) = self.popup_place(out, at, w, h);
        let id = self.mk(SKind::Popup, out, Layer::Top, "yami-popup", Anchor::TOP | Anchor::LEFT, (w, h + 12), (top, 0, 0, x), -1, if peek { KeyboardInteractivity::None } else { KeyboardInteractivity::OnDemand });
        if let Some(s) = self.surfs.get_mut(&id) {
            s.margin = (x, top);
            s.applied = s.margin;
        }
    }

    /// левый верхний угол поверхности всплывашки w×h. Видимый край — в 6 px от бара (где бы он ни
    /// был); содержимое внутри поверхности опущено на высоту подъёма (12), поэтому сама поверхность
    /// выше на неё. Прибита к левому верхнему углу: от него меню трея ищет свою строку, а выросшая
    /// всплывашка (список сетей) встаёт заново, не уходя под нижний бар
    fn popup_place(&self, out: &str, at: (i32, i32), w: i32, h: i32) -> (i32, i32) {
        let (ow, oh) = self.output_size(out);
        let (bt, br, bb, bl) = self.bar_reserve(out);
        let (x, y) = if bl > 0 || br > 0 {
            // боковой бар: рядом с ним, по высоте — напротив модуля
            let x = if bl > 0 { bl + 6 } else { ow - br - 6 - w };
            (x.max(0), (at.1 - h / 2).clamp(6, (oh - h - 6).max(6)))
        } else if bb > 0 {
            ((at.0 - w / 2).clamp(6, (ow - w - 6).max(6)), (oh - bb - 6 - h).max(0))
        } else {
            ((at.0 - w / 2).clamp(6, (ow - w - 6).max(6)), bt + 6)
        };
        (x, (y - 12).max(0))
    }

    pub fn resize_popup(&mut self) {
        let Some(p) = &self.st.popup else { return };
        let (w, h) = popups::size(p.kind, &self.st);
        let (out, ax, ay) = p.at.clone();
        let (x, top) = self.popup_place(&out, (ax, ay), w, h);
        for s in self.surfs.values_mut() {
            if s.kind == SKind::Popup && !s.closing && (s.w != w || s.h != h + 12 || s.margin != (x, top)) {
                s.layer.set_size(w as u32, (h + 12) as u32);
                s.layer.set_margin(top, 0, 0, x);
                s.layer.commit();
                s.margin = (x, top);
                s.applied = s.margin;
            }
        }
    }

    pub fn close_popup(&mut self) {
        if let Some(p) = self.st.popup.take() {
            if p.kind == "media" {
                self.peek_off = Some(std::time::Instant::now());
                // и начатый до щелчка отсчёт — тоже
                self.peek.1 = self.peek.1.wrapping_add(1);
            }
            self.dirty(&SKind::Bar);
            self.st.field_focus = None;
            self.st.wifi_target.clear();
            self.st.wifi_pass.wipe();
            self.st.wifi_qr = None;
            self.close_kind(&SKind::Popup);
            if self.st.menu.is_none() && self.st.desk.renaming.is_none() {
                self.close_kind(&SKind::Catcher);
            }
            self.viz_sync();
        }
    }

    /// прозрачный ловец кликов мимо всплывашки (бар остаётся живым)
    pub fn mk_catcher(&mut self, out: &str) {
        // при переключении на другой монитор старый Catcher уходит, чтобы клики ловились на нужном экране
        for cid in self.find(&SKind::Catcher) {
            if self.surfs.get(&cid).is_some_and(|s| s.output != out) {
                self.destroy(cid);
            }
        }
        if self.find_on(&SKind::Catcher, out).is_none() {
            let id = self.mk(SKind::Catcher, out, Layer::Top, "yami-catch", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
            // ловит всё, кроме самого бара: бар живой, а поля вокруг плавающего — нет
            let (w, h) = self.output_size(out);
            let mut rs = vec![R::new(0, 0, w, h)];
            if let Some(b) = self.bar_rect(out) {
                rs = vec![R::new(0, 0, w, b.y), R::new(0, b.y, b.x, b.h), R::new(b.right(), b.y, w - b.right(), b.h), R::new(0, b.bottom(), w, h - b.bottom())];
                rs.retain(|r| r.w > 0 && r.h > 0);
            }
            if let Some(s) = self.surfs.get_mut(&id) {
                s.input = Some(rs);
            }
        }
    }

    // ── меню ────────────────────────────────────────────────────────────────
    pub fn open_menu(&mut self, m: menu::MenuState) {
        self.close_menu();
        let out = m.output.clone();
        let (w, h) = menu::size(&m, &mut self.res.fonts);
        let (ow, oh) = self.output_size(&out);
        // бар не закрываем, у какого бы края он ни был: меню из него встаёт рядом
        let (bt, br, bb, bl) = self.bar_reserve(&out);
        let x_min = 4 + bl;
        let x = m.x.clamp(x_min, (ow - w - 8 - br).max(x_min));
        let y_min = 4.max(bt - 4);
        let y = m.y.clamp(y_min, (oh - h - 8 - bb).max(y_min));
        self.st.menu = Some(m);
        self.mk_catcher(&out);
        self.mk(SKind::Menu, &out, Layer::Overlay, "yami-menu", Anchor::TOP | Anchor::LEFT, (w, h), (y, 0, 0, x), -1, KeyboardInteractivity::OnDemand);
    }
    pub fn close_menu(&mut self) {
        if self.st.menu.take().is_some() {
            self.close_kind(&SKind::Menu);
            if self.st.popup.is_none() && self.st.desk.renaming.is_none() {
                self.close_kind(&SKind::Catcher);
            }
        }
    }
}
