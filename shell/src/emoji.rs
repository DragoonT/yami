// Пиксельный выбор эмодзи: быстрый поиск по русским и английским словам,
// категории Unicode (Ctrl+Tab), ряд недавних (~/.local/state/yami/emoji-recent),
// вставка в буфер обмена (wl-copy) и при наличии wtype — прямо под курсор.
// Открывается по Mod+Period, `yami msg emoji` или кнопкой в шапке лаунчера.

use crate::app::{App, SKind, State};
use crate::font::{self, PX};
use crate::gfx::{BoxStyle, R};
use crate::ui::{Act, Cur, Field, Tone, Ui};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const SIZE: (i32, i32) = (640, 440);
const COLS: usize = 8;
const CELL: i32 = 64;
const ROW_H: i32 = 46;

pub const CATS: &[(&str, &str)] = &[
    ("all", "все"),
    ("smile", "смайлы"),
    ("hand", "жесты"),
    ("nature", "природа"),
    ("food", "еда"),
    ("act", "дела"),
    ("obj", "вещи"),
    ("sym", "знаки"),
];

pub struct Entry {
    pub ch: &'static str,
    pub cat: &'static str,
    pub ru: &'static str,
    pub en: &'static str,
}

const fn e(ch: &'static str, cat: &'static str, ru: &'static str, en: &'static str) -> Entry {
    Entry { ch, cat, ru, en }
}

pub const ALL: &[Entry] = &[
    // смайлы
    e("😀", "smile", "улыбка радость смех", "grinning smile happy"), // i18n-ok
    e("😁", "smile", "ухмылка улыбка зубы", "beaming grin"), // i18n-ok
    e("😂", "smile", "смех слёзы ржач лол", "joy laugh tears lol"), // i18n-ok
    e("🤣", "smile", "катаюсь со смеху рофл", "rofl laugh"), // i18n-ok
    e("😊", "smile", "улыбка мило тепло", "blush smile cute"), // i18n-ok
    e("😍", "smile", "влюблён сердечки глаза", "heart eyes love"), // i18n-ok
    e("🥰", "smile", "любовь нежность", "smiling hearts love"), // i18n-ok
    e("😘", "smile", "поцелуй чмок", "kiss love"), // i18n-ok
    e("😎", "smile", "крутой очки стиль", "cool sunglasses"), // i18n-ok
    e("🤩", "smile", "звёзды восторг вау", "star struck wow"), // i18n-ok
    e("🥳", "smile", "праздник вечеринка торт", "party celebrate"), // i18n-ok
    e("😏", "smile", "ухмылка хитрый", "smirk"), // i18n-ok
    e("🤔", "smile", "думаю вопрос мысль", "thinking hmm"), // i18n-ok
    e("🤨", "smile", "бровь сомнение", "raised eyebrow sus"), // i18n-ok
    e("😐", "smile", "покерфейс нейтрально", "neutral face"), // i18n-ok
    e("🙄", "smile", "закатил глаза", "eye roll"), // i18n-ok
    e("😮", "smile", "удивление оу", "open mouth surprised"), // i18n-ok
    e("😱", "smile", "шок ужас крик", "scream shock"), // i18n-ok
    e("😳", "smile", "смущение краснею", "flushed shy"), // i18n-ok
    e("🥺", "smile", "пожалуйста глазки мило", "pleading puppy"), // i18n-ok
    e("😢", "smile", "грусть слеза плачу", "cry sad tear"), // i18n-ok
    e("😭", "smile", "рыдаю плач слёзы", "sob crying loud"), // i18n-ok
    e("😤", "smile", "фыркаю злость пар", "triumph huff"), // i18n-ok
    e("😡", "smile", "злость гнев красный", "angry rage mad"), // i18n-ok
    e("🤬", "smile", "мат ругань ярость", "cursing swear"), // i18n-ok
    e("🤯", "smile", "взрыв мозга шок", "mind blown"), // i18n-ok
    e("😴", "smile", "сон сплю устал", "sleeping zzz"), // i18n-ok
    e("🥱", "smile", "зеваю скучно спать", "yawn tired"), // i18n-ok
    e("🤒", "smile", "болею температура", "sick fever"), // i18n-ok
    e("🤡", "smile", "клоун цирк", "clown"), // i18n-ok
    e("👻", "smile", "призрак хэллоуин", "ghost spooky"), // i18n-ok
    e("💀", "smile", "череп смерть мёртв", "skull dead"), // i18n-ok
    e("😈", "smile", "чёрт дьявол хитрый", "smiling imp devil"), // i18n-ok
    e("🤖", "smile", "робот бот ии", "robot bot ai"), // i18n-ok
    e("👾", "smile", "пиксель пришелец игра", "alien monster pixel"), // i18n-ok
    e("🐱", "smile", "кот котик мяу", "cat kitty meow"), // i18n-ok
    // жесты
    e("👍", "hand", "лайк класс да ок", "thumbs up ok like"), // i18n-ok
    e("👎", "hand", "дизлайк нет плохо", "thumbs down no"), // i18n-ok
    e("👌", "hand", "ок хорошо идеально", "ok hand perfect"), // i18n-ok
    e("✌️", "hand", "мир победа два", "peace victory"), // i18n-ok
    e("🤞", "hand", "удача скрестил пальцы", "crossed fingers luck"), // i18n-ok
    e("🤟", "hand", "рок любовь жест", "love you gesture"), // i18n-ok
    e("🤘", "hand", "рок метал коза", "rock on metal"), // i18n-ok
    e("👏", "hand", "аплодисменты браво хлоп", "clap applause bravo"), // i18n-ok
    e("🙌", "hand", "ура руки вверх", "raising hands hooray"), // i18n-ok
    e("🙏", "hand", "спасибо пожалуйста мольба", "pray thanks please"), // i18n-ok
    e("🤝", "hand", "рукопожатие сделка", "handshake deal"), // i18n-ok
    e("👋", "hand", "привет пока машу", "wave hello bye"), // i18n-ok
    e("💪", "hand", "сила мышцы мощь", "muscle strong flex"), // i18n-ok
    e("🫡", "hand", "салют честь да сэр", "salute respect"), // i18n-ok
    e("🫶", "hand", "сердце руками любовь", "heart hands love"), // i18n-ok
    e("👀", "hand", "глаза смотрю взгляд", "eyes looking"), // i18n-ok
    e("🧠", "hand", "мозг ум идея", "brain smart"), // i18n-ok
    e("🫵", "hand", "ты палец вперёд", "pointing at you"), // i18n-ok
    // природа
    e("🔥", "nature", "огонь пожар топ круто", "fire lit hot"), // i18n-ok
    e("✨", "nature", "искры магия блеск", "sparkles magic shine"), // i18n-ok
    e("⭐", "nature", "звезда избранное", "star favorite"), // i18n-ok
    e("🌟", "nature", "сияющая звезда", "glowing star"), // i18n-ok
    e("⚡", "nature", "молния быстро ток", "zap lightning fast"), // i18n-ok
    e("💥", "nature", "взрыв бум бабах", "boom explosion"), // i18n-ok
    e("🌈", "nature", "радуга цвет", "rainbow"), // i18n-ok
    e("☀️", "nature", "солнце свет тепло", "sun sunny bright"), // i18n-ok
    e("🌙", "nature", "луна ночь темно", "moon night"), // i18n-ok
    e("❄️", "nature", "снег зима лёд холод", "snowflake winter ice"), // i18n-ok
    e("💧", "nature", "капля вода слеза", "droplet water"), // i18n-ok
    e("🌊", "nature", "волна море океан", "wave ocean sea"), // i18n-ok
    e("🌸", "nature", "сакура цветок весна", "cherry blossom sakura"), // i18n-ok
    e("🌹", "nature", "роза цветок любовь", "rose flower"), // i18n-ok
    e("🍀", "nature", "клевер удача лист", "clover luck"), // i18n-ok
    e("🌲", "nature", "ёлка лес дерево", "evergreen tree"), // i18n-ok
    e("🐶", "nature", "собака пёс гав", "dog puppy"), // i18n-ok
    e("🦊", "nature", "лиса хитрый", "fox"), // i18n-ok
    e("🐧", "nature", "пингвин линукс тукс", "penguin linux tux"), // i18n-ok
    e("🦀", "nature", "краб раст rust", "crab rust ferris"), // i18n-ok
    e("🦋", "nature", "бабочка", "butterfly"), // i18n-ok
    e("🐉", "nature", "дракон", "dragon"), // i18n-ok
    // еда
    e("☕", "food", "кофе чай кружка утро", "coffee tea mug"), // i18n-ok
    e("🍵", "food", "зелёный чай матча", "tea matcha"), // i18n-ok
    e("🍺", "food", "пиво кружка бар", "beer drink"), // i18n-ok
    e("🍕", "food", "пицца еда", "pizza"), // i18n-ok
    e("🍔", "food", "бургер фастфуд", "burger"), // i18n-ok
    e("🍜", "food", "рамен лапша суп", "ramen noodles"), // i18n-ok
    e("🍣", "food", "суши роллы", "sushi"), // i18n-ok
    e("🍰", "food", "торт пирожное сладкое", "cake dessert"), // i18n-ok
    e("🍩", "food", "пончик сладкое", "donut"), // i18n-ok
    e("🍓", "food", "клубника ягода", "strawberry"), // i18n-ok
    e("🍒", "food", "вишня ягода", "cherries"), // i18n-ok
    e("🍉", "food", "арбуз лето", "watermelon"), // i18n-ok
    // дела / активность
    e("🎮", "act", "геймпад игра джойстик", "video game controller"), // i18n-ok
    e("🕹️", "act", "джойстик аркада ретро", "joystick arcade retro"), // i18n-ok
    e("🎧", "act", "наушники музыка звук", "headphones music audio"), // i18n-ok
    e("🎵", "act", "нота музыка песня", "musical note song"), // i18n-ok
    e("🎬", "act", "кино видео фильм", "clapper video movie"), // i18n-ok
    e("🎨", "act", "палитра рисовать арт", "palette art paint"), // i18n-ok
    e("🏆", "act", "кубок победа трофей", "trophy winner"), // i18n-ok
    e("🎯", "act", "мишень цель точно", "bullseye target"), // i18n-ok
    e("🚀", "act", "ракета запуск релиз", "rocket launch ship"), // i18n-ok
    e("🎉", "act", "хлопушка праздник ура", "tada party"), // i18n-ok
    // вещи / техника
    e("💻", "obj", "ноутбук компьютер код", "laptop computer code"), // i18n-ok
    e("🖥️", "obj", "монитор экран пк", "desktop monitor pc"), // i18n-ok
    e("⌨️", "obj", "клавиатура клавиши", "keyboard"), // i18n-ok
    e("🖱️", "obj", "мышь курсор", "mouse"), // i18n-ok
    e("📱", "obj", "телефон смартфон", "phone mobile"), // i18n-ok
    e("📷", "obj", "камера фото снимок", "camera photo shot"), // i18n-ok
    e("🔒", "obj", "замок блокировка защита", "lock security"), // i18n-ok
    e("🔑", "obj", "ключ пароль доступ", "key password"), // i18n-ok
    e("⚙️", "obj", "шестерёнка настройки", "gear settings"), // i18n-ok
    e("🛠️", "obj", "инструменты ремонт билд", "tools wrench build"), // i18n-ok
    e("📦", "obj", "коробка пакет релиз", "package box release"), // i18n-ok
    e("📁", "obj", "папка файлы каталог", "folder files"), // i18n-ok
    e("📄", "obj", "файл документ конфиг", "page document config"), // i18n-ok
    e("📝", "obj", "заметка текст правка", "memo note edit"), // i18n-ok
    e("🔍", "obj", "поиск лупа найти", "search magnifying glass"), // i18n-ok
    e("💡", "obj", "лампочка идея свет", "bulb idea light"), // i18n-ok
    e("🔔", "obj", "колокольчик уведомление", "bell notification"), // i18n-ok
    e("⏰", "obj", "будильник таймер время", "alarm clock timer"), // i18n-ok
    e("🗑️", "obj", "корзина удалить мусор", "trash delete"), // i18n-ok
    e("📌", "obj", "кнопка закрепить пин", "pushpin pin"), // i18n-ok
    e("🧪", "obj", "колба тест эксперимент", "test tube experiment"), // i18n-ok
    e("🐛", "obj", "баг жук ошибка", "bug error"), // i18n-ok
    // знаки
    e("❤️", "sym", "сердце любовь красное", "red heart love"), // i18n-ok
    e("🖤", "sym", "чёрное сердце тьма", "black heart dark"), // i18n-ok
    e("💜", "sym", "фиолетовое сердце", "purple heart"), // i18n-ok
    e("💙", "sym", "синее сердце", "blue heart"), // i18n-ok
    e("💚", "sym", "зелёное сердце", "green heart"), // i18n-ok
    e("💔", "sym", "разбитое сердце", "broken heart"), // i18n-ok
    e("✅", "sym", "галочка готово ок", "check mark done"), // i18n-ok
    e("❌", "sym", "крестик ошибка отмена", "cross mark cancel"), // i18n-ok
    e("⚠️", "sym", "внимание предупреждение", "warning alert"), // i18n-ok
    e("❗", "sym", "восклицание важно", "exclamation important"), // i18n-ok
    e("❓", "sym", "вопрос помощь", "question help"), // i18n-ok
    e("➕", "sym", "плюс добавить", "plus add"), // i18n-ok
    e("➖", "sym", "минус убрать", "minus remove"), // i18n-ok
    e("➡️", "sym", "стрелка вправо дальше", "right arrow next"), // i18n-ok
    e("⬅️", "sym", "стрелка влево назад", "left arrow back"), // i18n-ok
    e("🔄", "sym", "обновить повтор", "arrows refresh reload"), // i18n-ok
    e("💯", "sym", "сто процентов идеал", "hundred perfect"), // i18n-ok
    e("🆕", "sym", "новое релиз", "new"), // i18n-ok
    e("✨", "sym", "звёздочки блеск", "sparkle"), // i18n-ok
];

#[derive(Default)]
pub struct Emoji {
    pub field: Field,
    pub cat: usize,
    pub cur: usize,
    pub scroll: usize,
    pub recent: Vec<String>,
    /// индексы в ALL, отфильтрованные по категории и запросу
    pub shown: Vec<usize>,
}

fn recent_path() -> PathBuf {
    crate::config::state_dir().join("emoji-recent")
}

impl Emoji {
    pub fn open(&mut self) {
        self.field.clear();
        self.cat = 0;
        self.cur = 0;
        self.scroll = 0;
        self.load_recent();
        self.refresh();
    }

    pub fn load_recent(&mut self) {
        let Ok(t) = std::fs::read_to_string(recent_path()) else { return };
        self.recent = t.lines().map(str::trim).filter(|s| !s.is_empty()).take(COLS).map(String::from).collect();
    }

    fn push_recent(&mut self, ch: &str) {
        self.recent.retain(|s| s != ch);
        self.recent.insert(0, ch.to_string());
        self.recent.truncate(COLS);
        let body = self.recent.join("\n") + "\n";
        let _ = crate::config::write_atomic(&recent_path(), &body);
    }

    pub fn refresh(&mut self) {
        let q = self.field.text.trim().to_lowercase();
        let cat = CATS.get(self.cat).map(|c| c.0).unwrap_or("all");
        self.shown = ALL
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let cat_ok = cat == "all" || e.cat == cat;
                let q_ok = q.is_empty() || e.ch == q || e.ru.contains(&q) || e.en.contains(&q);
                cat_ok && q_ok
            })
            .map(|(i, _)| i)
            .collect();
        self.cur = self.cur.min(self.shown.len().saturating_sub(1));
        self.keep_visible();
    }

    /// сколько рядов сетки реально помещается на экране (синхронно с draw())
    fn rows_vis(&self) -> usize {
        let fr_h = SIZE.1 - 8;
        let has_recent = !self.recent.is_empty() && self.field.text.trim().is_empty();
        // шапка (31) + отступ (10) + поиск (38) + категории (28) + [ряд недавних (5+36+6)]
        let y = 31 + 10 + 38 + 28 + if has_recent { 47 } else { 0 };
        let grid_h = fr_h - y - 34;
        (grid_h / ROW_H).max(1) as usize
    }

    pub fn keep_visible(&mut self) {
        let rows_vis = self.rows_vis();
        let row = self.cur / COLS;
        if row < self.scroll {
            self.scroll = row;
        } else if row >= self.scroll + rows_vis {
            self.scroll = row + 1 - rows_vis;
        }
    }
}

pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32) {
    let t = ui.t;
    let em = &st.emoji;
    let fr = R::new(0, 0, w - 8, h - 8);
    ui.frame(fr, true);
    let head = R::new(1, 1, fr.w - 2, 30);
    ui.header(head, "emoji", "эмодзи", &em.shown.len().to_string());
    ui.ghost(R::new(fr.right() - 28, 5, 24, 22), "close", Act::CloseModal);

    let x0 = 14;
    let iw = fr.w - 28;
    let mut y = head.bottom() + 10;
    // поиск
    ui.field(R::new(x0, y, iw, 30), &em.field, "поиск эмодзи… Enter — скопировать", true, false, Act::Block);
    y += 38;

    // ряд категорий: ширина по тексту + равномерный запас, чтобы не резать подписи на любом языке
    let gap = 4;
    let raw: Vec<i32> = CATS.iter().map(|(_, l)| ui.w(PX, l) + 14).collect();
    let sum: i32 = raw.iter().sum::<i32>() + (CATS.len() as i32 - 1) * gap;
    let extra = ((iw - sum).max(0)) / CATS.len() as i32;
    let mut cx = x0;
    for (i, (_, label)) in CATS.iter().enumerate() {
        let w_i = if i + 1 == CATS.len() { (x0 + iw - cx).max(raw[i]) } else { raw[i] + extra };
        let r = R::new(cx, y, w_i, 22);
        ui.button(r, label, "", Tone::Ghost, em.cat == i, true, Act::EmojiCat(i));
        cx += w_i + gap;
    }
    y += 28;

    // ряд недавних (если есть и поиск пустой)
    if !em.recent.is_empty() && em.field.text.trim().is_empty() {
        ui.cv.fill(R::new(x0, y, iw, 1), t.border.alpha(0.5));
        y += 5;
        let rw = (iw / COLS as i32).min(CELL);
        for (i, ch) in em.recent.iter().enumerate() {
            let r = R::new(x0 + i as i32 * rw, y, rw - 4, 32);
            let hov = ui.hover(r);
            if hov {
                ui.cv.pxbox(r, &BoxStyle::new(t.surface_hi, t.red));
            }
            ui.cv.text_center(ui.f, font::px(22), r, ch, t.text_hi);
            ui.zone(r, Act::EmojiPick(ch.clone()), Cur::Pointer);
        }
        y += 36;
        ui.cv.fill(R::new(x0, y, iw, 1), t.border.alpha(0.5));
        y += 6;
    }

    // сетка эмодзи
    let grid_h = fr.bottom() - y - 34;
    let grid = R::new(x0, y, iw, grid_h);
    let cell_w = iw / COLS as i32;
    let cell_h = ROW_H;
    let rows_fit = (grid_h / cell_h).max(1) as usize;
    let mut hover_entry: Option<&Entry> = None;
    ui.cv.push_clip(grid);
    for (vis_row, row_idx) in (em.scroll..em.scroll + rows_fit).enumerate() {
        for col in 0..COLS {
            let idx = row_idx * COLS + col;
            let Some(&entry_idx) = em.shown.get(idx) else { continue };
            let ent = &ALL[entry_idx];
            let r = R::new(x0 + col as i32 * cell_w + 2, y + vis_row as i32 * cell_h + 2, cell_w - 4, cell_h - 4);
            let sel = idx == em.cur;
            let hov = ui.hover(r);
            if hov {
                hover_entry = Some(ent);
            }
            if sel || hov {
                ui.cv.pxbox(r, &BoxStyle::new(if sel { t.selection } else { t.surface_hi }, if sel { t.red } else { t.border }).bevel(sel));
            }
            ui.cv.text_center(ui.f, font::px(24), r, ent.ch, t.text_hi);
            ui.zone(r, Act::EmojiPick(ent.ch.to_string()), Cur::Pointer);
        }
    }
    if em.shown.is_empty() {
        ui.text_center(PX, grid, "ничего не нашлось", t.text_faint);
    }
    ui.cv.pop_clip();

    // строка подсказки внизу: имя выбранного эмодзи + хоткеи
    let fy = fr.bottom() - 28;
    ui.cv.fill(R::new(1, fy, fr.w - 2, 1), t.border.alpha(0.6));
    let shown_ent = hover_entry.or_else(|| em.shown.get(em.cur).map(|&i| &ALL[i]));
    if let Some(ent) = shown_ent {
        let name = if yami_px::i18n::code() == "ru" { ent.ru } else { ent.en };
        ui.cv.text_in(ui.f, PX, R::new(x0, fy + 4, iw - 170, 22), &format!("{}  {name}", ent.ch), t.text_dim);
    }
    ui.text_right(PX, R::new(x0, fy + 4, iw, 22), "Ctrl+Tab — категории", t.text_faint);
}

fn copy_emoji(ch: String) {
    std::thread::spawn(move || {
        if let Ok(mut c) = Command::new("wl-copy").arg("--type").arg("text/plain;charset=utf-8").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            if let Some(mut i) = c.stdin.take() {
                let _ = i.write_all(ch.as_bytes());
            }
            let _ = c.wait();
        }
    });
}

impl App {
    pub fn emoji_pick(&mut self, ch: String) {
        self.st.emoji.push_recent(&ch);
        copy_emoji(ch.clone());
        self.close_modal();
        self.toast_note(&crate::tf!("скопировано", "copied", "copiado"), &ch);
    }

    pub fn emoji_key(&mut self, e: &KeyEvent) {
        let n = self.st.emoji.shown.len();
        match e.keysym {
            Keysym::Escape => self.close_modal(),
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(&idx) = self.st.emoji.shown.get(self.st.emoji.cur) {
                    self.emoji_pick(ALL[idx].ch.to_string());
                    return;
                }
            }
            Keysym::Right => {
                if n > 0 {
                    self.st.emoji.cur = (self.st.emoji.cur + 1).min(n - 1);
                }
            }
            Keysym::Left => self.st.emoji.cur = self.st.emoji.cur.saturating_sub(1),
            Keysym::Down => {
                if n > 0 {
                    self.st.emoji.cur = (self.st.emoji.cur + COLS).min(n - 1);
                }
            }
            Keysym::Up => self.st.emoji.cur = self.st.emoji.cur.saturating_sub(COLS),
            Keysym::Tab | Keysym::ISO_Left_Tab if self.mods.ctrl => {
                let back = e.keysym == Keysym::ISO_Left_Tab || self.mods.shift;
                let k = CATS.len();
                self.st.emoji.cat = if back { (self.st.emoji.cat + k - 1) % k } else { (self.st.emoji.cat + 1) % k };
                self.st.emoji.cur = 0;
                self.st.emoji.scroll = 0;
                self.st.emoji.refresh();
            }
            _ => {
                let mods = self.mods;
                if App::edit_field(&mut self.st.emoji.field, e, &mods) {
                    self.st.emoji.cur = 0;
                    self.st.emoji.scroll = 0;
                    self.st.emoji.refresh();
                }
            }
        }
        self.st.emoji.keep_visible();
        self.dirty(&SKind::Modal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_search_matches_ru_and_en() {
        let mut em = Emoji::default();
        em.field.text = "пингвин".into(); // i18n-ok
        em.refresh();
        assert!(em.shown.iter().any(|&i| ALL[i].ch == "🐧"));
        em.field.text = "rocket".into();
        em.refresh();
        assert!(em.shown.iter().any(|&i| ALL[i].ch == "🚀"));
    }
}
