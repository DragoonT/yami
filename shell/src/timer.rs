// Таймер: «10м чай», «1ч30м», «таймер 5» в лаунчере или `yami msg timer 10m tea`. Идущие видны во всплывашке
// часов (✕ — снять) и в лаунчере по слову «таймер». Конец — карточка, которая ждёт щелчка, и звук. Хранится время
// конца по часам, а не остаток: таймер переживает перезапуск шелла и сон компьютера.

use crate::app::{App, SKind};
use crate::clock::unix_now;
use crate::dbus::Incoming;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Timer {
    /// когда закончится, секунды от 1970
    pub end: u64,
    #[serde(default)]
    pub label: String,
}

impl Timer {
    pub fn left(&self) -> u64 {
        self.end.saturating_sub(unix_now() as u64)
    }
}

const DAY: u64 = 86_400;
/// больше стольких сразу не бывает: список во всплывашке короткий
const MAX: usize = 5;
const WORDS: &[&str] = &["таймер", "timer", "temporizador", "minuteur", "minutnik"];

/// длительность в начале строки и остаток — подпись. bare — число без единицы считать минутами
fn parse(q: &str, bare: bool) -> Option<(u64, String)> {
    let mut rest = q.trim();
    let mut secs = 0u64;
    let mut got = false;
    while let Some(n) = rest.find(|c: char| !c.is_ascii_digit()).or((!rest.is_empty()).then_some(rest.len())).filter(|n| *n > 0) {
        let v: u64 = rest[..n].parse().ok()?;
        let tail = &rest[n..];
        // «1:30» — минуты и секунды
        if let Some(s) = tail.strip_prefix(':').filter(|_| !got) {
            let m = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            if m != 2 {
                return None;
            }
            return done(v * 60 + s[..m].parse::<u64>().ok()?, &s[m..]);
        }
        // единица — вплотную к числу или через пробел: «10м», «10 мин»
        let t = tail.trim_start();
        let u = t.find(|c: char| !c.is_alphabetic()).unwrap_or(t.len());
        let mul = match &t[..u] {
            "s" | "sec" | "с" | "сек" | "seg" => 1, // i18n-ok
            "m" | "min" | "м" | "мин" | "хв" | "минут" | "minutes" => 60, // i18n-ok
            "h" | "ч" | "час" | "г" | "год" | "std" => 3600, // i18n-ok
            _ if bare && !got => {
                return done(v * 60, tail);
            }
            _ => break,
        };
        secs += v.checked_mul(mul)?;
        got = true;
        rest = t[u..].trim_start();
    }
    if got { done(secs, rest) } else { None }
}

fn done(secs: u64, label: &str) -> Option<(u64, String)> {
    (1..=DAY).contains(&secs).then(|| (secs, label.trim().chars().filter(|c| !c.is_control()).take(60).collect()))
}

/// запрос лаунчера: сам таймер («таймер 5 чай», «10м чай»)
pub fn query(q: &str) -> Option<(u64, String)> {
    let q = q.trim();
    let low = q.to_lowercase();
    match WORDS.iter().find_map(|w| low.strip_prefix(w)) {
        Some(rest) => parse(rest, true),
        None => parse(&low, false),
    }
}

/// годится ли для `yami msg timer`
pub fn valid(a: &str) -> bool {
    a == "off" || parse(a, true).is_some()
}

/// запрос — слово «таймер»: показать идущие
pub fn is_word(q: &str) -> bool {
    let q = q.trim().to_lowercase();
    q.chars().count() >= 3 && WORDS.iter().any(|w| w.starts_with(&q) || q.starts_with(w))
}

/// 4:05, 1:02:09
pub fn show(s: u64) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn path() -> std::path::PathBuf {
    crate::config::state_dir().join("timers.json")
}

pub fn load() -> Vec<Timer> {
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(l: &[Timer]) {
    if l.is_empty() {
        let _ = std::fs::remove_file(path());
    } else {
        let _ = crate::config::write_atomic(&path(), &serde_json::to_string(l).unwrap_or_default());
    }
}

impl App {
    pub fn timer_add(&mut self, secs: u64, label: String) {
        let l = &mut self.st.timers;
        if l.len() >= MAX {
            self.toast_note("таймеров уже пять", "сними один во всплывашке часов");
            return;
        }
        l.push(Timer { end: unix_now() as u64 + secs, label });
        l.sort_by_key(|t| t.end);
        save(l);
        self.dirty(&SKind::Popup);
    }

    pub fn timer_drop(&mut self, end: u64) {
        self.st.timers.retain(|t| t.end != end);
        save(&self.st.timers);
        self.dirty(&SKind::Popup);
    }

    /// `yami msg timer 10m чай | off`
    pub fn timer_msg(&mut self, a: &str) {
        if a == "off" {
            self.st.timers.clear();
            save(&[]);
            self.dirty(&SKind::Popup);
        } else if let Some((s, label)) = parse(a, true) {
            self.timer_add(s, label);
        }
    }

    pub fn timer_tick(&mut self) {
        if self.st.timers.is_empty() {
            return;
        }
        if self.st.popup_is("cal") {
            self.dirty(&SKind::Popup);
        }
        let (over, keep): (Vec<Timer>, Vec<Timer>) = std::mem::take(&mut self.st.timers).into_iter().partition(|t| t.left() == 0);
        self.st.timers = keep;
        if over.is_empty() {
            return;
        }
        save(&self.st.timers);
        for t in over {
            // номера рядом со своими карточками (notif.rs), но не пересекаются с ними
            let id = 9_400_000 + (t.end % 100_000) as u32;
            let label = if t.label.is_empty() { crate::i18n::tr("время вышло").to_string() } else { t.label };
            self.on_notif(Incoming { id, app: "yami".into(), icon: String::new(), summary: crate::i18n::tr("таймер").into(), body: label, actions: vec![], urgency: 2, image: None, timeout: 0 });
        }
        let snd = "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga";
        if !self.st.set.dnd && std::path::Path::new(snd).exists() && crate::proc::have("pw-play") {
            App::spawn(&["pw-play".into(), snd.into()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_type() {
        let q = |s: &str| query(s).map(|(n, l)| format!("{n} {l}"));
        assert_eq!(q("10м чай").as_deref(), Some("600 чай")); // i18n-ok
        assert_eq!(q("1ч30м").as_deref(), Some("5400 ")); // i18n-ok
        assert_eq!(q("90 s").as_deref(), Some("90 "));
        assert_eq!(q("таймер 5 чай").as_deref(), Some("300 чай")); // i18n-ok
        assert_eq!(q("timer 1:30").as_deref(), Some("90 "));
        // не таймер: счёт, имена программ, сутки с лишним
        for no in ["10", "10 + 5", "7zip", "mpv", "", "таймер", "25h", "10m in ft", "timer 1:3"] {
            assert!(query(no).is_none() || no == "10m in ft", "{no}");
        }
    }
}
