// Подбор текста песни в LRCLIB. Плееры подписывают треки как попало: «MACAN, Скриптонит», «Кино - Группа
// крови (Official Video) [HD]», канал вместо исполнителя, « - Remastered 2011», латиница вместо
// кириллицы. Поэтому: из подписи — несколько догадок (кто и что), запросы по ним параллельно, а
// каждый ответ получает оценку: похожесть названия и исполнителя (через транслит), длительность, та
// ли версия (ремикс, концерт, замедленная). Берётся лучший; остальные — по кнопке «другой текст».

use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// насколько похожим должен быть текст: строго, обычно, хоть какой-то
pub const MATCH: &[(&str, &str)] = &[("strict", "точно"), ("normal", "обычно"), ("loose", "свободно")];

fn need(level: &str) -> f32 {
    match level {
        "strict" => 0.82,
        "loose" => 0.5,
        _ => 0.66,
    }
}

/// что ищем
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub artist: String,
    pub title: String,
    pub len: f64,
}

/// догадка: исполнитель (бывает пуст) и название
#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub artist: String,
    pub title: String,
}

/// найденный текст
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub text: String,
    pub synced: bool,
    pub score: f32,
    /// трек без слов
    pub instrumental: bool,
}

/// номер последнего поиска: трек сменился — прежний поиск бросает запросы на полпути
static LAST: AtomicU64 = AtomicU64::new(0);

pub fn begin() -> u64 {
    LAST.fetch_add(1, Ordering::SeqCst) + 1
}
pub fn stale(id: u64) -> bool {
    id != 0 && LAST.load(Ordering::SeqCst) != id
}

/// приписки, которые песню не меняют
const NOISE: &[&str] = &[
    "official", "video", "audio", "lyric", "lyrics", "clip", "hd", "hq", "4k", "remaster", "remastered", "explicit", "clean", "visualizer", "visualiser", "mv", "m/v", "single", "album", "version", "original", "mix",
    "stereo", "mono", "bonus", "track", "prod", "feat", "ft", "featuring", "with", "deluxe", "edition", "ost", "soundtrack", "from", "премьера", "клип", "текст", "официальный", "официальное", "видео", "аудио", "трек", "песня", "сингл", "альбом", "при", "участии", // i18n-ok
];
/// а эти — другая запись: слова или время в ней другие
const OTHER: &[&[&str]] = &[
    &["remix", "ремикс", "rmx", "mashup"], // i18n-ok
    &["live", "концерт", "концертная", "лайв"], // i18n-ok
    &["slowed", "замедленная"], // i18n-ok
    &["sped", "nightcore", "ускоренная"], // i18n-ok
    &["acoustic", "акустика", "unplugged"], // i18n-ok
    &["cover", "кавер"], // i18n-ok
    &["instrumental", "karaoke", "минус", "инструментал", "караоке"], // i18n-ok
    &["demo", "демо"], // i18n-ok
];

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').map(|w| w.replace(['\'', '’'], "").to_lowercase()).filter(|w| !w.is_empty()).collect()
}

/// номера версий из OTHER, которые названы в подписи
fn versions(s: &str) -> Vec<usize> {
    let w = words(s);
    (0..OTHER.len()).filter(|i| w.iter().any(|w| OTHER[*i].contains(&w.as_str()))).collect()
}

/// кириллица латиницей, без диакритики: «Кино» и «Kino», «Beyoncé» и «Beyonce» — одно и то же
pub fn plain(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let r = match c {
            'а' => "a", 'б' => "b", 'в' => "v", 'г' | 'ґ' => "g", 'д' => "d", 'е' | 'ё' | 'э' | 'є' => "e", 'ж' => "zh", 'з' => "z", 'и' | 'й' | 'ы' | 'і' | 'ї' | 'y' | 'j' => "i", 'к' => "k",
            'л' => "l", 'м' => "m", 'н' => "n", 'о' => "o", 'п' => "p", 'р' => "r", 'с' => "s", 'т' => "t", 'у' | 'ў' => "u", 'ф' => "f", 'х' => "h", 'ц' => "c", 'ч' => "ch", 'ш' | 'щ' => "sh",
            'ъ' | 'ь' => "", 'ю' => "iu", 'я' => "ia",
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ą' | 'ā' => "a", 'é' | 'è' | 'ê' | 'ë' | 'ę' | 'ē' => "e", 'í' | 'ì' | 'î' | 'ï' => "i", 'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => "o",
            'ú' | 'ù' | 'û' | 'ü' => "u", 'ç' | 'ć' | 'č' => "c", 'ñ' | 'ń' => "n", 'ł' => "l", 'ś' | 'š' => "s", 'ß' => "ss", 'ź' | 'ż' | 'ž' => "z", 'ý' | 'ÿ' => "i",
            '&' => " and ",
            '\'' | '’' | '`' => "",
            c if c.is_alphanumeric() => {
                o.push(c);
                continue;
            }
            _ => " ",
        };
        o.push_str(r);
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// похожесть строк 0..1: по парам букв; порядок слов не важен
fn alike(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let pairs = |s: &str| -> Vec<(char, char)> {
        let mut v: Vec<(char, char)> = s
            .split(' ')
            .flat_map(|w| {
                // с краем слова: короткие слова тоже дают пары
                let c: Vec<char> = std::iter::once('^').chain(w.chars()).collect();
                c.windows(2).map(|p| (p[0], p[1])).collect::<Vec<_>>()
            })
            .collect();
        v.sort_unstable();
        v
    };
    let (x, y) = (pairs(a), pairs(b));
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    let (mut i, mut j, mut same) = (0, 0, 0);
    while i < x.len() && j < y.len() {
        match x[i].cmp(&y[j]) {
            std::cmp::Ordering::Equal => (i, j, same) = (i + 1, j + 1, same + 1),
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    2.0 * same as f32 / (x.len() + y.len()) as f32
}

/// название без приписок: скобки и хвосты « - …», « | …» из одного шума убираются, остальное остаётся
fn tidy(title: &str) -> String {
    let noisy = |s: &str| {
        let w = words(s);
        let year = |w: &str| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit());
        w.is_empty() || matches!(w[0].as_str(), "feat" | "ft" | "featuring" | "with" | "prod" | "при") || w.iter().any(|w| OTHER.iter().any(|o| o.contains(&w.as_str()))) || w.iter().all(|w| NOISE.contains(&w.as_str()) || year(w) || w.parse::<u32>().is_ok()) // i18n-ok
    };
    let mut out = String::new();
    let mut rest = title;
    while let Some(i) = rest.find(['(', '[', '{', '【']) {
        out.push_str(&rest[..i]);
        let open = rest[i..].chars().next().unwrap_or('(');
        let close = match open {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            _ => '】',
        };
        let body = &rest[i + open.len_utf8()..];
        let end = body.find(close).unwrap_or(body.len());
        if !noisy(&body[..end]) {
            // «Песня (Что-то важное)» — часть названия
            out.push(' ');
            out.push_str(&body[..end]);
            out.push(' ');
        }
        rest = body.get(end + close.len_utf8()..).unwrap_or("");
    }
    out.push_str(rest);
    let mut s = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // хвосты: « - Remastered 2011», « | Official Video», « // премьера»
    for sep in [" - ", " – ", " — ", " | ", " // ", " • "] {
        while let Some((a, b)) = s.rsplit_once(sep) {
            if a.trim().is_empty() || !noisy(b) {
                break;
            }
            s = a.trim().to_string();
        }
    }
    // «Song feat. Кто-то» без скобок
    let low = s.to_lowercase();
    if low.len() == s.len() {
        if let Some(i) = [" feat. ", " feat ", " ft. ", " ft ", " featuring ", " prod. ", " prod by "].iter().filter_map(|k| low.find(k)).min().filter(|i| *i > 0 && s.is_char_boundary(*i)) {
            s.truncate(i);
        }
    }
    s.trim_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '«' | '»' | '“' | '”')).to_string()
}

/// имя канала → исполнитель: « - Topic», «VEVO», «Official»
fn channel(a: &str) -> String {
    let mut s = a.trim().trim_end_matches(" - Topic").trim_end_matches(" - Тема").trim().to_string(); // i18n-ok
    if let Some(x) = s.strip_suffix("VEVO") {
        // «TheWeekndVEVO» → «The Weeknd»
        let mut o = String::new();
        for c in x.trim().chars() {
            if c.is_uppercase() && o.chars().last().is_some_and(char::is_lowercase) {
                o.push(' ');
            }
            o.push(c);
        }
        s = o;
    }
    for t in [" Official", " Music", " official", " Channel", " Official Channel"] {
        s = s.trim_end_matches(t).to_string();
    }
    s
}

/// исполнители по отдельности: «A, B & C feat. D»
fn split_artists(a: &str) -> Vec<String> {
    let mut s = a.to_string();
    for k in [" feat. ", " feat ", " ft. ", " ft ", " featuring ", " & ", " x ", " X ", " и ", " and ", " with ", " vs. ", " vs ", " × ", ";", "/", "\\"] { // i18n-ok
        s = s.replace(k, ",");
    }
    s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

/// догадки по подписи плеера: самые вероятные — первыми
pub fn guesses(artist: &str, title: &str) -> Vec<Guess> {
    let mut out: Vec<Guess> = vec![];
    fn add(out: &mut Vec<Guess>, a: &str, t: &str) {
        let g = Guess { artist: a.trim().to_string(), title: t.trim().to_string() };
        if !g.title.is_empty() && !out.contains(&g) {
            out.push(g);
        }
    }
    let (a, t) = (channel(artist), tidy(title));
    let parts = [" - ", " – ", " — ", " | ", " ~ "].iter().find_map(|s| t.split_once(*s)).map(|(x, y)| (channel(x), tidy(y)));
    if let Some((x, y)) = parts {
        // «Исполнитель - Песня» в названии: канал при этом кто угодно
        let known = !a.is_empty() && alike(&plain(&x), &plain(&a)) > 0.6;
        let back = !a.is_empty() && alike(&plain(&y), &plain(&a)) > 0.6;
        if back {
            add(&mut out, &a, &x);
        } else {
            add(&mut out, &x, &y);
        }
        if !known && !back {
            // дефис бывает и в самом названии
            add(&mut out, &a, &t);
        }
        add(&mut out, &y, &x);
    } else {
        add(&mut out, &a, &t);
    }
    let first = out.first().cloned();
    if let Some(g) = first {
        let by = split_artists(&g.artist);
        if by.len() > 1 {
            add(&mut out, &by[0], &g.title);
            add(&mut out, &by[1], &g.title);
        }
        // часть названия в скобках мешает поиску
        if let Some(i) = title.find(['(', '[']).filter(|i| *i > 2) {
            let short = tidy(&title[..i]);
            if !short.contains(" - ") {
                add(&mut out, &by.first().cloned().unwrap_or_default(), &short);
            }
        }
        add(&mut out, "", &g.title);
    }
    out
}

/// оценка ответа 0..1 (и чуть выше за удобство) против догадок
pub fn score(song: &Song, gs: &[Guess], got: (&str, &str, f64), synced: bool) -> f32 {
    let (ga, gt, dur) = got;
    let (xt, xt_full) = (plain(&tidy(gt)), plain(gt));
    let xa: Vec<String> = split_artists(ga).iter().map(|a| plain(a)).collect();
    let xa_full = plain(ga);
    let mut best = 0f32;
    for g in gs {
        let t = plain(&g.title);
        if t.is_empty() || xt.is_empty() {
            continue;
        }
        let mut title = alike(&t, &xt).max(alike(&t, &xt_full));
        // «Кино - Группа крови» целиком в названии у того, кто залил текст
        let both = plain(&format!("{} {}", g.artist, g.title));
        if !g.artist.is_empty() {
            title = title.max(alike(&both, &xt_full) * 0.96);
        }
        let artist = if g.artist.is_empty() {
            None
        } else {
            let mine: Vec<String> = split_artists(&g.artist).iter().map(|a| plain(a)).collect();
            let pair = mine.iter().flat_map(|m| xa.iter().map(move |x| alike(m, x))).fold(0.0, f32::max);
            Some(pair.max(alike(&plain(&g.artist), &xa_full)).max(if xt_full.contains(&plain(&g.artist)) { 0.9 } else { 0.0 }))
        };
        let s = match artist {
            // имя песни главное, но чужой исполнитель — чужая песня
            Some(a) => title * 0.58 + a * 0.42 - if a < 0.35 { 0.2 } else { 0.0 } - if title < 0.5 { 0.25 } else { 0.0 },
            // исполнитель неизвестен: без совпавшей длительности — слабая догадка
            None if song.artist.is_empty() => title * 0.74 - if title < 0.75 { 0.25 } else { 0.0 },
            // а раз он назван, то песня с тем же именем у другого — почти наверняка другая
            None => title * 0.42 - if title < 0.9 { 0.25 } else { 0.0 },
        };
        best = best.max(s);
    }
    if song.len > 0.0 && dur > 0.0 {
        let d = (song.len - dur).abs();
        best += match d {
            d if d <= 2.5 => 0.12,
            d if d <= 6.0 => 0.05,
            d if d <= 15.0 => -0.04,
            // видео с заставкой длиннее песни; метки времени там всё равно не попадут
            d if d <= 45.0 => if synced { -0.16 } else { -0.08 },
            _ => if synced { -0.34 } else { -0.18 },
        };
    }
    let (want, have) = (versions(&song.title), versions(gt));
    best -= want.iter().filter(|v| !have.contains(v)).count().min(1) as f32 * 0.05;
    best -= have.iter().filter(|v| !want.contains(v)).count() as f32 * 0.16;
    best
}

/// запрос к lrclib. Ok(None) — «нет такого», Err — ответа нет (сеть, время, ошибка сервера)
fn get(path: &str, q: &[(&str, String)]) -> Result<Option<Value>, ()> {
    // служба отвечает по 2–5 секунд, на редкие песни — дольше: ждём терпеливо
    let o = crate::proc::curl_get(20, 4_000_000, &format!("https://lrclib.net/api/{path}"), q).args(["-w", "\n%{http_code}"]).stderr(std::process::Stdio::null()).output().map_err(|_| ())?;
    let n = o.stdout.iter().rposition(|b| *b == b'\n').ok_or(())?;
    match (o.status.success(), &o.stdout[n + 1..]) {
        // при HTTP 200 не-JSON (страница входа чужого Wi-Fi) — сбой сети, а не «текста нет»
        (true, b"200") => serde_json::from_slice(&o.stdout[..n]).map(Some).map_err(|_| ()),
        (true, b"404") => Ok(None),
        _ => Err(()),
    }
}

/// ответ службы → текст с оценкой
fn found(song: &Song, gs: &[Guess], v: &Value) -> Option<Found> {
    let s = |k: &str| v[k].as_str().unwrap_or("");
    let text = |k: &str| Some(s(k)).filter(|t| !t.trim().is_empty() && t.len() as u64 <= crate::lyrics::MAX_TEXT);
    let instrumental = v["instrumental"].as_bool() == Some(true);
    let dur = v["duration"].as_f64().unwrap_or(0.0);
    let (text, synced) = match (text("syncedLyrics"), text("plainLyrics")) {
        (Some(t), _) => (t, true),
        (None, Some(t)) => (t, false),
        _ if instrumental => ("", false),
        _ => return None,
    };
    let score = score(song, gs, (s("artistName"), s("trackName"), dur), synced);
    Some(Found { text: text.to_string(), synced, score, instrumental })
}

/// лучшие тексты по убыванию; Err — служба не ответила ни на один запрос
pub fn search(song: &Song, level: &str, id: u64) -> Result<Vec<Found>, ()> {
    let gs = guesses(&song.artist, &song.title);
    let Some(top) = gs.first().cloned() else { return Ok(vec![]) };
    let min = need(level);
    let mut jobs: Vec<(&str, Vec<(&str, String)>)> = vec![];
    if !top.artist.is_empty() {
        let mut q = vec![("artist_name", top.artist.clone()), ("track_name", top.title.clone())];
        if song.len > 0.0 {
            q.push(("duration", format!("{}", song.len.round() as i64)));
        }
        jobs.push(("get", q));
        let one = split_artists(&top.artist).into_iter().next().unwrap_or_default();
        jobs.push(("search", vec![("artist_name", one), ("track_name", top.title.clone())]));
    }
    jobs.push(("search", vec![("q", format!("{} {}", top.artist, top.title).trim().to_string())]));
    let first = jobs.len();
    for g in gs.iter().skip(1).take(5) {
        jobs.push(("search", if g.artist.is_empty() { vec![("track_name", g.title.clone())] } else { vec![("q", format!("{} {}", g.artist, g.title))] }));
    }
    let out: Mutex<Vec<Found>> = Mutex::new(vec![]);
    let answered = std::sync::atomic::AtomicBool::new(false);
    let failed = std::sync::atomic::AtomicBool::new(false);
    let run = |job: &(&str, Vec<(&str, String)>)| {
        // сбой — ещё одна попытка: служба под нагрузкой иногда отвечает 5xx
        for turn in 0..2 {
            if stale(id) {
                return;
            }
            match get(job.0, &job.1) {
                Ok(v) => {
                    answered.store(true, Ordering::Relaxed);
                    let l = match v {
                        Some(Value::Array(l)) => l,
                        Some(v) => vec![v],
                        None => vec![],
                    };
                    let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
                    for f in l.iter().take(60).filter_map(|v| found(song, &gs, v)).filter(|f| f.score >= min) {
                        if !o.iter().any(|x| x.text == f.text) {
                            o.push(f);
                        }
                    }
                    return;
                }
                Err(()) if turn == 0 => std::thread::sleep(std::time::Duration::from_millis(700)),
                Err(()) => failed.store(true, Ordering::Relaxed),
            }
        }
    };
    let good = || out.lock().map(|o| o.iter().any(|f| f.synced && f.score > 0.9)).unwrap_or(false);
    // сначала верные запросы, остальные догадки — если уверенного ответа нет; не больше трёх сразу
    for part in [&jobs[..first], &jobs[first..]] {
        for three in part.chunks(3) {
            if good() || stale(id) {
                break;
            }
            std::thread::scope(|s| {
                for j in three {
                    s.spawn(|| run(j));
                }
            });
        }
    }
    let mut l = out.into_inner().unwrap_or_else(|e| e.into_inner());
    if l.is_empty() && (!answered.load(Ordering::Relaxed) || failed.load(Ordering::Relaxed)) {
        // часть запросов без ответа: «нет текста» тут не доказано, запоминать нечего
        return Err(());
    }
    // с метками времени — лучше, если похожи почти одинаково
    let rank = |f: &Found| f.score + if f.synced { 0.12 } else { 0.0 } - if f.instrumental { 0.1 } else { 0.0 };
    l.sort_by(|a, b| rank(b).total_cmp(&rank(a)));
    l.truncate(8);
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(a: &str, t: &str) -> Guess {
        Guess { artist: a.into(), title: t.into() }
    }

    #[test]
    fn reads_the_way_players_name_things() {
        let first = |a: &str, t: &str| guesses(a, t).into_iter().next().unwrap();
        assert_eq!(first("", "Кино - Группа крови (Official Video) [HD]"), g("Кино", "Группа крови")); // i18n-ok
        assert_eq!(first("Band - Topic", "Song"), g("Band", "Song"));
        assert_eq!(first("Queen", "Bohemian Rhapsody - Remastered 2011"), g("Queen", "Bohemian Rhapsody"));
        assert_eq!(first("TheWeekndVEVO", "The Weeknd - Blinding Lights (Official Audio)"), g("The Weeknd", "Blinding Lights"));
        assert_eq!(first("Some Uploader", "Radiohead - Creep | lyrics"), g("Radiohead", "Creep"));
        assert_eq!(first("Eminem", "Love The Way You Lie (feat. Rihanna)"), g("Eminem", "Love The Way You Lie"));
        assert_eq!(first("Eminem", "Love The Way You Lie ft. Rihanna"), g("Eminem", "Love The Way You Lie"));
        // скобки с частью названия не выбрасываются, но короткий вариант тоже пробуется
        let l = guesses("Rupert Holmes", "Escape (The Pina Colada Song)");
        assert_eq!(l[0].title, "Escape The Pina Colada Song");
        assert!(l.contains(&g("Rupert Holmes", "Escape")));
        // исполнители списком — и по одному
        assert!(guesses("MACAN, Скриптонит", "ASPHALT 8").contains(&g("MACAN", "ASPHALT 8"))); // i18n-ok
        assert!(guesses("", "").is_empty());
        for odd in ["(", "[]", " - ", "a (", "İ feat. x", "【", "ß (ß", "|", "🙂 - 🙂 (🙂"] {
            guesses(odd, odd);
        }
    }

    #[test]
    fn one_song_in_two_alphabets() {
        assert_eq!(plain("Группа крови"), "gruppa krovi"); // i18n-ok
        assert!(alike(&plain("Кино"), &plain("Kino")) > 0.99); // i18n-ok
        assert!(alike(&plain("Beyoncé"), "beionce") > 0.99);
        assert!(alike(&plain("Скриптонит"), &plain("Scriptonite")) > 0.55); // i18n-ok
        assert!(alike("group of blood", "gruppa krovi") < 0.4);
    }

    #[test]
    fn takes_the_right_song_and_leaves_the_wrong_ones() {
        let song = Song { artist: "MACAN, Скриптонит".into(), title: "Asphalt 8 (feat. X)".into(), len: 150.0 }; // i18n-ok
        let gs = guesses(&song.artist, &song.title);
        let s = |a: &str, t: &str, d: f64| score(&song, &gs, (a, t, d), true);
        let min = need("normal");
        assert!(s("MACAN", "ASPHALT 8", 150.5) > 0.95);
        assert!(s("MACAN & Scriptonite", "Asphalt 8", 151.0) > min);
        assert!(s("MACAN", "Asphalt 8 (Slowed)", 190.0) < s("MACAN", "Asphalt 8", 150.0) - 0.3);
        assert!(s("MACAN", "Кино", 150.0) < min, "same artist, another song"); // i18n-ok
        assert!(s("Imagine Dragons", "Asphalt", 150.0) < min, "another artist");
        // видео без исполнителя: спасает длительность
        let song = Song { title: "группа крови".into(), len: 286.0, ..Default::default() }; // i18n-ok
        let gs = guesses("", &song.title);
        assert!(score(&song, &gs, ("Кино", "Группа крови", 286.0), true) > min); // i18n-ok
        assert!(score(&song, &gs, ("Кино", "Группа крови", 100.0), true) < min); // i18n-ok
    }

    /// живые подписи плееров: `cargo test -p yami-shell lyrfind -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn lrclib_live() {
        let list = [
            ("Кино", "Группа крови (Remastered)", 286.0), // i18n-ok
            ("", "Kino - Gruppa krovi [HD]", 0.0),
            ("Drake, Rihanna", "Too Good", 263.0),
            ("Some Channel", "Nirvana - Smells Like Teen Spirit (Official Music Video)", 279.0),
            ("Queen", "Bohemian Rhapsody - Remastered 2011", 354.0),
            ("Скриптонит, Niman", "Положение", 283.0), // i18n-ok
            ("pyrokinesis - Topic", "Я приду к тебе с клубникой в декабре", 278.0), // i18n-ok
            ("Linkin Park", "Numb (Official Music Video) [4K UPGRADE] – Linkin Park", 187.0),
            ("Miyagi & Andy Panda - Topic", "Kosandra", 220.0), // i18n-ok
            ("Макс Корж", "Макс Корж - Малый повзрослел (official video clip)", 0.0), // i18n-ok
            ("Сплин", "Выхода нет", 227.0), // i18n-ok
            ("Би-2", "Полковнику никто не пишет", 293.0), // i18n-ok
            ("Король и Шут", "Лесник", 193.0), // i18n-ok
            ("The Weeknd", "The Weeknd - Blinding Lights (Official Audio)", 200.0),
            ("Billie Eilish, Khalid", "lovely (with Khalid)", 200.0),
            ("Rammstein", "Rammstein - Sonne (Official Video) [Remastered in 4K]", 0.0),
            ("Daft Punk", "Get Lucky (feat. Pharrell Williams & Nile Rodgers) - Radio Edit", 248.0),
            ("Земфира", "Искала", 214.0), // i18n-ok
            ("ABBAVEVO", "ABBA - Dancing Queen (Official Lyric Video)", 231.0),
            ("Молчат Дома", "Судно (Борис Рыжий)", 141.0), // i18n-ok
        ];
        let mut miss = vec![];
        // по пять песен сразу: служба чужая и бесплатная
        for five in list.chunks(5) {
            let l: Vec<_> = std::thread::scope(|s| {
                let hs: Vec<_> = five.iter().map(|(a, t, len)| s.spawn(move || search(&Song { artist: a.to_string(), title: t.to_string(), len: *len }, "normal", 0))).collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for ((_, t, _), r) in five.iter().zip(l) {
                println!("{t}: {:?}", r.as_ref().map(|l| l.iter().map(|f| (f.score, f.synced, f.text.lines().next().unwrap_or(""))).take(2).collect::<Vec<_>>()));
                if !r.is_ok_and(|l| l.first().is_some_and(|f| f.synced)) {
                    miss.push(*t);
                }
            }
        }
        assert!(miss.is_empty(), "not found: {miss:?}");
        assert_eq!(search(&Song { artist: "zzqx no such band".into(), title: "zzqx no such song 9137".into(), ..Default::default() }, "normal", 0), Ok(vec![]));
    }
}
