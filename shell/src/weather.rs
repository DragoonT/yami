// Погода (#6): модуль бара `weather`, всплывашка с почасовым и 5-дневным прогнозом, живым поиском
// городов и автоопределением по IP, плюс виджет на столе. Open-Meteo (без ключа), строгий HTTPS,
// кэш в ~/.cache/yami/weather.json, поколение запросов (gen) исключает гонки и зависание busy.

use crate::app::{App, Msg, SKind};
use crate::config::Settings;
use serde::{Deserialize, Serialize};

/// как часто спрашивать, с
pub const EVERY: u64 = 20 * 60;
/// после ошибки — раньше
const RETRY: u64 = 5 * 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// ГГГГ-ММ-ДД по времени того места
    pub date: String,
    pub code: i32,
    pub hi: f32,
    pub lo: f32,
    /// вероятность осадков, %
    pub precip: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hour {
    /// «12:00», «15:00»…
    pub label: String,
    pub code: i32,
    pub day: bool,
    pub temp: f32,
    pub precip: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CityHit {
    pub name: String,
    pub region: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

impl CityHit {
    /// компактная строка для настройки `weatherCity`: имя + точные координаты (0 повторных геокодингов)
    pub fn spec(&self) -> String {
        format!("{} @ {:.3}, {:.3}", self.name, self.lat, self.lon)
    }

    pub fn sub(&self) -> String {
        match (self.region.is_empty(), self.country.is_empty()) {
            (false, false) => format!("{}, {}", self.region, self.country),
            (false, true) => self.region.clone(),
            (true, false) => self.country.clone(),
            (true, true) => format!("{:.2}, {:.2}", self.lat, self.lon),
        }
    }
}

#[derive(Default)]
pub struct WeatherUi {
    /// открыта панель поиска города прямо во всплывашке погоды
    pub picker: bool,
    pub searching: bool,
    pub locating: bool,
    pub hits: Vec<CityHit>,
    pub search_err: String,
    pub gen: u64,
    pub search_gen: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Weather {
    /// город и единицы, для которых ответ (key)
    pub key: String,
    pub place: String,
    pub lat: f64,
    pub lon: f64,
    pub temp: f32,
    pub feels: f32,
    pub hum: f32,
    pub wind: f32,
    /// атмосферное давление, гПа
    pub pressure: f32,
    /// вероятность осадков сейчас, %
    pub precip: u8,
    pub code: i32,
    pub day: bool,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
    /// когда получен ответ, unix с; 0 — ответа ещё не было
    pub at: u64,
    /// последняя ошибка (данные тогда — прежние)
    pub err: String,
}

impl Weather {
    pub fn has(&self) -> bool {
        self.at > 0
    }
}

/// для чего спрашивать: город и единицы; пустой город — погоды нет
pub fn key(s: &Settings) -> String {
    let c = s.weather_city.trim();
    if c.is_empty() {
        String::new()
    } else {
        format!("{c}\t{}", s.weather_units)
    }
}

/// разобрать строку города формата «Москва @ 55.755, 37.617» → (имя, lat, lon)
pub fn parse_city_spec(s: &str) -> Option<(String, f64, f64)> {
    let (name, coords) = s.split_once('@')?;
    let (la, lo) = crate::night::geo(coords.trim())?;
    let clean: String = name.trim().chars().take(40).collect();
    if clean.is_empty() {
        return None;
    }
    Some((clean, la, lo))
}

/// человекочитаемое имя города для поля ввода (без «@ lat, lon»)
pub fn display_city(s: &str) -> String {
    if let Some((name, _, _)) = parse_city_spec(s) {
        name
    } else {
        s.trim().to_string()
    }
}

fn cache() -> std::path::PathBuf {
    yami_px::paths::cache_dir().join("yami/weather.json")
}

/// прошлый ответ с диска (маленький файл: читается при старте)
pub fn cached() -> Weather {
    std::fs::read_to_string(cache()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// градусы без «-0°»
pub fn deg(v: f32) -> String {
    let n = v.round() as i32;
    format!("{n}°")
}

/// есть ответ для нынешних настроек
pub fn ready(st: &crate::app::State) -> Option<&Weather> {
    let w = &st.weather;
    (w.has() && w.key == key(&st.set) && !w.key.is_empty()).then_some(w)
}

/// значок по коду WMO и времени суток
pub fn icon(code: i32, day: bool) -> &'static str {
    match code {
        0 | 1 => {
            if day {
                "sun"
            } else {
                "moon"
            }
        }
        2 => {
            if day {
                "cloudsun"
            } else {
                "cloud"
            }
        }
        45 | 48 => "fog",
        51..=67 | 80..=82 => "rain",
        71..=77 | 85 | 86 => "snow",
        95..=99 => "storm",
        _ => "cloud",
    }
}

/// словами (переводится через PAIRS)
pub fn text(code: i32) -> &'static str {
    match code {
        0 => "ясно",
        1 => "почти ясно",
        2 => "переменная облачность",
        3 => "пасмурно",
        45 | 48 => "туман",
        51..=57 => "морось",
        61..=67 => "дождь",
        71..=77 => "снег",
        80..=82 => "ливень",
        85 | 86 => "снегопад",
        95..=99 => "гроза",
        _ => "облачно",
    }
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if leap { 29 } else { 28 },
        _ => 0,
    }
}

/// день недели (0 — воскресенье) из ГГГГ-ММ-ДД с календарной валидацией
pub fn wday(date: &str) -> Option<usize> {
    let mut it = date.split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    if it.next().is_some() || !(1900..=2200).contains(&y) || !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    Some((crate::widgets::days_from_civil(y, m, d) + 4).rem_euclid(7) as usize)
}

/// подпись дня прогноза: первый — «сегодня», дальше «пн», «вт»…
pub fn day_name(i: usize, d: &Day) -> &'static str {
    if i == 0 {
        return "сегодня";
    }
    wday(&d.date).map(|k| crate::clock::RU_DAY[k]).unwrap_or("?")
}

/// погоды ещё нет: города нет — no_city, ошибка — она, иначе ответ ещё идёт
pub fn status(st: &crate::app::State, no_city: &str) -> String {
    if key(&st.set).is_empty() {
        crate::i18n::tr(no_city).to_string()
    } else if !st.weather.err.is_empty() {
        st.weather.err.clone()
    } else {
        crate::i18n::tr("спрашиваю open-meteo.com…").to_string()
    }
}

/// HTTPS-запрос (только https, таймаут timeout_s, лимит 1 МБ)
fn get_json(url: &str, q: &[(&str, String)], timeout_s: u32) -> Result<serde_json::Value, String> {
    let mut c = crate::proc::curl_get(timeout_s, 1 << 20, url, q);
    let o = crate::proc::owned(c.arg("-f")).output().map_err(|_| crate::tf!("нет curl", "no curl", "curl não encontrado"))?;
    if !o.status.success() {
        return Err(crate::tf!("сервис погоды не ответил", "weather service did not answer", "serviço do tempo não respondeu"));
    }
    serde_json::from_slice(&o.stdout).map_err(|_| crate::tf!("непонятный ответ open-meteo.com", "odd answer from open-meteo.com", "resposta inesperada do open-meteo.com"))
}

/// разбор ответа geocoding-api.open-meteo.com в список городов
pub fn parse_hits_json(v: &serde_json::Value) -> Vec<CityHit> {
    let Some(arr) = v["results"].as_array() else { return vec![] };
    arr.iter()
        .filter_map(|r| {
            let name = r["name"].as_str()?.trim();
            let lat = r["latitude"].as_f64()?;
            let lon = r["longitude"].as_f64()?;
            if name.is_empty() || !lat.is_finite() || !lon.is_finite() {
                return None;
            }
            Some(CityHit {
                name: name.chars().take(40).collect(),
                region: r["admin1"].as_str().unwrap_or("").chars().take(36).collect(),
                country: r["country"].as_str().unwrap_or("").chars().take(36).collect(),
                lat,
                lon,
            })
        })
        .take(5)
        .collect()
}

/// разбор ответа IP-геолокации (ipwho.is или geojs.io)
pub fn parse_geo_json(v: &serde_json::Value) -> Option<CityHit> {
    if v.get("success").and_then(|x| x.as_bool()) == Some(false) {
        return None;
    }
    let lat = v["latitude"].as_f64().or_else(|| v["latitude"].as_str().and_then(|s| s.parse().ok()))?;
    let lon = v["longitude"].as_f64().or_else(|| v["longitude"].as_str().and_then(|s| s.parse().ok()))?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let name = v["city"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or("Local");
    Some(CityHit {
        name: name.trim().chars().take(40).collect(),
        region: v["region"].as_str().unwrap_or("").chars().take(36).collect(),
        country: v["country"].as_str().unwrap_or("").chars().take(36).collect(),
        lat,
        lon,
    })
}

/// поиск городов по запросу (до 5 результатов)
pub fn search_cities(query: &str) -> Result<Vec<CityHit>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(vec![]);
    }
    if let Some((la, lo)) = crate::night::geo(q) {
        return Ok(vec![CityHit { name: format!("{la:.2}, {lo:.2}"), region: String::new(), country: String::new(), lat: la, lon: lo }]);
    }
    // язык интерфейса без страны: «pt-BR» → «pt»
    let lang = crate::i18n::code().split('-').next().unwrap_or("en");
    let v = get_json("https://geocoding-api.open-meteo.com/v1/search", &[("name", q.to_string()), ("count", "5".into()), ("language", lang.into()), ("format", "json".into())], 8)?;
    Ok(parse_hits_json(&v))
}

/// автоопределение города по IP (два независимых HTTPS-провайдера без ключей)
pub fn detect_location() -> Result<CityHit, String> {
    for url in ["https://ipwho.is/", "https://get.geojs.io/v1/ip/geo.json"] {
        if let Ok(v) = get_json(url, &[], 6) {
            if let Some(hit) = parse_geo_json(&v) {
                return Ok(hit);
            }
        }
    }
    Err(crate::tf!("не удалось определить город по IP", "could not detect location by IP", "não foi possível detectar a cidade pelo IP"))
}

/// город → координаты и имя места
fn locate(city: &str) -> Result<(f64, f64, String), String> {
    if let Some((name, la, lo)) = parse_city_spec(city) {
        return Ok((la, lo, name));
    }
    if let Some((la, lo)) = crate::night::geo(city) {
        return Ok((la, lo, format!("{la:.2}, {lo:.2}")));
    }
    let hits = search_cities(city)?;
    let Some(first) = hits.into_iter().next() else {
        return Err(crate::tf!("город не найден: {}", "city not found: {}", "cidade não encontrada: {}", city));
    };
    Ok((first.lat, first.lon, first.name))
}

/// разобрать JSON ответа Open-Meteo /v1/forecast (чистая функция для unit-тестов)
pub fn parse_forecast_json(v: &serde_json::Value, key: &str, place: String, lat: f64, lon: f64, now_unix: u64) -> Result<Weather, String> {
    let c = &v["current"];
    let f = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0) as f32;
    let Some(temp) = c["temperature_2m"].as_f64() else {
        return Err(crate::tf!("непонятный ответ open-meteo.com", "odd answer from open-meteo.com", "resposta inesperada do open-meteo.com"));
    };
    let cur_time = c["time"].as_str().unwrap_or("");
    let d = &v["daily"];
    let days: Vec<Day> = (0..5)
        .filter_map(|i| {
            let date = d["time"].get(i)?.as_str()?.to_string();
            let code = d["weather_code"].get(i)?.as_i64()? as i32;
            let hi = f(&d["temperature_2m_max"][i]);
            let lo = f(&d["temperature_2m_min"][i]);
            let precip = d["precipitation_probability_max"].get(i).and_then(|x| x.as_u64()).unwrap_or(0).min(100) as u8;
            Some(Day { date, code, hi, lo, precip })
        })
        .collect();

    // почасовой прогноз: следующие 6 слотов с шагом 3 часа после текущего локального часа
    let mut hours = Vec::new();
    let hr = &v["hourly"];
    if let Some(times) = hr["time"].as_array() {
        let start = if !cur_time.is_empty() {
            times.iter().position(|t| t.as_str().is_some_and(|s| s >= cur_time)).unwrap_or(0)
        } else {
            0
        };
        for step in 1..=6 {
            let idx = start + step * 3;
            let Some(ts) = times.get(idx).and_then(|x| x.as_str()) else { break };
            let label = ts.split('T').nth(1).unwrap_or(ts).chars().take(5).collect();
            let temp_h = hr["temperature_2m"].get(idx).and_then(|x| x.as_f64()).unwrap_or(temp) as f32;
            let code_h = hr["weather_code"].get(idx).and_then(|x| x.as_i64()).unwrap_or(3) as i32;
            let day_h = hr["is_day"].get(idx).and_then(|x| x.as_i64()).unwrap_or(1) == 1;
            let precip_h = hr["precipitation_probability"].get(idx).and_then(|x| x.as_u64()).unwrap_or(0).min(100) as u8;
            hours.push(Hour { label, code: code_h, day: day_h, temp: temp_h, precip: precip_h });
        }
    }

    let precip = c["precipitation_probability"]
        .as_u64()
        .or_else(|| hours.first().map(|h| h.precip as u64))
        .unwrap_or(0)
        .min(100) as u8;

    Ok(Weather {
        key: key.to_string(),
        place,
        lat,
        lon,
        temp: temp as f32,
        feels: f(&c["apparent_temperature"]),
        hum: f(&c["relative_humidity_2m"]),
        wind: f(&c["wind_speed_10m"]),
        pressure: f(&c["surface_pressure"]),
        precip,
        code: c["weather_code"].as_i64().unwrap_or(3) as i32,
        day: c["is_day"].as_i64().unwrap_or(1) == 1,
        hours,
        days,
        at: now_unix,
        err: String::new(),
    })
}

/// прогноз на месте: сейчас, почасовой и пять дней
fn forecast(old: &Weather, key: &str, city: &str, fahrenheit: bool) -> Result<Weather, String> {
    let (lat, lon, place) = if old.key == key && old.has() {
        (old.lat, old.lon, old.place.clone())
    } else {
        locate(city)?
    };
    let mut q = vec![
        ("latitude", format!("{lat:.4}")),
        ("longitude", format!("{lon:.4}")),
        ("current", "temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,is_day,wind_speed_10m,surface_pressure".into()),
        ("hourly", "temperature_2m,weather_code,is_day,precipitation_probability".into()),
        ("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max".into()),
        ("timezone", "auto".into()),
        ("forecast_days", "5".into()),
    ];
    if fahrenheit {
        q.push(("temperature_unit", "fahrenheit".into()));
        q.push(("wind_speed_unit", "mph".into()));
    }
    let v = get_json("https://api.open-meteo.com/v1/forecast", &q, 10)?;
    parse_forecast_json(&v, key, place, lat, lon, crate::clock::unix_now())
}

impl App {
    /// погода нужна: модуль в баре, виджет на столе или открыта всплывашка погоды
    /// (город не выбран — запросов нет)
    pub fn weather_wanted(&self) -> bool {
        let s = &self.st.set;
        s.on_bar("weather") || s.widgets.iter().any(|w| w.on && w.kind == "weather") || self.st.popup_is("weather")
    }

    /// из tick: пора спросить — одна нить на запрос
    pub fn weather_tick(&mut self) {
        if self.st.weather_busy || !self.weather_wanted() {
            return;
        }
        let key = key(&self.st.set);
        if key.is_empty() {
            return;
        }
        let w = &self.st.weather;
        let same = w.key == key;
        let age = crate::clock::unix_now().saturating_sub(w.at);
        if same && w.has() && age < EVERY && w.err.is_empty() {
            return;
        }
        let wait = if w.err.is_empty() { EVERY } else { RETRY };
        if same && self.st.weather_try.is_some_and(|t| t.elapsed().as_secs() < wait) {
            return;
        }
        self.weather_fetch(false);
    }

    /// запустить немедленный запрос прогноза (force=true — ручное обновление кнопкой)
    pub fn weather_fetch(&mut self, force: bool) {
        let key = key(&self.st.set);
        if key.is_empty() {
            return;
        }
        if self.st.weather_busy && !force {
            return;
        }
        self.st.weather_ui.gen += 1;
        let gen = self.st.weather_ui.gen;
        self.st.weather_busy = true;
        self.st.weather_try = Some(std::time::Instant::now());
        let (old, city, fahr, tx) = (
            self.st.weather.clone(),
            self.st.set.weather_city.trim().to_string(),
            self.st.set.weather_units == "f",
            self.tx.clone(),
        );
        std::thread::spawn(move || {
            let w = match forecast(&old, &key, &city, fahr) {
                Ok(w) => {
                    if let Ok(t) = serde_json::to_string(&w) {
                        let p = cache();
                        let _ = crate::config::write_atomic(&p, &t);
                    }
                    w
                }
                Err(e) => Weather { err: e, key: key.clone(), ..if old.key == key { old } else { Weather::default() } },
            };
            let _ = tx.send(Msg::Weather(gen, w));
        });
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Modal));
    }

    pub fn weather_got(&mut self, gen: u64, w: Weather) {
        if gen != self.st.weather_ui.gen {
            return;
        }
        self.st.weather_busy = false;
        if w.key == key(&self.st.set) {
            self.st.weather = w;
        }
        self.resize_popup();
        self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Popup | SKind::Widget(_) | SKind::Modal));
    }

    /// город или единицы сменились: старое не показывать, спросить сразу
    pub fn weather_reset(&mut self) {
        if self.st.weather.key != key(&self.st.set) {
            self.st.weather = Weather::default();
            self.st.weather_try = None;
            self.st.weather_busy = false;
        }
        self.weather_fetch(true);
        self.dirty_where(|k| matches!(k, SKind::Bar | SKind::Popup | SKind::Widget(_) | SKind::Modal));
    }

    /// живой поиск городов по строке из weather_field
    pub fn weather_search(&mut self) {
        let q = self.st.weather_field.text.trim().to_string();
        if q.is_empty() {
            self.st.weather_ui.hits.clear();
            self.st.weather_ui.search_err.clear();
            return;
        }
        self.st.weather_ui.search_gen += 1;
        let gen = self.st.weather_ui.search_gen;
        self.st.weather_ui.searching = true;
        self.st.weather_ui.search_err.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = search_cities(&q);
            let _ = tx.send(Msg::WeatherHits(gen, res));
        });
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Modal));
    }

    pub fn weather_hits_got(&mut self, gen: u64, res: Result<Vec<CityHit>, String>) {
        if gen != self.st.weather_ui.search_gen {
            return;
        }
        self.st.weather_ui.searching = false;
        match res {
            Ok(h) if h.is_empty() => {
                self.st.weather_ui.hits.clear();
                self.st.weather_ui.search_err = crate::i18n::tr("город не найден").to_string();
            }
            Ok(h) => {
                self.st.weather_ui.hits = h;
                self.st.weather_ui.search_err.clear();
            }
            Err(e) => {
                self.st.weather_ui.hits.clear();
                self.st.weather_ui.search_err = e;
            }
        }
        self.resize_popup();
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Modal));
    }

    /// выбрать город из найденного списка
    pub fn weather_pick_hit(&mut self, idx: usize) {
        let Some(hit) = self.st.weather_ui.hits.get(idx).cloned() else { return };
        self.st.set.weather_city = hit.spec();
        self.st.weather_field.set(&hit.name);
        self.st.weather_ui.hits.clear();
        self.st.weather_ui.search_err.clear();
        self.st.weather_ui.picker = false;
        self.st.field_focus = None;
        self.settings_changed();
        self.weather_reset();
    }

    /// автоопределение города по IP (1 клик)
    pub fn weather_auto_locate(&mut self) {
        if self.st.weather_ui.locating {
            return;
        }
        self.st.weather_ui.locating = true;
        self.st.weather_ui.search_err.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::WeatherGeo(detect_location()));
        });
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Modal));
    }

    pub fn weather_geo_got(&mut self, res: Result<CityHit, String>) {
        self.st.weather_ui.locating = false;
        match res {
            Ok(hit) => {
                self.st.set.weather_city = hit.spec();
                self.st.weather_field.set(&hit.name);
                self.st.weather_ui.hits.clear();
                self.st.weather_ui.search_err.clear();
                self.st.weather_ui.picker = false;
                self.st.field_focus = None;
                self.settings_changed();
                self.weather_reset();
            }
            Err(e) => {
                self.st.weather_ui.search_err = e;
            }
        }
        self.resize_popup();
        self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Modal));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_calendar_validation_and_codes() {
        assert_eq!(wday("2026-11-06"), Some(5));
        assert_eq!(wday("2000-01-01"), Some(6));
        assert_eq!(wday("2024-02-29"), Some(4)); // високосный год
        assert_eq!(wday("2025-02-29"), None);    // не високосный
        assert_eq!(wday("2026-04-31"), None);    // 30 дней в апреле
        assert_eq!(wday("bad"), None);
        assert_eq!(icon(0, false), "moon");
        assert_eq!(icon(2, true), "cloudsun");
        assert_eq!(icon(2, false), "cloud");
        assert_eq!(icon(63, true), "rain");
        assert_eq!(icon(95, true), "storm");
        assert_eq!(text(75), "снег");
        assert_eq!(deg(-0.2), "0°");
    }

    #[test]
    fn city_spec_and_json_parsers() {
        assert_eq!(parse_city_spec("Москва @ 55.755, 37.617"), Some(("Москва".into(), 55.755, 37.617))); // i18n-ok
        assert_eq!(display_city("Москва @ 55.755, 37.617"), "Москва"); // i18n-ok
        assert_eq!(display_city("Berlin"), "Berlin");

        let hits_v = serde_json::json!({
            "results": [
                {"name": "Moscow", "admin1": "Moscow", "country": "Russia", "latitude": 55.75, "longitude": 37.61},
                {"name": "", "latitude": 1.0, "longitude": 2.0}
            ]
        });
        let hits = parse_hits_json(&hits_v);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].sub(), "Moscow, Russia");

        let geo_v = serde_json::json!({"success": true, "city": "Berlin", "region": "Berlin", "country": "Germany", "latitude": 52.52, "longitude": 13.41});
        let g = parse_geo_json(&geo_v).expect("geo");
        assert_eq!(g.name, "Berlin");

        let fc_v = serde_json::json!({
            "current": {
                "time": "2026-12-21T12:00",
                "temperature_2m": -3.4,
                "apparent_temperature": -7.1,
                "relative_humidity_2m": 82.0,
                "wind_speed_10m": 14.0,
                "surface_pressure": 1012.5,
                "weather_code": 71,
                "is_day": 1
            },
            "hourly": {
                "time": ["2026-12-21T12:00","2026-12-21T13:00","2026-12-21T14:00","2026-12-21T15:00","2026-12-21T16:00","2026-12-21T17:00","2026-12-21T18:00"],
                "temperature_2m": [-3.4, -3.0, -2.5, -2.0, -3.0, -4.0, -5.0],
                "weather_code": [71, 71, 3, 3, 2, 1, 0],
                "is_day": [1, 1, 1, 1, 0, 0, 0],
                "precipitation_probability": [60, 50, 30, 20, 10, 5, 0]
            },
            "daily": {
                "time": ["2026-12-21", "2026-12-22"],
                "weather_code": [71, 0],
                "temperature_2m_max": [-1.0, 2.0],
                "temperature_2m_min": [-6.0, -4.0],
                "precipitation_probability_max": [70, 10]
            }
        });
        let w = parse_forecast_json(&fc_v, "Moscow\tc", "Москва".into(), 55.75, 37.61, 1_700_000_000).expect("forecast"); // i18n-ok
        assert!(w.has());
        assert_eq!(w.days.len(), 2);
        assert_eq!(w.days[0].precip, 70);
        assert_eq!(w.hours.len(), 2);
        assert_eq!(w.hours[0].label, "15:00");
        assert!(!w.hours[1].day);
    }

    /// живой запрос: `cargo test -p yami-shell weather -- --ignored`
    #[test]
    #[ignore]
    fn open_meteo_live() {
        let w = forecast(&Weather::default(), "Berlin\tc", "Berlin", false).expect("open-meteo");
        assert!(w.has() && w.days.len() == 5 && (w.place.contains("Berlin") || w.place.contains("Берлин"))); // i18n-ok
    }
}
