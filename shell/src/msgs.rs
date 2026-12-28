// Сообщения нитей (Msg): данные источников (niri, звук, сеть, D-Bus, сканы) приходят сюда и
// ложатся в State; что поменялось — помечается к перерисовке.

use crate::app::*;
use crate::{dbus, niri};
use std::time::Duration;

impl App {
    // ── сообщения нитей ─────────────────────────────────────────────────────
    pub(crate) fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::Niri(v) => {
                let layout_only = v.get("WindowLayoutsChanged").is_some();
                let (desk, overview) = (v.get("WorkspaceActivated").is_some(), v.get("OverviewOpenedOrClosed").is_some());
                let had_windows = !self.st.niri.wins.is_empty();
                // первый полный список окон: только теперь видно, что уже открыто
                let full_list = v.get("WindowsChanged").is_some();
                let evs = self.st.niri.handle(v);
                let mut casts = false;
                for e in evs {
                    match e {
                        niri::Ev::KbSwitched => {
                            self.show_osd("layout");
                            // под замком раскладка подписана на кнопке у края
                            for l in self.lock_surfs.iter_mut() {
                                l.dirty = true;
                            }
                        }
                        niri::Ev::NewWindow(id) => self.on_new_window(id),
                        niri::Ev::Casts => casts = true,
                        niri::Ev::Changed => {}
                    }
                }
                if casts {
                    // началась трансляция: код с паролем Wi-Fi — прочь с экрана
                    if self.st.wifi_qr.take().is_some() {
                        self.dirty(&SKind::Popup);
                    }
                    self.casts_changed();
                }
                if !layout_only {
                    self.st.session.dirty = true;
                }
                if full_list {
                    self.session_restore();
                }
                // «стол» при входе: полный список окон пришёл — делаем их плавающими (единичное новое окно уже обработал niri::handle)
                if full_list && !had_windows && !self.st.niri.wins.is_empty() && self.st.niri.stacking {
                    let on = self.st.niri.stacking;
                    self.st.niri.set_stacking(on);
                }
                if overview {
                    self.win_drag_overview();
                }
                if desk {
                    self.title_carry();
                }
                self.game_sync();
                self.lift_sync();
                self.sync_titles();
                if layout_only {
                    self.dock_recheck();
                } else {
                    self.sync_dock();
                    // окна и столы видны только в баре и доке: виджеты и всплывашки их не рисуют,
                    // а события niri идут на каждую смену фокуса
                    self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Dock));
                }
            }
            Msg::Ipc(cmd) => self.ipc(&cmd),
            Msg::Audio(a) => {
                let touched = self.st.audio.ready && (a.volume != self.st.audio.volume || a.muted != self.st.audio.muted);
                self.st.audio = a;
                if touched && self.st.started.elapsed() > Duration::from_millis(2500) {
                    self.show_osd("volume");
                }
                let tab = self.st.modal == Some(Modal::Settings) && self.st.stab == "sound";
                self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Popup | SKind::Osd) || (tab && *k == SKind::Modal));
            }
            Msg::Viz(v) => {
                // 30–60 раз в секунду: перерисовать только то, где эквалайзер (всплывашка с плеером,
                // виджет музыки, бар с модулем media), а не все бары и виджеты на всех мониторах
                let stopped = v.is_none();
                self.st.viz.push(v, self.st.set.music.sparks && self.st.set.anim());
                let (s, pop) = (&self.st.set, crate::popups::shows_viz(&self.st) || stopped);
                // бару и настройкам хватает каждого второго кадра
                let half = stopped || self.st.viz.n.is_multiple_of(2) || s.lite || s.music.fps <= 30;
                let bar = s.on_bar("media") && s.media_viz != "off" && half;
                let tab = half && self.music_tab();
                let ws: Vec<u32> = s.widgets.iter().filter(|w| w.on && crate::widgets::plays(&w.kind)).map(|w| w.id).collect();
                self.dirty_where(|k| match k {
                    SKind::Popup => pop,
                    SKind::Bar => bar,
                    SKind::Modal => tab,
                    SKind::Widget(id) => ws.contains(id),
                    _ => false,
                });
            }
            Msg::Media(m) => self.media_got(m),
            Msg::Players(l) => self.media_players(l),
            Msg::Themes(l, note, applied) => self.themes_listed(l, note, applied),
            Msg::Logs(rows) => self.logs_got(rows),
            Msg::Weather(gen, w) => self.weather_got(gen, w),
            Msg::WeatherHits(gen, r) => self.weather_hits_got(gen, r),
            Msg::WeatherGeo(r) => self.weather_geo_got(r),
            Msg::Phone(s) => self.phone_msg(s),
            Msg::PhoneErr(e) => self.phone_err(e),
            Msg::PhoneDir(p) => self.phone_dir_set(p),
            Msg::Backups(l, r) => self.bak_got(l, r),
            Msg::Lyrics(l) => {
                // ответ на прошлый трек — мимо
                if l.key == self.st.lyrics.key {
                    // другой текст просили, а его нет — прежний остаётся
                    if self.st.lyrics.busy && l.lines.is_empty() && !l.instrumental {
                        self.st.lyrics.busy = false;
                    } else {
                        self.st.lyrics = l;
                    }
                    // текста нет — всплывашка показывает обложку, и эквалайзеру нужен звук
                    self.viz_sync();
                    self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Bar | SKind::Modal));
                    self.scene_dirty();
                }
            }
            Msg::Art(url, img) => {
                if self.st.art.len() >= 4 && !self.st.art.contains_key(&url) {
                    let keep = self.st.media.art.clone();
                    self.st.art.retain(|k, _| *k == keep);
                }
                let failed = img.is_none() && url == self.st.media.art;
                self.st.art.insert(url, img.map(|d| crate::cover::Cover::new(*d)));
                self.scene_sync(failed);
                self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Popup | SKind::Widget(_)));
            }
            Msg::Notif(n) => self.on_notif(n),
            Msg::Update(i) => self.on_update(i),
            Msg::Badge(id, b) => self.dock_badge(id, b),
            Msg::NotifClose(id) => {
                self.st.notifs.remove(id, false);
                self.sync_notifs();
                // по спецификации: закрыто вызовом CloseNotification
                dbus::notif_closed(id, 3);
            }
            Msg::Tray(e) => {
                dbus::apply(&mut self.st.tray, e);
                self.dirty(&SKind::Bar);
                if self.st.popup_is("tray") {
                    self.dirty(&SKind::Popup);
                }
            }
            Msg::TrayMenu(svc, items) => self.open_tray_menu(&svc, items),
            Msg::Net(n) => {
                let tab = self.st.modal == Some(Modal::Settings) && self.st.stab == "net";
                // сети не хватило пароля — поле под ней, курсор в нём
                if !n.ask.is_empty() && (self.st.popup_is("net") || tab) {
                    self.st.wifi_target = n.ask.clone();
                    self.st.wifi_pass.wipe();
                    self.st.field_focus = Some("wifi");
                }
                self.st.net = n;
                if self.st.wifi_qr.as_ref().is_some_and(|w| crate::qr::target(&self.st).is_none_or(|n| n.ssid != w.0)) {
                    self.st.wifi_qr = None;
                }
                self.dirty_where(|k| *k == SKind::Popup || (tab && *k == SKind::Modal));
            }
            Msg::ShotDone => self.modal_keys(true),
            Msg::WifiQr(ssid, code) => self.wifi_qr_got(ssid, code),
            Msg::Bt(mut b) => {
                // сигналы BlueZ не знают, что идёт сопряжение: его состояние держим до ответа
                if !b.op {
                    b.msg = std::mem::take(&mut self.st.bt.msg);
                    b.busy = std::mem::take(&mut self.st.bt.busy);
                }
                self.bt_turned_on(&b);
                self.st.bt = b;
                let widget = self.st.set.widgets.iter().any(|w| w.on && w.kind == "bt");
                let tab = self.st.modal == Some(Modal::Settings) && self.st.stab == "bt";
                self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Bar) || (widget && matches!(k, SKind::Widget(_))) || (tab && *k == SKind::Modal));
            }
            Msg::Bright(v, show) => {
                self.st.bright = Some(v);
                self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Bar));
                // в панели управления и во всплывашке яркости ползунок и так на виду — OSD поверх лишний
                if show && self.st.set.osd_bright && !self.st.popup_is("control") && !self.st.popup_is("bright") {
                    self.show_osd("bright");
                }
            }
            Msg::KbdBright(v) => {
                if self.st.kbd_bright.is_some_and(|old| (old - v).abs() < 0.001) {
                    return;
                }
                self.st.kbd_bright = Some(v);
                if self.st.set.osd_bright {
                    self.show_osd("kbd-bright");
                }
            }
            Msg::Ddc(d) => self.ddc_found(d),
            Msg::DdcVal(bus, v) => {
                if let Some(m) = self.st.ddc.mons.iter_mut().find(|m| m.bus == bus) {
                    m.val = v;
                    self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Bar));
                }
            }
            Msg::Mic(v) => {
                // модуль убрали, пока нить спрашивала — не показывать
                let v = if crate::audio::WANT_REC.load(std::sync::atomic::Ordering::Relaxed) { v } else { vec![] };
                if v != self.st.mic {
                    self.st.mic = v;
                    self.privacy_dirty();
                }
            }
            Msg::Camera(v) => {
                if v != self.st.camera {
                    self.st.camera = v;
                    self.privacy_dirty();
                }
            }
            Msg::Picked(r) => self.dropped(r),
            Msg::CastPicked(id) => self.cast_picked(id),
            Msg::PortalTest(r) => {
                self.st.portal_test = Some(r);
                self.dirty(&SKind::Modal);
            }
            Msg::CastWho(stream, who) => {
                if let Some(c) = self.st.niri.casts.iter_mut().find(|c| c.stream == stream) {
                    c.who = who;
                    self.privacy_dirty();
                }
            }
            Msg::PrepareSleep => self.prepare_sleep(),
            Msg::Pam(gen, ok) => self.on_pam(gen, ok),
            Msg::Prof(p) => self.on_prof(p),
            Msg::BatLimit(v) => self.on_bat_limit(v),
            Msg::CaffeineFd(g, fd) => self.on_caffeine_fd(g, fd),
            Msg::Finger(ev) => self.on_finger(ev),
            Msg::Gyro(ev) => self.on_gyro(ev),
            Msg::Clip(generation, lines, ids) => {
                let rows_changed = lines.is_some();
                if !self.st.launcher.clip_ready(generation, lines, ids) {
                    return;
                }
                if rows_changed && self.st.modal == Some(Modal::Launcher) {
                    self.st.launcher.thumbs_start(self.tx.clone());
                }
                self.dirty(&SKind::Modal);
            }
            Msg::ClipThumb(k, img) => {
                if self.st.modal == Some(Modal::Launcher) {
                    self.st.launcher.thumbs.insert(k, img);
                    if self.st.launcher.clip {
                        self.dirty(&SKind::Modal);
                    }
                }
            }
            Msg::Plugin(id, p) => {
                if self.st.plugins.shown.get(&id) != Some(&p) {
                    self.st.plugins.shown.insert(id, p);
                    self.dirty(&SKind::Bar);
                }
            }
            Msg::LFiles(q, found) => {
                self.st.launcher.files = (q, found);
                if self.st.modal == Some(Modal::Launcher) && !self.st.launcher.clip {
                    self.st.launcher.refresh(&self.st.apps, &self.st.niri.wins);
                    self.dirty(&SKind::Modal);
                }
            }
            Msg::Wall(n, img, accent, by) => self.wall_ready(n, img, accent, by),
            Msg::Cut(n, r) => self.cut_ready(n, r),
            Msg::CutDl(g, r) => self.cut_dl(g, r),
            Msg::WallsListed(gen, dir, files, more) => self.walls_listed(gen, dir, files, more),
            Msg::WallThumb(gen, i, img) => self.walls_thumb(gen, i, img),
            Msg::WallsAsked(folder, got, back, out) => self.walls_asked(folder, got, back, out),
            Msg::WallDir(got) => self.wall_dir_picked(got),
            Msg::SkwdLayers(drawn) => self.skwd_layers(drawn),
            Msg::Curtain(n, imgs) => self.curtain_ready(n, imgs),
            Msg::Wave(n, imgs) => self.wave_shot(n, imgs),
            Msg::Theme => {
                self.sync_wall();
                self.wave_recolored();
                self.res.icons.drop_cache();
                self.st.restyle = crate::restyle::load();
                self.dirty(&SKind::Modal);
            }
            Msg::Install(e) => self.on_install(e),
            Msg::NiriLink(s, note) => {
                self.st.niri_link = s;
                self.st.niri_note = note;
                // первая настройка показывает, что ещё запускает конфиг: он мог поменяться
                if self.st.welcome.is_some() {
                    let others = crate::compcfg::others();
                    if let Some(w) = self.st.welcome.as_mut() {
                        w.others = others;
                    }
                }
                self.dirty(&SKind::Modal);
            }
            Msg::Restyled => {
                self.st.restyle = crate::restyle::load();
                self.dirty(&SKind::Modal);
            }
            Msg::Sets(b) => {
                self.st.sets_busy = false;
                // настройки успели закрыться — превью не нужны
                if self.st.modal == Some(Modal::Settings) {
                    self.st.sets = Some(*b);
                    self.dirty(&SKind::Modal);
                }
            }
            Msg::Dials(t, l) => self.dial_list(t, l),
            Msg::FontAdded(t, r, reopen) => self.font_added(t, r, reopen),
            Msg::FontGone(f, r) => self.font_gone(&f, r),
            Msg::SetAdded(r) => self.sets_added(r),
            Msg::TrashWiped(err) => {
                if let Some(e) = err {
                    self.toast_note("корзина не очищена", &e);
                }
                self.sync_dock();
                self.dirty_where(|k| matches!(k, SKind::Dock | SKind::Desktop));
            }
            Msg::DesktopChanged => self.desktop_reload(),
            Msg::DeskScan(seq, dir, items) => self.desk_scanned(seq, dir, items),
            Msg::DeskThumb(key, mtime, img) => self.desk_thumb(key, mtime, img),
            Msg::DeskDone(d) => self.desk_done(d),
            Msg::DeskPasted(files, dir, cut, cell) => self.desk_pasted(files, dir, cut, cell),
            Msg::DeskDropped(files, at, mv) => self.desk_dropped(files, at, mv),
            Msg::ShelfFiles(files) => self.shelf_take(files),
            Msg::ShelfWeighed(run, l) => self.shelf_weighed(run, l),
            Msg::ShelfThumb(run, p, m) => self.shelf_thumb(run, p, m),
            Msg::ShelfTells(run, p, f) => self.shelf_tells(run, p, f),
            Msg::ShelfDone(run, d, took) => self.shelf_done(run, *d, took),
            Msg::BatHist(samples) => {
                self.st.bat_hist.merge_loaded(samples);
                if self.st.popup_is("profile") {
                    self.dirty(&SKind::Popup);
                }
            }
        }
    }

    pub(crate) fn on_new_window(&mut self, id: u64) {
        self.session_place(id);
    }
}

impl App {
    /// bluetooth только что включился (или шелл впервые за вход застал его включённым): переподключить
    /// сопряжённые доверенные устройства, если так настроено (btReconnect, #36). Перезапуск шелла
    /// (msg restart) — тоже «впервые», поэтому раз за вход — по метке в XDG_RUNTIME_DIR
    fn bt_turned_on(&mut self, b: &crate::net::BtState) {
        if !self.st.set.bt_reconnect || !b.powered {
            return;
        }
        let was = &self.st.bt;
        let turned_on = was.present && !was.powered;
        let first = !was.present && {
            let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
            dir.is_some_and(|d| std::fs::OpenOptions::new().write(true).create_new(true).open(d.join("yami-bt-reconnected")).is_ok())
        };
        if turned_on || first {
            crate::net::bt_reconnect(b.devices.iter().filter(|d| d.reconnectable()).map(|d| d.path.clone()).collect(), self.tx.clone());
        }
    }
}
