// Кто ест процессор и память: пять программ во всплывашке «система», с кнопкой «завершить». Считаем, только пока
// всплывашка открыта. Процессы одной программы (вкладки браузера) — одной строкой; чужие и системные не показываем.

use crate::app::{App, SKind, State};
use crate::font::PX;
use crate::gfx::R;
use crate::ui::{Act, Tone, Ui};
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct Task {
    pub name: String,
    /// доля всего процессора, 0…1
    pub cpu: f32,
    pub mb: f32,
    /// (pid, время запуска): к моменту щелчка pid мог достаться другому
    pub pids: Vec<(i32, u64)>,
}

#[derive(Default)]
pub struct Tasks {
    pub top: Vec<Task>,
    /// такты процессов прошлого замера
    prev: HashMap<i32, u64>,
    at: Option<Instant>,
    /// «завершить» нажато один раз
    pub sure: Option<String>,
}

pub const ROWS: usize = 5;
/// без них сеанс кончится: закрыть не предлагаем, но сколько едят — видно
const KEEP: &[&str] = &["yami-shell", "yami", "niri", "niri-session", "Hyprland", "sway", "labwc", "river", "wayfire", "systemd", "dbus-daemon", "dbus-broker", "dbus-broker-launch", "pipewire", "wireplumber", "pipewire-pulse", "Xwayland", "xwayland-satellite", "yami-agents", "greetd", "login", "sd-pam"];

fn read(prev: &HashMap<i32, u64>, secs: f32) -> (Vec<Task>, HashMap<i32, u64>) {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: обе функции только возвращают число
    let (uid, tick, page) = unsafe { (libc::getuid(), libc::sysconf(libc::_SC_CLK_TCK).max(1) as f32, libc::sysconf(libc::_SC_PAGESIZE).max(1) as f32) };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let mut now = HashMap::new();
    let mut by: HashMap<String, Task> = HashMap::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else { continue };
        if !e.metadata().is_ok_and(|m| m.uid() == uid) {
            continue;
        }
        let Some((name, ticks, start)) = look(pid) else { continue };
        // своя память: без общих страниц, иначе каждая вкладка браузера считала бы его библиотеки заново
        let mb = std::fs::read_to_string(e.path().join("statm")).ok().and_then(|s| {
            let mut w = s.split(' ').skip(1).map(|x| x.parse::<f32>().unwrap_or(0.0));
            Some((w.next()? - w.next()?).max(0.0) * page / 1_048_576.0)
        });
        let t = by.entry(name.clone()).or_insert_with(|| Task { name, ..Default::default() });
        t.mb += mb.unwrap_or(0.0);
        t.cpu += prev.get(&pid).map_or(0.0, |p| ticks.saturating_sub(*p) as f32) / tick / secs.max(0.2) / cores;
        t.pids.push((pid, start));
        now.insert(pid, ticks);
    }
    let mut v: Vec<Task> = by.into_values().collect();
    // гигабайт памяти весит как десятая часть процессора: наверху и те, и другие
    let w = |t: &Task| t.cpu + t.mb / 10_240.0;
    v.sort_by(|a, b| w(b).total_cmp(&w(a)).then_with(|| a.name.cmp(&b.name)));
    v.truncate(ROWS);
    (v, now)
}

/// программа процесса, такты, время запуска. Имя — по исполняемому файлу: вкладки браузера зовут себя
/// «Isolated Web Co», а это всё тот же браузер
fn look(pid: i32) -> Option<(String, u64, u64)> {
    let (comm, ticks, start) = stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().trim_end_matches(" (deleted)").to_string()));
    Some((exe.unwrap_or(comm), ticks, start))
}

/// /proc/PID/stat: имя, такты процессора, время запуска. В имени бывают пробелы и скобки
fn stat(s: &str) -> Option<(String, u64, u64)> {
    let (a, b) = (s.find('(')?, s.rfind(')')?);
    let f: Vec<&str> = s.get(b + 2..)?.split(' ').collect();
    Some((s.get(a + 1..b)?.to_string(), f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?, f.get(19)?.parse().ok()?))
}

pub fn height() -> i32 {
    ROWS as i32 * 24 + 8
}

pub fn draw(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    for (i, k) in st.tasks.top.iter().enumerate() {
        let r = R::new(b.x, b.y + i as i32 * 24, b.w, 24);
        let sure = st.tasks.sure.as_deref() == Some(k.name.as_str());
        let keep = KEEP.contains(&k.name.as_str());
        if ui.hover(r) {
            ui.cv.plate(r, t.surface);
        }
        // имя программы не переводим
        ui.cv.text_in(ui.f, PX, R::new(r.x + 6, r.y, r.w - 236, r.h), &k.name, if keep { t.text_dim } else { t.text });
        ui.text_right(PX, R::new(r.right() - 230, r.y, 52, r.h), &format!("{:.0}%", k.cpu * 100.0), if k.cpu > 0.25 { t.ember } else { t.text_dim });
        let mem = if k.mb >= 1024.0 { crate::tf!("{:.1} ГБ", "{:.1} GB", "{:.1} GB", k.mb / 1024.0) } else { crate::tf!("{:.0} МБ", "{:.0} MB", "{:.0} MB", k.mb) };
        ui.text_right(PX, R::new(r.right() - 174, r.y, 70, r.h), &mem, t.text_dim);
        if !keep {
            ui.button(R::new(r.right() - 98, r.y + 1, 98, 22), if sure { "точно?" } else { "завершить" }, "", if sure { Tone::Danger } else { Tone::Ghost }, false, true, Act::TaskEnd(k.name.clone()));
        }
    }
}

impl App {
    /// раз в секунду, пока открыта всплывашка «система»; закрыли — забыть всё
    pub fn tasks_tick(&mut self) {
        if !self.st.popup_is("sys") {
            if self.st.tasks.at.is_some() {
                self.st.tasks = Tasks::default();
            }
            return;
        }
        let k = &mut self.st.tasks;
        let secs = k.at.replace(Instant::now()).map_or(1.0, |t| t.elapsed().as_secs_f32());
        (k.top, k.prev) = read(&k.prev, secs);
        self.dirty(&SKind::Popup);
    }

    /// первое нажатие спрашивает, второе просит программу закрыться (SIGTERM: она успеет сохраниться)
    pub fn task_end(&mut self, name: String) {
        if self.st.tasks.sure.as_deref() != Some(name.as_str()) {
            self.st.tasks.sure = Some(name);
        } else {
            self.st.tasks.sure = None;
            for (pid, start) in self.st.tasks.top.iter().filter(|t| t.name == name).flat_map(|t| &t.pids) {
                let same = look(*pid).is_some_and(|(n, _, s)| n == name && s == *start);
                if same && *pid > 1 {
                    // SAFETY: свой процесс, имя и время запуска только что сверены
                    unsafe { libc::kill(*pid, libc::SIGTERM) };
                }
            }
        }
        self.dirty(&SKind::Popup);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stat_survives_brackets_in_a_name() {
        let s = "42 (Web (x) y) S 1 42 42 0 -1 4194304 100 0 0 0 7 5 0 0 20 0 1 0 9999 1000 10 18446744073709551615";
        assert_eq!(super::stat(s), Some(("Web (x) y".into(), 12, 9999)));
    }
}
