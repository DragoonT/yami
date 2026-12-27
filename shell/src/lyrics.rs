// Тексты песен (#13): всплывашка музыки, карточка у бара, сцена. Откуда, по порядку: сам плеер (MPRIS
// xesam:asText), файл .lrc или .txt рядом с треком (xesam:url), кеш, LRCLIB (подбор — lyrfind.rs) — только
// если разрешено (службы → «тексты песен из сети»). Ответ сети кешируется в ~/.cache/yami/lyrics, «не
// нашлось» — тоже, на три дня. В памяти — только текст текущего трека. LRC с метками времени —
// построчно (у расширенного — и по словам), без меток — простым текстом.

use crate::app::Msg;
use crate::media::MediaState;
use crate::lyrfind::Song;
use calloop::channel::Sender;
use std::path::PathBuf;
use std::process::Command;

/// текст длиннее — не текст песни (и не держим его в памяти)
pub const MAX_TEXT: u64 = 256 << 10;
const MAX_LINES: usize = 2000;

pub struct Line {
    /// секунда трека; у простого текста — -1
    pub at: f64,
    pub text: String,
    /// расширенный LRC: секунда и доля строки (в буквах), с которой она звучит
    pub words: Vec<(f64, f32)>,
}

#[derive(Default)]
pub struct Lyrics {
    /// трек, к которому текст: исполнитель \t название
    pub key: String,
    pub lines: Vec<Line>,
    /// у строк есть время (LRC)
    pub synced: bool,
    /// поиск закончен; lines пуст — текста нет
    pub done: bool,
    /// служба говорит: трек без слов
    pub instrumental: bool,
    /// какой по счёту из похожих текстов показан и сколько их всего (кнопка «другой текст»)
    pub pick: (usize, usize),
    /// служба не ответила — это не «текста нет»
    pub failed: bool,
    /// ищется другой текст, прежний пока на месте
    pub busy: bool,
    /// строка, с которой всплывашка нарисована последний раз (tick перерисует на следующей)
    pub shown: Option<usize>,
}

pub fn key(m: &MediaState) -> String {
    format!("{}\t{}", m.artist.trim(), m.title.trim())
}

impl Lyrics {
    /// строка, что звучит на позиции pos (с); у простого текста — нет
    pub fn now(&self, pos: f64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines.iter().rposition(|l| l.at <= pos + 0.15)
    }
    /// через сколько секунд сменится строка (у простого текста — никогда)
    pub fn next_in(&self, pos: f64) -> Option<f64> {
        if !self.synced {
            return None;
        }
        self.lines.iter().map(|l| l.at - 0.15 - pos).find(|d| *d > 0.0)
    }
}

/// разбор: LRC ([мм:сс.xx] строка; меток у строки бывает несколько, теги [ar:…] пропускаются,
/// [offset:±мс] сдвигает всё) или простой текст
pub fn parse(text: &str) -> (Vec<Line>, bool) {
    let mut out: Vec<Line> = vec![];
    let mut offset = 0.0;
    let mut synced = false;
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times = vec![];
        let mut meta = false;
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            let tag = &r[..end];
            match stamp(tag) {
                Some(t) => times.push(t),
                None if times.is_empty() && tag.contains(':') => {
                    if let Some(v) = tag.strip_prefix("offset:") {
                        if let Ok(ms) = v.trim().parse::<f64>() {
                            if ms.is_finite() {
                                offset = ms.clamp(-60_000.0, 60_000.0) / 1000.0;
                            }
                        }
                    }
                    meta = true;
                    break;
                }
                None => break,
            }
            rest = r[end + 1..].trim_start();
        }
        if meta {
            continue;
        }
        if !times.is_empty() {
            synced = true;
            for t in times {
                out.push(timed(t, rest));
            }
        } else {
            out.push(Line { at: -1.0, text: tidy(raw), words: vec![] });
        }
        if out.len() >= MAX_LINES {
            break;
        }
    }
    if synced {
        // LRC: строки без меток (заголовки) не нужны; положительный offset — текст раньше
        out.retain(|l| l.at >= 0.0);
        for l in out.iter_mut() {
            l.at = (l.at - offset).max(0.0);
            for w in l.words.iter_mut() {
                w.0 -= offset;
            }
        }
        out.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
    // пустые строки (в LRC — проигрыши): подряд — одна, по краям не нужны
    out.dedup_by(|b, a| a.text.is_empty() && b.text.is_empty());
    if out.first().is_some_and(|l| l.text.is_empty()) {
        out.remove(0);
    }
    if out.last().is_some_and(|l| l.text.is_empty()) {
        out.pop();
    }
    (out, synced)
}

/// строка с меткой: метки слов <мм:сс.xx> (расширенный LRC) вынимаются из текста
fn timed(at: f64, s: &str) -> Line {
    let mut marks = vec![];
    let mut text = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        text.push_str(&rest[..i]);
        match rest[i + 1..].find('>').and_then(|e| Some((stamp(&rest[i + 1..i + 1 + e])?, i + e + 2))) {
            Some((t, end)) => {
                marks.push((t, tidy(&text).chars().count()));
                rest = &rest[end..];
            }
            None => {
                text.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    text.push_str(rest);
    let text = tidy(&text).split_whitespace().collect::<Vec<_>>().join(" ");
    let n = text.chars().count().max(1) as f32;
    Line { at, words: marks.into_iter().map(|(t, c)| (t, (c as f32 / n).min(1.0))).collect(), text }
}

/// строка как есть, только без управляющих символов (табуляция — пробел): шрифту их не нарисовать
fn tidy(s: &str) -> String {
    s.trim().chars().filter_map(|c| match c {
        '\t' => Some(' '),
        c if c.is_control() => None,
        c => Some(c),
    }).collect()
}

/// «мм:сс», «мм:сс.xx», «мм:сс:xx» → секунды
fn stamp(tag: &str) -> Option<f64> {
    let (m, s) = tag.split_once(':')?;
    if m.is_empty() || !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let s = match s.split_once(':') {
        Some((a, b)) => format!("{a}.{b}"),
        None => s.to_string(),
    };
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let v = m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?;
    v.is_finite().then_some(v)
}

/// как искать: можно ли в сеть, строгость (lyrfind::MATCH), который из похожих просят (None — любой: и свой, и сохранённый)
#[derive(Clone)]
pub struct How {
    pub net: bool,
    pub level: String,
    pub nth: Option<usize>,
}

/// найти текст в своей нити → Msg::Lyrics
pub fn fetch(m: &MediaState, how: How, tx: Sender<Msg>) {
    let key = key(m);
    let player = if !m.inst.is_empty() { m.inst.clone() } else { m.player.clone() };
    let song = Song { artist: m.artist.clone(), title: m.title.clone(), len: m.length };
    let id = crate::lyrfind::begin();
    let run = move || {
        let mut ly = Lyrics { key: key.clone(), done: true, pick: (0, 0), ..Default::default() };
        // просят другой текст — свой и сохранённый уже видели
        let own = if how.nth.is_some() { None } else { from_player(&player, "xesam:asText").or_else(|| from_file(&player)) };
        let text = own.or_else(|| match cached(&key).filter(|_| how.nth.is_none()) {
            Some(hit) => hit,
            None if how.net => match patient(&song, &how, id, || tx.send(Msg::Lyrics(Lyrics { key: key.clone(), done: true, failed: true, ..Default::default() })).is_ok()) {
                Ok(l) => {
                    ly.pick = (if l.is_empty() { 0 } else { how.nth.unwrap_or(0) % l.len() }, l.len());
                    let f = l.into_iter().nth(ly.pick.0);
                    ly.instrumental = f.as_ref().is_some_and(|f| f.text.is_empty());
                    store(&key, f.as_ref().map(|f| if f.text.is_empty() { INSTRUMENTAL } else { f.text.as_str() }));
                    f.map(|f| f.text)
                }
                Err(()) => {
                    ly.failed = true;
                    None
                }
            },
            None => None,
        });
        if text.as_deref() == Some(INSTRUMENTAL) {
            ly.instrumental = true;
        } else {
            (ly.lines, ly.synced) = text.map(|t| parse(&t)).unwrap_or_default();
        }
        let _ = tx.send(Msg::Lyrics(ly));
    };
    std::thread::Builder::new().name("lyrics".into()).spawn(run).ok();
}

/// служба не ответила — скажем об этом и, пока играет та же песня, спросим ещё: чаще всего она просто перегружена
fn patient(song: &Song, how: &How, id: u64, say: impl Fn() -> bool) -> Result<Vec<crate::lyrfind::Found>, ()> {
    for wait in [6, 25] {
        match crate::lyrfind::search(song, &how.level, id) {
            Err(()) if how.nth.is_none() && !crate::lyrfind::stale(id) && say() => std::thread::sleep(std::time::Duration::from_secs(wait)),
            r => return r,
        }
        if crate::lyrfind::stale(id) {
            return Err(());
        }
    }
    crate::lyrfind::search(song, &how.level, id)
}

/// в кеше вместо текста: трек без слов
const INSTRUMENTAL: &str = "[yami:instrumental]";

/// поле метаданных плеера, как есть (текст бывает многострочным — отдельным вызовом, не в -F)
fn from_player(player: &str, field: &str) -> Option<String> {
    let mut c = Command::new("playerctl");
    if !player.is_empty() {
        c.args(["-p", player]);
    }
    let o = c.args(["metadata", field]).stderr(std::process::Stdio::null()).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.success() && !s.is_empty() && s.len() as u64 <= MAX_TEXT).then_some(s)
}

/// «трек.lrc» или «трек.txt» рядом с файлом, который играет
fn from_file(player: &str) -> Option<String> {
    let url = from_player(player, "xesam:url")?;
    let p = yami_px::icons::uri_path(&url)?;
    ["lrc", "txt"].iter().find_map(|e| yami_px::paths::read_capped(&p.with_extension(e), MAX_TEXT)).map(|b| String::from_utf8_lossy(&b).into_owned()).filter(|s| !s.trim().is_empty())
}

fn cache_dir() -> PathBuf {
    yami_px::paths::cache_dir().join("yami/lyrics")
}

fn cache_file(key: &str) -> PathBuf {
    // FNV-1a: имя файла из исполнителя и названия, без них самих в пути; «2» — подбор с версии 3.2:
    // прежние «не нашлось» не в счёт
    let h = yami_px::fnv(yami_px::FNV0, key.as_bytes());
    cache_dir().join(format!("2-{h:016x}.lrc"))
}

/// Some(Some) — текст есть, Some(None) — недавно искали и не нашли, None — не искали
fn cached(key: &str) -> Option<Option<String>> {
    let p = cache_file(key);
    let m = std::fs::metadata(&p).ok()?;
    if m.len() == 0 {
        let fresh = m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() < 3 * 86400);
        return fresh.then_some(None);
    }
    let b = yami_px::paths::read_capped(&p, MAX_TEXT)?;
    Some(Some(String::from_utf8_lossy(&b).into_owned()))
}

fn store(key: &str, text: Option<&str>) {
    static TIDY: std::sync::Once = std::sync::Once::new();
    let d = cache_dir();
    TIDY.call_once(|| yami_px::paths::tidy(&d, 365, 8 << 20));
    let _ = yami_px::paths::write_atomic(&cache_file(key), text.unwrap_or(""));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_and_plain() {
        let (l, s) = parse("[ar:Someone]\n[offset:+500]\n[00:01.00]one\n[00:03.50][00:10.00]two\n[01:02:30]three\n");
        assert!(s);
        let v: Vec<(f64, &str)> = l.iter().map(|x| (x.at, x.text.as_str())).collect();
        assert_eq!(v, vec![(0.5, "one"), (3.0, "two"), (9.5, "two"), (61.8, "three")]);
        let ly = Lyrics { lines: l, synced: true, done: true, ..Default::default() };
        assert_eq!(ly.now(0.0), None);
        assert_eq!(ly.now(3.2), Some(1));
        assert!((ly.next_in(3.2).unwrap() - 6.15).abs() < 1e-9);
        let (l, s) = parse("\n\nfirst\n\n\nsecond\n\n");
        assert!(!s);
        assert_eq!(l.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), vec!["first", "", "second"]);
        // скобки в простом тексте — не метки
        let (l, s) = parse("[Chorus]\nla la");
        assert!(!s);
        assert_eq!(l.len(), 2);
        // проигрыши LRC: подряд — один, по краям — прочь; табуляция — пробел
        let (l, _) = parse("[00:01.00]\n[00:02.00]a\tb\n[00:03.00]\n[00:04.00] \n[00:05.00]c\n[00:06.00]\n");
        assert_eq!(l.iter().map(|x| (x.at, x.text.as_str())).collect::<Vec<_>>(), vec![(2.0, "a b"), (3.0, ""), (5.0, "c")]);
    }

    #[test]
    fn word_marks_leave_the_text() {
        let (l, s) = parse("[00:10.00] <00:10.00> One <00:11.50> two <00:12.00>\n[00:14.00]a < b <3\n");
        assert!(s);
        assert_eq!((l[0].text.as_str(), l[1].text.as_str()), ("One two", "a < b <3"));
        assert_eq!(l[0].words.len(), 3);
        assert_eq!((l[0].words[1].0, l[0].words[2].1), (11.5, 1.0));
        assert!(l[1].words.is_empty());
    }
}
