// «Стол» на niri: окно, получившее фокус, — сверху. Плавающие окна niri рисует над лентой всегда, а программа,
// развернувшая себя сама (своей кнопкой, Mod+F), уезжает в ленту: фокус у неё, а на экране — плавающее поверх.
// Такое окно возвращаем к плавающим и разворачиваем сами, как двойной щелчок по шапке; «развернуть» в самой
// программе ещё раз — прежнее место. Одинокое развёрнутое, полный экран и игры не трогаем.

use crate::app::{App, State};
use crate::gfx::R;
use crate::niri::Win;
use serde_json::json;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// «на весь экран» niri сперва говорит «в ленте» и только потом даёт размер: раньше не судим
const SETTLE: Duration = Duration::from_millis(350);
/// вернулось в ленту быстрее — программа настаивает: не спорим, пока фокус не сменится
const STUBBORN: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    /// развернуть плавающим
    Fill,
    /// вернуть прежнее место
    Restore,
    /// просто сделать плавающим
    Float,
}

#[derive(Default)]
pub struct Lift {
    /// где окно было, пока плавало неразвёрнутым
    home: HashMap<u64, R>,
    /// рамка плавающего окна: у развёрнутого программой её нет, и niri возвращает её не сразу
    edge: f64,
    /// с какого времени окно в ленте
    tiled: HashMap<u64, Instant>,
    focus: Option<u64>,
    /// фокус сменился, а решения по нему ещё не было
    fresh: bool,
    going: Option<(u64, What, Instant)>,
    /// последнее поднятое и когда
    last: Option<(u64, Instant)>,
    armed: bool,
    /// куда поставлено: проверить, когда окно примет размер
    aim: Option<(u64, R)>,
}

struct Seen {
    full: bool,
    game: bool,
    big: bool,
    /// развёрнуто нами
    ours: bool,
    /// на этом столе есть видимое плавающее
    covered: bool,
    /// фокус только что пришёл
    fresh: bool,
}

fn verdict(s: &Seen) -> Option<What> {
    if s.full || s.game {
        None
    } else if s.big && s.ours {
        Some(What::Restore)
    } else if s.big && s.covered {
        Some(What::Fill)
    } else if s.covered && s.fresh {
        Some(What::Float)
    } else {
        None
    }
}

/// «картинка в картинке» живёт поверх всего и никого не закрывает
fn pip(w: &Win) -> bool {
    matches!(w.title.as_str(), "Picture-in-Picture" | "Картинка в картинке") // i18n-ok
}

fn covered(st: &State, w: &Win) -> bool {
    st.niri.wins.iter().any(|o| o.id != w.id && o.ws == w.ws && o.floating && !st.niri.is_min(o) && !pip(o))
}

/// окно не помнит, где плавало (программа открылась развёрнутой): середина рабочей области
fn middle(a: R) -> R {
    let (w, h) = (a.w * 2 / 3, a.h * 2 / 3);
    R::new(a.x + (a.w - w) / 2, a.y + (a.h - h) / 2, w, h)
}

impl App {
    /// после каждого события niri
    pub fn lift_sync(&mut self) {
        if self.st.niri.comp != crate::comp::Comp::Niri || !self.st.niri.stacking {
            self.st.lift = Lift::default();
            return;
        }
        let now = Instant::now();
        let st = &mut self.st;
        let l = &mut st.lift;
        for w in &st.niri.wins {
            if !w.floating {
                l.tiled.entry(w.id).or_insert(now);
                continue;
            }
            l.tiled.remove(&w.id);
            if let Some((x, y)) = w.layout.pos.filter(|_| !st.saved_max.contains_key(&w.id) && l.going.is_none_or(|g| g.0 != w.id)) {
                l.home.insert(w.id, R::new(x.round() as i32, y.round() as i32, w.layout.size.0.round() as i32, w.layout.size.1.round() as i32));
                l.edge = w.layout.inset;
            }
        }
        l.home.retain(|id, _| st.niri.wins.iter().any(|w| w.id == *id));
        l.tiled.retain(|id, _| st.niri.wins.iter().any(|w| w.id == *id));
        let focus = st.niri.focused_win().map(|w| w.id);
        if focus != l.focus {
            (l.focus, l.fresh, l.last) = (focus, true, None);
        }
        if self.lift_land(now) || self.st.niri.overview || self.st.locked {
            return;
        }
        let Some(w) = self.st.niri.focused_win().cloned() else { return };
        if w.floating || self.st.niri.is_min(&w) {
            self.st.lift.fresh = false;
            return;
        }
        let since = self.st.lift.tiled.get(&w.id).map_or(Duration::ZERO, |t| now - *t);
        if since < SETTLE {
            return self.lift_later(SETTLE - since);
        }
        let out = self.st.niri.ws.iter().find(|x| Some(x.id) == w.ws).map(|x| x.output.clone()).unwrap_or_else(|| self.focus_out());
        let ((ow, oh), area) = (self.output_size(&out), self.work_area(&out));
        let (tw, th) = (w.layout.size.0.round() as i32, w.layout.size.1.round() as i32);
        let seen = Seen {
            full: w.fullscreen || (tw >= ow && th >= oh),
            game: crate::games::is_game(&self.st.set, &w.app_id),
            big: tw * 10 >= area.w * 9 && th * 10 >= area.h * 9,
            ours: self.st.saved_max.contains_key(&w.id),
            covered: covered(&self.st, &w),
            fresh: std::mem::take(&mut self.st.lift.fresh),
        };
        let Some(what) = verdict(&seen) else { return };
        let l = &mut self.st.lift;
        if l.last.is_some_and(|(id, at)| id == w.id && l.tiled.get(&id).is_some_and(|t| *t < at + STUBBORN)) {
            return;
        }
        l.last = Some((w.id, now));
        l.going = Some((w.id, what, now));
        let home = l.home.get(&w.id).copied().unwrap_or_else(|| middle(area));
        if what == What::Fill {
            self.st.saved_max.insert(w.id, (home.x, home.y, home.w, home.h));
        }
        if !self.st.niri.floated_by_us.contains(&w.id) {
            self.st.niri.floated_by_us.push(w.id);
        }
        self.st.niri.act(json!({"ToggleWindowFloating": {"id": w.id}}));
        // размер — сразу, чтобы окно не сжалось на миг; место — когда niri скажет, где оно
        if let Some(to) = self.lift_aim(w.id, what) {
            self.lift_size(w.id, to);
        }
    }

    /// куда встанет окно вместе с рамкой, без шапки
    fn lift_aim(&self, id: u64, what: What) -> Option<R> {
        let mut w = self.st.niri.win(id)?.clone();
        match what {
            What::Float => None,
            What::Restore => self.st.saved_max.get(&id).map(|&(x, y, w, h)| R::new(x, y, w, h)),
            What::Fill => {
                let out = self.st.niri.ws.iter().find(|x| Some(x.id) == w.ws).map(|x| x.output.clone()).unwrap_or_else(|| self.focus_out());
                (w.floating, w.layout.inset) = (true, self.st.lift.edge);
                let (a, th) = (self.work_area(&out), crate::titles::head(&self.st, &w));
                Some(R::new(a.x, a.y + th, a.w, a.h - th))
            }
        }
    }

    fn lift_size(&self, id: u64, to: R) {
        let b = 2 * (self.st.lift.edge.round() as i32).clamp(0, 16);
        self.st.niri.act(json!({"SetWindowWidth": {"id": id, "change": {"SetFixed": (to.w - b).max(1)}}}));
        self.st.niri.act(json!({"SetWindowHeight": {"id": id, "change": {"SetFixed": (to.h - b).max(1)}}}));
    }

    /// окно стало плавающим: на место. `true` — ещё ждём
    fn lift_land(&mut self, now: Instant) -> bool {
        let Some((id, what, at)) = self.st.lift.going else { return false };
        let Some(w) = self.st.niri.win(id).filter(|_| now - at < Duration::from_secs(2)).cloned() else {
            self.st.lift.going = None;
            return false;
        };
        let Some((x, y)) = w.layout.pos.filter(|_| w.floating) else { return true };
        self.st.lift.going = None;
        let to = self.lift_aim(id, what);
        if what == What::Restore {
            self.st.saved_max.remove(&id);
        }
        if let Some(to) = to {
            self.de_shift(id, (to.x - x.round() as i32) as f64, (to.y - y.round() as i32) as f64);
            self.st.lift.aim = Some((id, to));
            let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(SETTLE), |_, _, app: &mut App| {
                app.lift_check();
                calloop::timer::TimeoutAction::Drop
            });
        }
        false
    }

    /// размер с рамкой niri отсчитывает от окна, а рамка появилась уже по дороге: один раз поправить
    fn lift_check(&mut self) {
        let Some((id, to)) = self.st.lift.aim.take() else { return };
        let Some(w) = self.st.niri.win(id).filter(|w| w.floating).cloned() else { return };
        let Some((x, y)) = w.layout.pos else { return };
        if (w.layout.size.0.round() as i32, w.layout.size.1.round() as i32) != (to.w, to.h) {
            self.lift_size(id, to);
        }
        self.de_shift(id, (to.x - x.round() as i32) as f64, (to.y - y.round() as i32) as f64);
    }

    fn lift_later(&mut self, d: Duration) {
        if std::mem::replace(&mut self.st.lift.armed, true) {
            return;
        }
        use calloop::timer::{TimeoutAction, Timer};
        let _ = self.handle.insert_source(Timer::from_duration(d + Duration::from_millis(10)), |_, _, app: &mut App| {
            app.st.lift.armed = false;
            app.lift_sync();
            app.sync_titles();
            TimeoutAction::Drop
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(big: bool, ours: bool, covered: bool, fresh: bool) -> Seen {
        Seen { full: false, game: false, big, ours, covered, fresh }
    }

    #[test]
    fn a_window_under_a_floating_one_is_lifted() {
        assert_eq!(verdict(&seen(true, false, true, true)), Some(What::Fill));
        // развернулось само, пока фокус уже был у него
        assert_eq!(verdict(&seen(true, false, true, false)), Some(What::Fill));
        assert_eq!(verdict(&seen(false, false, true, true)), Some(What::Float));
        // «развернуть» в программе второй раз
        assert_eq!(verdict(&seen(true, true, false, false)), Some(What::Restore));
    }

    #[test]
    fn a_lone_window_a_game_and_full_screen_stay() {
        assert_eq!(verdict(&seen(true, false, false, true)), None);
        // в ленту его поставили сами (Mod+V): без смены фокуса не спорим
        assert_eq!(verdict(&seen(false, false, true, false)), None);
        for (full, game) in [(true, false), (false, true)] {
            assert_eq!(verdict(&Seen { full, game, ..seen(true, true, true, true) }), None);
        }
    }

    #[test]
    fn a_window_with_no_past_gets_the_middle() {
        assert_eq!(middle(R::new(0, 40, 1200, 900)), R::new(200, 190, 800, 600));
    }
}
