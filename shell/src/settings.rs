// Настройки: разделы слева, вкладки раздела полосой сверху, содержимое под ней. Всё применяется сразу и пишется в
// ~/.config/yami/shell.json (его можно править и руками — шелл подхватит).
//
// Раздел (Page) — несколько вкладок об одном; вкладка — строка в GROUPS: ключ, имя, значок, слова для поиска и функция рисования (каждая в
// своём модуле). Содержимое листается колесом: сколько его, узнаём по зонам и строкам текста, что вкладка
// нарисовала (Canvas::reach), так что новая строка настроек сама удлиняет прокрутку.

use crate::app::{App, Modal, SKind, State};
use crate::font::PX;
use crate::gfx::{BoxStyle, C, R};
use crate::ui::{Act, Cur, Ui};
pub use crate::bartab::{BDrag, BarEd};
use crate::settabs::{tab_about, tab_apps, tab_color, tab_desk, tab_icons, tab_themes, tab_input, tab_look, tab_notif, tab_shots, tab_system, tab_widgets, tab_windows};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use std::time::Instant;

pub const SIZE: (i32, i32) = (860, 620);
/// меньше этого не бывает; уже обычной ширины — только на узком экране: подписи начинают обрезаться
pub const MIN: (i32, i32) = (760, 400);
/// запас поверхности над окном: на столько оно поднимается, открываясь (render.rs)
pub const RISE: i32 = 12;

/// размер окна: заданный или обычный, но не больше экрана (масштаб 2 на 1080p — это 960×540)
pub fn size(set: &crate::config::Settings, screen: (i32, i32)) -> (i32, i32) {
    let one = |own: i32, usual: i32, min: i32, room: i32| (if own > 0 { own } else { usual }).min(room).max(min);
    (one(set.settings_w, SIZE.0, MIN.0, screen.0 - 16), one(set.settings_h, SIZE.1, MIN.1, screen.1 - 2 * RISE))
}

/// сторона окна под курсором: чётная, у обычного размера липнет к нему, не шире места на экране
pub fn stretch(want: i32, usual: i32, min: i32, room: i32) -> i32 {
    let v = if (want - usual).abs() <= 8 { usual } else { want / 2 * 2 };
    v.min(room / 2 * 2).max(min)
}
const SIDE_W: i32 = 176;
const SEARCH_H: i32 = 40;
const ROW_H: i32 = 26;
const HEAD_H: i32 = 22;
/// шаг колеса, пикселей
const WHEEL: i32 = 48;

pub struct Tab {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    /// слова для поиска из лаунчера («?vrr» → экраны), по-русски и по-английски
    pub find: &'static str,
    pub draw: fn(&mut Ui, &State, R),
    /// у вкладки свой список с прокруткой (клавиши): общую не включать
    pub own_scroll: bool,
}

const fn tab(id: &'static str, name: &'static str, icon: &'static str, find: &'static str, draw: fn(&mut Ui, &State, R)) -> Tab {
    Tab { id, name, icon, find, draw, own_scroll: false }
}

/// раздел боковой колонки: одна или несколько вкладок полосой над содержимым
pub struct Page {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub tabs: &'static [Tab],
}

/// разделы по смыслу. Ключ вкладки не меняется, куда бы она ни переехала: он в IPC, в первой настройке,
/// в карточках шелла
pub const GROUPS: &[(&str, &[Page])] = &[
    (
        "",
        &[
            Page {
                id: "home",
                name: "главное",
                icon: "spark",
                tabs: &[
                    tab("home", "главное", "spark", "главное начало быстро быстрые простые новичок язык тема home start quick basic beginner language início rápido básico iniciante idioma", crate::hometab::tab), // i18n-ok
                ],
            },
        ],
    ),
    (
        "внешний вид",
        &[
            Page {
                id: "colors",
                name: "цвета",
                icon: "drop",
                tabs: &[
                    tab("color", "палитра", "drop", "палитра акцент цвет светлая тёмная тема стекло прозрачность плотность яркость palette accent colour color light dark theme glass opacity paleta destaque cor cores claro escuro vidro transparência", tab_color), // i18n-ok
                    tab("color-themes", "темы", "save", "тема темы свои сохранить поделиться импорт экспорт файл темы theme themes save share import export tema temas salvar compartilhar", tab_themes), // i18n-ok
                    tab("color-apps", "программы", "term", "терминал китти фастфетч шаблон шаблоны программы gtk qt kitty fastfetch terminal template templates apps starship btop vscode firefox modelo programas aplicativos", tab_apps), // i18n-ok
                ],
            },
            Page {
                id: "walls",
                name: "обои",
                icon: "image",
                tabs: &[
                    tab("wall", "картинка", "image", "обои картинка фон папка миниатюры skwd skwd-wall видео обвести маска циферблат глубина объект wallpaper background image folder thumbnails picker video trace mask depth clock subject papel parede imagem fundo pasta miniaturas seletor vídeo", crate::wall::tab), // i18n-ok
                    tab("fx", "эффекты", "snow", "эффекты праздник новый год гирлянда снег снегопад дождь листья сакура светлячки салют обои погода сезон festive holiday new year garland snow rain leaves fireflies fireworks weather season effects efeitos festa ano novo neve chuva folhas fogos estação", crate::festive::tab), // i18n-ok
                ],
            },
            Page {
                id: "style",
                name: "стиль",
                icon: "eye",
                tabs: &[
                    tab("look", "вид", "eye", "пиксельность пиксели лёгкий режим слабый тормозит виртуалка развёртка размытие углы тень радиус pixel pixelation lite slow lag vm scanlines blur corners shadow radius размер ширина окон size width visual aparência pixels pixelização leve lento desfoque cantos sombra", tab_look), // i18n-ok
                    tab("icons", "значки", "grid", "значки иконки набор пиксельные окраска обводка клетка курсор удалить icons icon set pixel tint colour outline cell cursor remove ícones conjunto cor contorno célula cursor remover", tab_icons), // i18n-ok
                    tab("anim", "анимации", "spark", "анимации появление закрытие скорость длительность узор дизеринг развёртка шум диагональ блоки плавно сразу движение animations reveal open close speed duration pattern dither fade motion animações abrir fechar velocidade duração padrão movimento", crate::animtab::tab), // i18n-ok
                    tab("fonts", "шрифты", "text", "шрифт размер браузер fonts size browser fonte fontes tamanho navegador", crate::fonttab::tab), // i18n-ok
                ],
            },
        ],
    ),
    (
        "рабочий стол",
        &[
            Page {
                id: "panel",
                name: "бар и док",
                icon: "menu",
                tabs: &[
                    tab("bar", "модули", "menu", "бар модули часы разделитель плавающий плашка островки раздельный автоскрытие ширина центр трей стрелка температура bar modules clock separator floating pill islands split autohide width center tray arrow temperature barra módulos relógio separador flutuante largura centro bandeja temperatura", crate::bartab::tab_bar), // i18n-ok
                    tab("bar-look", "вид бара", "eye", "бар край сверху снизу сбоку плавает островки раздельный ширина отступ автоскрытие разделитель часы bar edge top bottom side floating islands split width margin autohide separator clock barra borda flutuante largura margem", crate::bartab::tab_bar_look), // i18n-ok
                    tab("bar-ws", "столы", "grid", "рабочие столы номера кубики римские значки окон workspaces numbers labels roman icons áreas de trabalho números", crate::workspaces::tab), // i18n-ok
                    tab("dock", "док", "dock", "док закреплённые замок волна углы метки счётчики панель задач dock pinned lock wave magnify corners badges taskbar fixados", crate::dockset::tab_dock), // i18n-ok
                    tab("launcher", "лаунчер", "search", "лаунчер запуск программы поиск строки сетка значков закрепить спрятать любимые частые номера ширина launcher search apps pin hide favourites rows grid lançador fixar ocultar", crate::launchlook::tab), // i18n-ok
                ],
            },
            Page {
                id: "desk",
                name: "окна и стол",
                icon: "float",
                tabs: &[
                    tab("windows", "окна", "float", "окна отступы плавающие заголовки углы скругление рамка трансляция скрыть прилипают gaps floating stacking windows titlebars corners rounded radius border cast hide snap janelas espaço flutuantes títulos cantos arredondados borda mosaico", tab_windows), // i18n-ok
                    tab("desk", "рабочий стол", "folder", "рабочий стол значки ярлыки файлы корзина дом сетка сортировка desktop icons shortcuts files trash home grid sort área de trabalho ícones atalhos arquivos lixeira grade", tab_desk), // i18n-ok
                    tab("widgets", "виджеты", "grid", "виджеты график часы заметка widgets graph clock note widgets gráfico relógio nota", tab_widgets), // i18n-ok
                ],
            },
            Page {
                id: "notif",
                name: "уведомления",
                icon: "bell",
                tabs: &[
                    tab("notif", "уведомления", "bell", "уведомления не беспокоить место история osd громкость яркость notifications do not disturb position history osd volume brightness notificações notificação perturbe posição histórico volume brilho", tab_notif), // i18n-ok
                ],
            },
            Page {
                id: "music",
                name: "музыка",
                icon: "music",
                tabs: &[
                    tab("music", "музыка", "music", "музыка визуализатор эквалайзер столбики обложка пластинка текст песни караоке плеер всплывашка наведение music visualizer equalizer bars cover vinyl lyrics karaoke player hover popup música visualizador equalizador capa vinil letra karaokê reprodutor", crate::musictab::tab), // i18n-ok
                ],
            },
            Page {
                id: "shots",
                name: "съёмка экрана",
                icon: "camera",
                tabs: &[
                    tab("shots", "скриншоты", "camera", "скриншоты снимок лупа screenshot loupe captura capturas tela imagem lupa", tab_shots), // i18n-ok
                    tab("record", "запись", "rec", "запись экрана видео гифка звук микрофон отсчёт кадры screen recording record video gif mp4 webm sound countdown fps gravação gravar tela vídeo som contagem", crate::recmod::tab), // i18n-ok
                ],
            },
            Page {
                id: "files",
                name: "файлы",
                icon: "folder",
                tabs: &[
                    tab("shelf", "полка", "download", "полка файлы сжать сжатие конвертер формат архив webp avif mp4 gif zip перетащить бросить капли shelf tray file compress convert format archive pack drop drag comprimir converter formato arquivo arrastar soltar", crate::shelf::tab), // i18n-ok
                ],
            },
            Page {
                id: "games",
                name: "игры",
                icon: "gamepad",
                tabs: &[
                    tab("games", "игры", "gamepad", "игры steam proton разрывы gamemode ntsync tearing games shader jogos jogo cortes shader", crate::games::tab), // i18n-ok
                ],
            },
        ],
    ),
    (
        "устройства",
        &[
            Page {
                id: "screens",
                name: "экраны",
                icon: "screen",
                tabs: &[
                    tab("screens", "экраны", "screen", "экраны монитор разрешение частота масштаб vrr hz герц поворот автоповорот гироскоп display monitor resolution refresh scale rotation autorotate gyro telas tela monitor resolução frequência escala rotação", crate::displays::tab), // i18n-ok
                ],
            },
            Page {
                id: "sound",
                name: "звук",
                icon: "speaker",
                tabs: &[
                    tab("sound", "звук", "speaker", "звук громкость микрофон наушники колонки микшер программы выход вход разъём sound audio volume microphone headphones speaker mixer apps output input port som áudio volume microfone fones caixa misturador", crate::soundtab::tab), // i18n-ok
                ],
            },
            Page {
                id: "link",
                name: "сеть и связь",
                icon: "wifi",
                tabs: &[
                    tab("net", "сеть", "wifi", "сеть wi-fi wifi интернет vpn кабель подключения пароль забыть network internet ethernet connections password forget rede internet cabo conexões senha esquecer", crate::nettab::tab), // i18n-ok
                    tab("bt", "bluetooth", "bt", "bluetooth блютуз наушники колонки мышь клавиатура сопряжение подключить забыть заряд bluetooth headphones speaker mouse keyboard pair connect forget battery fones caixa de som mouse teclado parear conectar esquecer bateria", crate::bttab::tab), // i18n-ok
                    tab("phone", "телефон", "phone", "телефон kde connect kdeconnect смартфон сопряжение уведомления буфер файлы найти пульт phone smartphone pair notifications clipboard files find remote celular telefone parear notificações área de transferência arquivos encontrar controle", crate::phonetab::tab), // i18n-ok
                ],
            },
            Page {
                id: "input",
                name: "ввод",
                icon: "keys",
                tabs: &[
                    tab("input", "мышь и касания", "cursor", "ввод мышь тачпад курсор скорость прокрутка клик левша отключать печать dwt ускорение input mouse touchpad cursor speed scroll click left-handed accel entrada rato touchpad cursor velocidade rolagem clique canhoto aceleração", tab_input), // i18n-ok
                    Tab { own_scroll: true, ..tab("keys", "клавиши", "keys", "клавиши сочетания хоткеи раскладка keys shortcuts hotkeys layout keyboard teclas atalhos teclado layout disposição", crate::keys::tab) }, // i18n-ok
                ],
            },
        ],
    ),
    (
        "система",
        &[
            Page {
                id: "system",
                name: "система",
                icon: "gear",
                tabs: &[
                    tab("system", "общее", "gear", "система язык сон блокировка ожидание ночной свет конфиг config system language idle sleep lock night light sistema idioma língua português brasileiro brasil suspender bloqueio inatividade luz noturna", tab_system), // i18n-ok
                    tab("flow", "автоматизация", "rotate", "автоматизация правила расписание когда сценарий время ночью батарея игра запуск программа automation rules schedule flow when night battery game autostart automação regras horário bateria jogo", crate::flow::tab), // i18n-ok
                    tab("agents", "службы", "shield", "службы трей polkit порталы флешки телефоны автоподключение обложки тексты погода services tray portals automount drives phones covers lyrics weather serviços serviço bandeja portais discos telefones montagem capas letras clima", crate::agents::tab), // i18n-ok
                    tab("login", "экран входа", "lock", "экран входа вход логин greetd пользователи пароль numlock вуаль менеджер входа login screen greeter display manager users password numlock veil tela de login entrada greetd usuários senha numlock véu gerenciador de login", crate::login::tab), // i18n-ok
                    tab("finger", "отпечаток", "finger", "отпечаток пальца сканер fprintd замок блокировка fingerprint reader touch lock impressao digital leitor bloqueio", crate::finger::tab), // i18n-ok
                ],
            },
            Page {
                id: "updates",
                name: "обновления",
                icon: "download",
                tabs: &[
                    tab("updates", "версия", "download", "обновления версия откат updates version rollback atualizações atualizar versão reverter", crate::update::tab), // i18n-ok
                    tab("news", "что нового", "text", "что нового изменения список выпуск версия история changelog news release changes history novidades mudanças versão histórico", crate::newstab::tab), // i18n-ok
                    tab("backups", "копии", "save", "копии резервные бэкап сохранить вернуть восстановить экспорт импорт файл настройки backups backup save restore export import file settings cópias backup salvar restaurar exportar importar arquivo configurações", crate::backups::tab), // i18n-ok
                    tab("logs", "журнал", "menu", "журнал лог логи ошибки отладка падение диагностика log logs errors debug crash diagnostics journal registro registros erros depuração falha diagnóstico", crate::logtab::tab), // i18n-ok
                    tab("about", "о шелле", "about", "о шелле версия память about version memory sobre versão memória", tab_about), // i18n-ok
                ],
            },
        ],
    ),
];

/// вкладки, которых больше нет, — где теперь их содержимое
const MOVED: &[(&str, &str)] = &[("terminal", "color-apps"), ("cursor", "icons"), ("desktop", "desk"), ("changelog", "news")];

/// подходит ли вкладка под строку поиска (по имени на текущем/исходном языке или ключевым словам)
pub(crate) fn tab_matches(tb: &Tab, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    tb.name.to_lowercase().contains(q)
        || crate::i18n::tr(tb.name).to_lowercase().contains(q)
        || tb.find.to_lowercase().contains(q)
        || tb.id.contains(q)
}

/// все вкладки подряд
pub fn tabs() -> impl Iterator<Item = &'static Tab> {
    pages().flat_map(|p| p.tabs.iter())
}

pub fn pages() -> impl Iterator<Item = &'static Page> {
    GROUPS.iter().flat_map(|g| g.1.iter())
}

/// раздел, в котором лежит вкладка
pub fn page_of(id: &str) -> Option<&'static Page> {
    pages().find(|p| p.tabs.iter().any(|t| t.id == id))
}

/// вкладка по ключу (из IPC, лаунчера, `shot settings:<id>`)
pub fn find(id: &str) -> Option<&'static Tab> {
    let id = MOVED.iter().find(|m| m.0 == id).map_or(id, |m| m.1);
    tabs().find(|t| t.id == id)
}

/// высота полосы вкладок раздела
const STRIP_H: i32 = 38;

/// где рисовать содержимое (видимая часть) — общее для рисования и колеса; strip — над ним полоса вкладок
fn body_rect(w: i32, h: i32, sw: i32, strip: bool) -> R {
    let fr = R::new(0, 0, w - 6, h - 6);
    let top = if strip { STRIP_H } else { 0 };
    R::new(1 + sw + 20, 48 + top, fr.right() - sw - 1 - 48, fr.h - 64 - top)
}

/// вкладки раздела, которые есть что показывать
fn strip_of(st: &State) -> Vec<&'static Tab> {
    page_of(st.stab).map(|p| p.tabs.iter().filter(|t| t.id == st.stab || show_tab(st, t.id, false)).collect()).unwrap_or_default()
}

/// высота видимой части вкладки с прошлого кадра
pub fn view_h(st: &State) -> i32 {
    st.sview_h.get()
}

const FOOT_H: i32 = 34;

pub(crate) fn show_tab(st: &State, id: &str, searching: bool) -> bool {
    st.mods_here.shows_with(id, st.set.show_all_tabs || searching)
}

fn side_rect(h: i32, sw: i32) -> R {
    R::new(1, 31, sw, h - 6 - 32)
}

fn list_rect(h: i32, sw: i32, has_foot: bool) -> R {
    let s = side_rect(h, sw);
    let foot = if has_foot { FOOT_H } else { 0 };
    R::new(s.x, s.y + SEARCH_H, s.w, (s.h - SEARCH_H - foot).max(0))
}

/// ширина колонки вкладок: по самому длинному разделу на языке интерфейса (немецкие длиннее
/// русских), не уже SIDE_W и не шире SIDE_W + 36; высоты от неё не зависят
fn side_w(ui: &mut Ui) -> i32 {
    let longest = pages().map(|p| ui.w(PX, p.name)).max().unwrap_or(0);
    // поля колонки 2×8, значок 14 + 7, по 8 у краёв кнопки
    (longest + 16 + 21 + 16).clamp(SIDE_W, SIDE_W + 36)
}

/// прокрутка открытой вкладки (сдвиг запомнен для неё; другая вкладка начинается сверху)
pub fn scroll_of(st: &State) -> i32 {
    if st.sscroll.1 == st.stab {
        st.sscroll.0
    } else {
        0
    }
}

/// бегунок: высота и отступ от верха дорожки
fn thumb(h: i32, view: i32, full: i32, at: i32) -> (i32, i32) {
    let max = (full - view).max(1);
    let th = (h * view / full.max(1)).max(18).min(h);
    (th, (h - th) * at.clamp(0, max) / max)
}

/// куда прокрутить, когда бегунок тащат: схватили за него самого — он не прыгает под курсор,
/// щёлкнули по дорожке — встаёт под курсор серединой. y0 — где нажали, y — где курсор (от верха дорожки)
fn thumb_drag(h: i32, view: i32, full: i32, start: i32, y0: f64, y: f64) -> i32 {
    let max = (full - view).max(0);
    let (th, ty) = thumb(h, view, full, start);
    let held = y0 - ty as f64;
    let grab = if (0.0..=th as f64).contains(&held) { held } else { th as f64 / 2.0 };
    let run = (h - th).max(1) as f64;
    ((y - grab) / run * max as f64).round().clamp(0.0, max as f64) as i32
}

/// полоса прокрутки: клетки дорожки и бегунок; k — что листает (Act::SBar)
pub(crate) fn scrollbar(ui: &mut Ui, r: R, view: i32, full: i32, at: i32, k: u8) {
    let t = ui.t;
    if full <= view || view <= 0 {
        return;
    }
    // ловит шире, чем нарисовано: в 4 px не прицелиться
    let grip = R::new(r.x - 3, r.y, 11, r.h);
    ui.cv.fill(R::new(r.x + 1, r.y, 2, r.h), t.border.alpha(0.5));
    let (th, ty) = thumb(r.h, view, full, at);
    let hot = ui.hover(grip);
    ui.cv.plate(R::new(r.x, r.y + ty, 4, th), if hot { t.ember } else { t.red });
    ui.zone(grip, Act::SBar(k), Cur::Default);
}

/// полоса вкладки, которая листает себя сама (клавиши)
pub(crate) fn own_bar(ui: &mut Ui, st: &State, x: i32, body: R) {
    let k = &st.keys;
    let h = k.view.get().min(body.h);
    scrollbar(ui, R::new(x, body.bottom() - h, 4, h), k.view.get(), k.full.get(), k.scroll, 2);
}

/// края окна, за которые меняют размер, и уголок из точек
pub(crate) fn edges(ui: &mut Ui, fr: R, w: i32, h: i32) {
    ui.zone(R::new(fr.right() - 2, 31, w - fr.right() + 2, h - 31), Act::MSize(1), Cur::Resize);
    ui.zone(R::new(0, fr.bottom() - 2, w, h - fr.bottom() + 2), Act::MSize(2), Cur::Resize);
    let grip = R::new(fr.right() - 14, fr.bottom() - 14, w - fr.right() + 14, h - fr.bottom() + 14);
    let c = if ui.hover(grip) { ui.t.red } else { ui.t.text_faint.alpha(0.6) };
    for d in 0..3 {
        for k in 0..=d {
            ui.cv.fill(R::new(fr.right() - 6 - k * 4, fr.bottom() - 6 - (d - k) * 4, 2, 2), c);
        }
    }
    ui.zone(grip, Act::MSize(3), Cur::Resize);
}

pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32) {
    if st.welcome.is_some() {
        return crate::welcome::draw(ui, st, w, h);
    }
    let t = ui.t;
    let fr = R::new(0, 0, w - 6, h - 6);
    ui.frame(fr, false);
    let sub = crate::tf!("yami {} · {:.0} МБ", "yami {} · {:.0} MB", "yami {} · {:.0} MB", env!("CARGO_PKG_VERSION"), st.rss);
    ui.header(R::new(1, 1, fr.w - 2, 30), "gear", "настройки", &sub);
    // за заголовок окно двигается (крестик зарегистрирован позже — он сверху)
    ui.zone(R::new(1, 1, fr.w - 2, 30), Act::MDrag, Cur::Default);
    ui.ghost(R::new(fr.right() - 28, 5, 24, 22), "close", Act::CloseModal);
    // вкладки группами; сверху живой поиск, под ним прокручиваемый список с выровненными значками
    let sw = side_w(ui);
    let side = side_rect(h, sw);
    ui.cv.fill(side, t.panel.alpha(0.5));
    ui.cv.fill(R::new(side.right(), side.y, 1, side.h), t.border);
    let focused = st.field_focus == Some("set_search");
    let sr = R::new(side.x + 8, side.y + 7, side.w - 16, 26);
    ui.field(sr, &st.set_search, "поиск…", focused, false, Act::SField("set_search"));
    if st.set_search.text.is_empty() {
        ui.cv.icon("search", sr.right() - 20, sr.cy() - 7, 2, t.text_faint);
    }
    let has_foot = st.mods_here.has_hidden_hw();
    let list = list_rect(h, sw, has_foot);
    ui.cv.fill(R::new(side.x + 8, list.y - 1, side.w - 16, 1), t.border.alpha(0.5));
    ui.zone(list, Act::SSideScroll, Cur::Default);
    ui.cv.push_clip(list);
    let q = st.set_search.text.trim().to_lowercase();
    let searching = !q.is_empty();
    let mut y = list.y + 6 - st.stab_scroll;
    let here = page_of(st.stab).map(|p| p.id).filter(|_| !searching);
    for (gname, pages) in GROUPS {
        // раздел виден, если в нём есть что показать
        let matched: Vec<(&Page, &Tab)> = pages.iter().filter_map(|p| p.tabs.iter().find(|tb| show_tab(st, tb.id, false)).map(|tb| (p, tb))).collect();
        if matched.is_empty() {
            continue;
        }
        if !gname.is_empty() {
            ui.text_in(PX, R::new(list.x + 12, y, list.w - 20, HEAD_H - 4), gname, t.text_faint);
            y += HEAD_H;
        }
        for (p, first) in matched {
            let r = R::new(list.x + 8, y, list.w - 16, ROW_H - 2);
            let on = here == Some(p.id);
            ui.tab_button(r, p.name, p.icon, on, Act::STab(first.id));
            if on {
                ui.cv.dot_mark(R::new(r.x - 8, r.y, 3, r.h), t.red);
            }
            y += ROW_H;
        }
        y += 6;
    }
    let side_full = y + st.stab_scroll - list.y;
    st.stab_h.set(side_full);
    ui.cv.pop_clip();
    scrollbar(ui, R::new(list.right() - 5, list.y + 2, 4, list.h - 4), list.h, side_full, st.stab_scroll, 1);
    st.stab_view.set(list.h);
    if has_foot {
        let fy = list.bottom();
        ui.cv.fill(R::new(side.x + 8, fy, side.w - 16, 1), t.border.alpha(0.5));
        let lbl = if st.set.show_all_tabs { "скрыть лишнее" } else { "все разделы" };
        let ic = if st.set.show_all_tabs { "eye" } else { "eye_off" };
        ui.button(R::new(side.x + 8, fy + 5, side.w - 16, 24), lbl, ic, crate::ui::Tone::Ghost, st.set.show_all_tabs, true, Act::SBool("show_all_tabs"));
    }
    // содержимое: фон-зона для колеса, полоса вкладок раздела, вкладка со сдвигом, прокрутка справа
    ui.zone(R::new(side.right() + 1, 31, fr.right() - side.right() - 2, fr.h - 32), Act::SScroll, Cur::Default);
    if searching {
        let body = body_rect(w, h, sw, false);
        ui.cv.push_clip(R::new(body.x - 4, body.y - 4, body.w + 8, body.h + 8));
        let full = crate::setsearch::draw(ui, st, body, &q);
        st.sscroll_h.set(full);
        st.sview_h.set(body.h);
        ui.cv.pop_clip();
        scrollbar(ui, R::new(body.right() + 18, body.y, 4, body.h), body.h, full, scroll_of(st), 0);
        edges(ui, fr, w, h);
        return;
    }
    let tabs = strip_of(st);
    let body = body_rect(w, h, sw, tabs.len() > 1);
    if tabs.len() > 1 {
        strip(ui, st, R::new(body.x, 42, body.w, 24), &tabs);
    }
    let tb = find(st.stab).unwrap_or(&GROUPS[0].1[0].tabs[0]);
    let off = if tb.own_scroll { 0 } else { scroll_of(st) };
    ui.cv.push_clip(R::new(body.x - 4, body.y - 4, body.w + 8, body.h + 8));
    ui.cv.reach = i32::MIN;
    crate::setsearch::glow(ui, st, R::new(body.x, body.y - off, body.w, body.h));
    match st.dial_pick.as_ref().filter(|_| matches!(tb.id, "widgets" | "fonts" | "color-apps")) {
        Some(p) => crate::dialfont::draw(ui, st, p, R::new(body.x, body.y - off, body.w, body.h)),
        None => (tb.draw)(ui, st, R::new(body.x, body.y - off, body.w, body.h)),
    }
    let full = if tb.own_scroll { body.h } else { ui.cv.reach.saturating_add(off + 12 - body.y).max(body.h) };
    st.sscroll_h.set(full);
    ui.cv.pop_clip();
    st.sview_h.set(body.h);
    if tb.own_scroll {
        own_bar(ui, st, body.right() + 18, body);
    } else {
        scrollbar(ui, R::new(body.right() + 18, body.y, 4, body.h), body.h, full, off, 0);
    }
    edges(ui, fr, w, h);
}

/// клетка рисунка вкладок — как у значков 7×7
const PX2: i32 = 2;
/// вкладка поднимается и растягивает черту, секунд
const TAB_RISE: f32 = 0.18;

/// корешок папки: верхние углы лесенкой, низ открыт
fn tab_shape(ui: &mut Ui, r: R, c: C) {
    if ui.cv.style.corners != yami_px::style::Corners::Notch {
        // гладкие виды: их скругление, низ прячется под черту
        ui.cv.push_clip(r);
        ui.cv.notched(R::new(r.x, r.y, r.w, r.h + 12), 2, c);
        ui.cv.pop_clip();
        return;
    }
    for (row, cut) in [2, 1].into_iter().enumerate() {
        ui.cv.fill(R::new(r.x + cut * PX2, r.y + row as i32 * PX2, r.w - 2 * cut * PX2, PX2), c);
    }
    ui.cv.fill(R::new(r.x, r.y + 2 * PX2, r.w, r.h - 2 * PX2), c);
}

/// полоса вкладок раздела — корешки папок по клеткам: выбранный выше остальных, в рамке акцента, сливается
/// с содержимым (черта под ним разорвана), сверху от него сыплется пиксельный градиент. Не влезли
/// (длинный язык) — без значков
fn strip(ui: &mut Ui, st: &State, r: R, tabs: &[&'static Tab]) {
    let t = ui.t;
    let ws: Vec<i32> = tabs.iter().map(|tb| ui.w(PX, tb.name)).collect();
    let sum: i32 = ws.iter().sum();
    let n = tabs.len() as i32;
    let gap = 4;
    let icons = sum + n * (21 + 24) + (n - 1) * gap <= r.w;
    let pad = if icons { 45 } else { ((r.w - sum - (n - 1) * gap) / n).clamp(8, 24) };
    // чётные ширины: рисунок остаётся на сетке клеток
    let even = |v: i32| v + (v & 1);
    // выбрали другую — корешок поднимается
    let was = st.strip_at.get().0;
    if was != st.stab {
        st.strip_at.set((st.stab, (!was.is_empty() && tabs.iter().any(|x| x.id == was)).then(Instant::now)));
    }
    let k = match st.strip_at.get().1 {
        Some(at) if st.set.anim() => (at.elapsed().as_secs_f32() / TAB_RISE).min(1.0),
        _ => 1.0,
    };
    ui.anim |= k < 1.0;
    let line = r.bottom() + 4;
    // чётные ширины бывают на пару точек шире полосы: черта идёт до конца последнего корешка
    let all = ws.iter().map(|w| even(w + pad)).sum::<i32>() + (n - 1) * gap;
    ui.cv.fill(R::new(r.x, line, r.w.max(all), PX2), t.red.alpha(0.75));
    let mut x = r.x;
    for (tb, w) in tabs.iter().zip(ws) {
        let on = tb.id == st.stab;
        let b = R::new(x, r.y, even(w + pad), r.h + 4);
        let hov = ui.hover(b);
        x += b.w + gap;
        ui.zone(b, Act::STab(tb.id), Cur::Pointer);
        // опущенный корешок, выбранный — во весь рост; наведённый стоит на месте, только светлеет
        let low = if on { ((1.0 - k) * 3.0).round() as i32 * PX2 } else { 3 * PX2 };
        let f = R::new(b.x, b.y + low, b.w, b.h - low);
        let c = if on { t.text_hi } else if hov { t.text } else { t.text_dim };
        if on {
            let fill = t.panel.lerp_rgb(t.red, 0.16);
            // тень вправо, рамка, начинка до самого содержимого
            if ui.cv.style.smooth {
                tab_shape(ui, f, t.red.alpha(0.75));
                tab_shape(ui, R::new(f.x + 1, f.y + 1, f.w - 2, f.h), fill);
            } else {
                ui.cv.fill(R::new(f.right(), f.y + 3 * PX2, PX2, f.h - 3 * PX2), C(0xff000000).alpha(0.35));
                tab_shape(ui, f, t.red);
                tab_shape(ui, R::new(f.x + PX2, f.y + PX2, f.w - 2 * PX2, f.h), fill);
                // градиент клетками: под рамкой через одну, ниже через три — и гаснет; от середины, чтобы у обоих
                // краёв обрывался одинаково
                for (row, step) in [(0, 2), (1, 4)] {
                    let y = f.y + (2 + row) * PX2;
                    let from = (2 + row) * PX2;
                    let mut dx = from + (f.w - 2 * from - PX2) % (step * PX2) / 2 / PX2 * PX2;
                    while dx <= f.w - from - PX2 {
                        ui.cv.fill(R::new(f.x + dx, y, PX2, PX2), t.red.alpha(if row == 0 { 0.55 } else { 0.4 }));
                        dx += step * PX2;
                    }
                }
            }
        } else {
            let fill = if hov { t.surface.lerp(t.surface_hi, 0.6) } else { t.surface };
            tab_shape(ui, f, fill);
            // свет по верхней грани — клетка в толщину; у гладких кнопок грани нет, и здесь тоже
            if ui.cv.style.bevel {
                let cut = 2 * PX2;
                ui.cv.fill(R::new(f.x + cut, f.y, f.w - 2 * cut, 1), fill.lerp_rgb(C(0xffffffff), 0.12));
            }
        }
        // подписи всех корешков — на одной строке, поднимается только сам корешок
        let cy = b.y + PX2 + b.h / 2 + 1;
        let mut tx = f.x + even(pad / 2);
        if icons {
            tx = f.x + 12;
            ui.cv.icon(tb.icon, tx, cy - 7, 2, if on { t.red } else { c });
            tx += 21;
        }
        ui.text_in(PX, R::new(tx, cy - 12, w + 2, 24), tb.name, c);
    }
}

impl App {
    /// колесо над вкладкой: листать, если есть куда (true — пролистали)
    pub fn settings_scroll(&mut self, d: i32) -> bool {
        let view = view_h(&self.st);
        let own = match &self.st.welcome {
            Some(wz) => wz.own_scroll(),
            None => find(self.st.stab).is_some_and(|t| t.own_scroll) && self.st.set_search.text.is_empty(),
        };
        let max = (self.st.sscroll_h.get() - view).max(0);
        if max == 0 || own {
            return false;
        }
        let at = (scroll_of(&self.st) + d * WHEEL).clamp(0, max);
        self.st.sscroll = (at, self.st.stab);
        if at == 0 {
            self.logs_top();
        }
        self.dirty(&SKind::Modal);
        true
    }

    /// прокрутка, которой управляет ползунок k: сдвиг, видимая высота, вся высота
    pub fn scroll_state(&self, k: u8) -> (i32, i32, i32) {
        let st = &self.st;
        match k {
            1 => (st.stab_scroll, st.stab_view.get(), st.stab_h.get()),
            2 => (st.keys.scroll, st.keys.view.get(), st.keys.full.get()),
            _ => (scroll_of(st), view_h(st), st.sscroll_h.get()),
        }
    }

    fn scroll_to(&mut self, k: u8, at: i32) {
        match k {
            1 => self.st.stab_scroll = at,
            2 => self.st.keys.scroll = at,
            _ => {
                self.st.sscroll = (at, self.st.stab);
                if at == 0 {
                    self.logs_top();
                }
            }
        }
        self.dirty(&SKind::Modal);
    }

    /// тащат ползунок прокрутки: start — сдвиг при нажатии, y0 — где нажали, y — где курсор
    pub fn scroll_drag(&mut self, k: u8, track: R, start: i32, y0: f64, y: f64) {
        let (now, view, full) = self.scroll_state(k);
        let top = track.y as f64;
        let at = thumb_drag(track.h, view, full, start, y0 - top, y - top);
        if at != now {
            self.scroll_to(k, at);
        }
    }

    /// окно стало больше: прокрученное не остаётся за концом содержимого
    pub fn scroll_rein(&mut self) {
        for k in 0..3 {
            let (at, view, full) = self.scroll_state(k);
            let max = (full - view).max(0);
            if at > max {
                self.scroll_to(k, max);
            }
        }
    }

    /// колесо над списком вкладок
    pub fn settings_side_scroll(&mut self, d: i32) {
        let max = (self.st.stab_h.get() - self.st.stab_view.get()).max(0);
        self.st.stab_scroll = (self.st.stab_scroll + d * WHEEL).clamp(0, max);
        self.dirty(&SKind::Modal);
    }
}

pub fn title(ui: &mut Ui, x: i32, y: i32, w: i32, s: &str) -> i32 {
    ui.note(s, "", R::new(x, y, w, 24));
    let t = ui.t;
    ui.cv.dot_mark(R::new(x, y + 7, 6, 6), t.red);
    ui.text_in(PX, R::new(x + 14, y, w - 14, 20), s, t.text);
    ui.cv.fill(R::new(x, y + 24, w, 1), t.border);
    y + 34
}

/// число в пикселях: ‹ значение › — щелчок по стрелке или колесо меняют на шаг
pub fn num_btn(ui: &mut Ui, r: R, label: &str, v: i32, key: &'static str) {
    num_act(ui, r, label, v, Act::SNum(key, -1), Act::SNum(key, 1));
}

/// то же со своими действиями «меньше» и «больше» (щелчок по полю и колесо — «больше»)
pub fn num_act(ui: &mut Ui, r: R, label: &str, v: i32, minus: Act, plus: Act) {
    num_text(ui, r, label, &format!("{v}"), minus, plus);
}

/// то же с готовой подписью значения («авто», «12 pt»)
pub fn num_text(ui: &mut Ui, r: R, label: &str, val: &str, minus: Act, plus: Act) {
    ui.note(label, "", r);
    let t = ui.t;
    let hov = ui.hover(r);
    ui.cv.pxbox(r, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if hov { t.red } else { t.border }).bevel(true));
    let vw = ui.f.width(PX, val).max(28) + 8;
    let ctrl_w = vw + 36;
    ui.text_in(PX, R::new(r.x + 8, r.y, (r.w - ctrl_w - 10).max(20), r.h), label, t.text_dim);
    ui.zone(r, plus.clone(), Cur::Pointer);
    let (l, rr) = (R::new(r.right() - ctrl_w, r.y + 2, 16, r.h - 4), R::new(r.right() - 18, r.y + 2, 16, r.h - 4));
    for (b, icon) in [(l, "left"), (rr, "right")] {
        ui.cv.icon(icon, b.x + 1, b.cy() - 7, 2, if ui.hover(b) { t.ember } else { t.red });
    }
    ui.zone(l, minus, Cur::Pointer);
    ui.zone(rr, plus, Cur::Pointer);
    ui.cv.text_center(ui.f, PX, R::new(l.right(), r.y, rr.x - l.right(), r.h), val, t.text);
}

/// кнопка выбора: подпись слева, значение справа; подписи — всё место, что значение не заняло
pub fn opt_btn(ui: &mut Ui, r: R, label: &str, val: &str, act: Act) {
    ui.note(label, val, r);
    let t = ui.t;
    let hov = ui.hover(r);
    ui.cv.pxbox(r, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if hov { t.red } else { t.border }).bevel(true));
    // значение не наезжает на подпись: длинное — с многоточием, подписи — не меньше трети
    let lw = ui.f.width(PX, (ui.tr)(label)).min(r.w / 3);
    let room = r.w - 32 - lw - 12;
    let tv = (ui.tr)(val).to_string();
    let v = if ui.f.width(PX, &tv) > room { ui.f.elide(PX, &tv, room) } else { tv };
    let vw = ui.f.width(PX, &v);
    ui.text_in(PX, R::new(r.x + 8, r.y, r.w - 32 - vw - 12, r.h), label, t.text_dim);
    ui.cv.text_right(ui.f, PX, R::new(r.x, r.y, r.w - 24, r.h), &v, t.text);
    ui.cv.icon("right", r.right() - 18, r.cy() - 7, 2, t.red);
    ui.zone(r, act, Cur::Pointer);
}

/// следующее значение из ряда (после последнего — первое)
pub fn step_in(list: &[i32], cur: i32) -> i32 {
    list.iter().copied().find(|v| *v > cur).unwrap_or(list[0])
}

pub(crate) fn cycle<'a>(list: &[(&'a str, &'a str)], cur: &str) -> &'a str {
    let i = list.iter().position(|x| x.0 == cur).map(|i| (i + 1) % list.len()).unwrap_or(0);
    list[i].0
}

impl App {
    /// что есть в системе для открытой вкладки: игры (gamemode, ntsync…), skwd-wall для обоев.
    /// При открытии вкладки и настроек — не в каждом кадре
    pub fn tab_probe(&mut self) {
        if self.st.stab != "logs" {
            self.st.logs.free();
        }
        match self.st.stab {
            "games" => self.st.game_probe = crate::gameboost::probe(),
            "system" => self.st.niri_link = crate::compcfg::status(),
            "wall" => {
                self.st.skwd_here = crate::skwd::installed();
                self.sync_cut();
            }
            "login" => self.st.login_probe = crate::login::probe(),
            "finger" => self.finger_probe(),
            "logs" => self.logs_open(),
            "icons" if self.st.sets.is_none() => self.sets_load(),
            "color-themes" => self.theme_do("list", 0),
            "color-apps" => self.st.restyle = crate::restyle::load(),
            "phone" => self.phone_tab_open(),
            "screens" => self.disp_open(),
            "net" => crate::net::refresh_wifi(self.tx.clone()),
            "bt" => crate::net::refresh_bt(self.tx.clone()),
            "backups" => self.bak_open(),
            _ => {}
        }
    }

    /// поиск закончен: строка пустая, указатель строк отдан
    pub fn search_close(&mut self) {
        self.st.set_search.clear();
        self.st.stab_scroll = 0;
        *self.st.set_hits.borrow_mut() = None;
    }

    pub fn settings_key(&mut self, e: &KeyEvent) {
        if self.keys_key(e) {
            return;
        }
        if let Some(f) = self.st.field_focus {
            match e.keysym {
                Keysym::Escape => {
                    self.st.field_focus = None;
                    if f == "flow" {
                        self.st.flow_at = None;
                        self.st.flow_field.clear();
                    } else if f == "set_search" {
                        self.search_close();
                    } else if f == "wifi" {
                        self.st.wifi_target.clear();
                        self.st.wifi_pass.wipe();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    if f == "set_search" {
                        // Enter — первое найденное: строка настройки, а не нашлось — вкладка
                        let q = self.st.set_search.text.trim().to_lowercase();
                        if let Some(h) = crate::setsearch::first(&self.st, &q) {
                            self.settings_click(&h);
                        }
                        self.st.field_focus = None;
                    } else if f == "dial" {
                        self.dial_first();
                        self.st.field_focus = None;
                    } else if f == "flow" {
                        self.flow_commit();
                    } else if f == "hex" {
                        self.apply_hex();
                    } else if f == "wifi" {
                        let ssid = self.st.wifi_target.clone();
                        self.wifi_connect(&ssid);
                    } else if f == "float_apps" {
                        self.settings_click(&Act::SCycle("float_apply"));
                    } else if f == "cast_hide" {
                        self.settings_click(&Act::SCycle("cast_apply"));
                    } else if f == "solid_apps" {
                        self.settings_click(&Act::SCycle("solid_apply"));
                    } else if f == "win_hex" {
                        self.settings_click(&Act::SCycle("win_hex_apply"));
                    } else if f == "shot_dir" {
                        self.settings_click(&Act::SCycle("shot_dir_apply"));
                    } else if f == "rec_dir" {
                        self.settings_click(&Act::SCycle("rec_dir_apply"));
                    } else if f == "shelf_dir" {
                        self.settings_click(&Act::SCycle("shelf_dir_apply"));
                    } else if f == "game_apps" {
                        self.settings_click(&Act::SCycle("game_apply"));
                    } else if f == "night_geo" {
                        self.settings_click(&Act::SCycle("geo_apply"));
                    } else if f == "weather_city" {
                        let q = self.st.weather_field.text.trim();
                        if q.is_empty() || crate::weather::parse_city_spec(q).is_some() || crate::night::geo(q).is_some() {
                            self.settings_click(&Act::SCycle("weather_apply"));
                        } else {
                            self.weather_search();
                        }
                    } else if f == "kb_layout" {
                        self.settings_click(&Act::SCycle("kb_apply"));
                    } else if f == "key_cmd" {
                        self.settings_click(&Act::KeyAdd);
                    } else if f == "w_pass" {
                        self.settings_click(&Act::WInstall);
                    } else if f.starts_with("ph_") {
                        self.phone_field_apply(f);
                    } else if f == "log_q" {
                        self.st.field_focus = None;
                    } else if f == "bak_label" {
                        self.bak_click(Act::BakSave);
                    } else if f == "ws_labels" {
                        self.ws_set("labels_apply", 1);
                    } else {
                        self.settings_click(&Act::SCycle("wall_apply"));
                    }
                }
                _ if f.starts_with("ph_") => {
                    let mods = self.mods;
                    if let Some(fl) = crate::phonetab::field(&mut self.st, f) {
                        App::edit_text(fl, e, &mods);
                    }
                }
                _ => {
                    let mods = self.mods;
                    let field = match f {
                        "set_search" => {
                            self.st.stab_scroll = 0;
                            self.st.sscroll = (0, self.st.stab);
                            &mut self.st.set_search
                        }
                        "dial" => {
                            self.st.sscroll = (0, self.st.stab);
                            match self.st.dial_pick.as_mut() {
                                Some(p) => &mut p.q,
                                None => return,
                            }
                        }
                        "log_q" => {
                            self.st.sscroll = (0, self.st.stab);
                            &mut self.st.logs.q
                        }
                        "flow" => &mut self.st.flow_field,
                        "hex" => &mut self.st.hex,
                        "shot_dir" => &mut self.st.shot_field,
                        "rec_dir" => &mut self.st.rec_field,
                        "shelf_dir" => &mut self.st.shelf_field,
                        "float_apps" => &mut self.st.float_field,
                        "cast_hide" => &mut self.st.cast_field,
                        "solid_apps" => &mut self.st.solid_field,
                        "win_hex" => &mut self.st.win_hex,
                        "key_cmd" => &mut self.st.keys.cmd,
                        "game_apps" => &mut self.st.game_field,
                        "night_geo" => &mut self.st.geo_field,
                        "weather_city" => &mut self.st.weather_field,
                        "bak_label" => &mut self.st.bak.label,
                        "ws_labels" => &mut self.st.bar_ed.labels,
                        "kb_layout" => &mut self.st.keys.lay,
                        "wifi" => &mut self.st.wifi_pass,
                        "w_pass" => match self.st.welcome.as_mut() {
                            Some(w) => &mut w.pass,
                            None => &mut self.st.wall_field,
                        },
                        _ => &mut self.st.wall_field,
                    };
                    // пароли (sudo первой настройки, Wi-Fi) — без копирования
                    if f == "w_pass" || f == "wifi" {
                        App::edit_field(field, e, &mods);
                    } else {
                        App::edit_text(field, e, &mods);
                    }
                }
            }
            self.dirty(&SKind::Modal);
            return;
        }
        // первая настройка: Enter и Tab — по шагам, Esc спрашивает о выходе; клавиши вкладок настроек не просачиваются
        if let Some(at) = self.st.welcome.as_ref().map(|w| w.step) {
            match e.keysym {
                // Esc спрашивает, а вопрос Esc и Enter просто убирают: случайно не закрыть
                Keysym::Escape => {
                    if self.st.welcome.as_ref().is_some_and(|w| w.ask) {
                        self.settings_click(&Act::WLeave(0));
                    } else {
                        self.welcome_ask();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let asking = self.st.welcome.as_ref().is_some_and(|w| w.ask);
                    self.settings_click(&if asking { Act::WLeave(0) } else { Act::WNext });
                }
                Keysym::Tab | Keysym::ISO_Left_Tab => {
                    let back = e.keysym == Keysym::ISO_Left_Tab || self.mods.shift;
                    self.settings_click(&if back { Act::WStep(at.saturating_sub(1)) } else { Act::WStep(at + 1) });
                }
                Keysym::Page_Down | Keysym::Page_Up => {
                    let page = (view_h(&self.st) - 40) / WHEEL;
                    self.settings_scroll(if e.keysym == Keysym::Page_Down { page } else { -page });
                }
                Keysym::Home => {
                    self.settings_scroll(-1000);
                }
                Keysym::End => {
                    self.settings_scroll(1000);
                }
                _ => {}
            }
            self.dirty(&SKind::Modal);
            return;
        }
        match e.keysym {
            Keysym::Escape => {
                if !self.st.set_search.text.is_empty() {
                    self.search_close();
                } else if self.st.dial_pick.is_some() {
                    self.dial_close();
                } else {
                    self.close_modal();
                }
            }
            Keysym::slash => {
                self.st.field_focus = Some("set_search");
            }
            Keysym::f | Keysym::F if self.mods.ctrl => {
                self.st.field_focus = Some("set_search");
            }
            Keysym::Tab | Keysym::ISO_Left_Tab | Keysym::Down | Keysym::Up => {
                let back = e.keysym == Keysym::ISO_Left_Tab || e.keysym == Keysym::Up || self.mods.shift;
                let ids: Vec<&'static str> = tabs().filter(|t| show_tab(&self.st, t.id, false)).map(|t| t.id).collect();
                if ids.is_empty() {
                    return;
                }
                let n = ids.len();
                self.st.stab = match ids.iter().position(|x| *x == self.st.stab) {
                    Some(i) => ids[if back { (i + n - 1) % n } else { (i + 1) % n }],
                    None => ids[if back { n - 1 } else { 0 }],
                };
                self.st.wifi_target.clear();
                self.st.wifi_pass.wipe();
                self.tab_probe();
            }
            // листать вкладку: страница, начало, конец
            Keysym::Page_Down | Keysym::Page_Up => {
                let page = (view_h(&self.st) - 40) / WHEEL;
                self.settings_scroll(if e.keysym == Keysym::Page_Down { page } else { -page });
            }
            Keysym::Home => {
                self.settings_scroll(-1000);
            }
            Keysym::End => {
                self.settings_scroll(1000);
            }
            _ => {}
        }
        if self.st.modal == Some(Modal::Settings) {
            self.dirty(&SKind::Modal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// бегунок: схваченный не прыгает, щелчок по дорожке ставит его под курсор, края — до упора
    #[test]
    fn the_scroll_thumb_follows_the_pointer() {
        let (h, view, full) = (500, 500, 1500);
        assert_eq!(thumb(h, view, full, 400), (166, 133));
        // нажали и не сдвинули: прокрутка та же (с точностью до пикселя бегунка)
        assert!((thumb_drag(h, view, full, 400, 150.0, 150.0) - 400).abs() <= 3);
        assert_eq!(thumb_drag(h, view, full, 400, 150.0, 5000.0), 1000);
        assert_eq!(thumb_drag(h, view, full, 400, 150.0, -5000.0), 0);
        // мимо бегунка: его середина встаёт под курсор
        let at = thumb_drag(h, view, full, 0, 400.0, 400.0);
        let (th, ty) = thumb(h, view, full, at);
        assert!((ty + th / 2 - 400).abs() <= 1, "{ty}");
        // листать нечего и сдвиг за концом — без деления на ноль и вылета за дорожку
        assert_eq!(thumb_drag(h, 500, 300, 0, 10.0, 90.0), 0);
        let (th, ty) = thumb(h, view, full, 9999);
        assert_eq!(th + ty, h);
    }

    /// размер окна: обычный, свой, экран меньше окна (1080p с масштабом 2)
    #[test]
    fn the_window_size_fits_the_screen_and_sticks_to_the_usual() {
        let mut s = crate::config::Settings::default();
        assert_eq!(size(&s, (1920, 1080)), SIZE);
        assert_eq!(size(&s, (960, 540)), (860, 516));
        (s.settings_w, s.settings_h) = (1300, 900);
        assert_eq!(size(&s, (3840, 2160)), (1300, 900));
        assert_eq!(size(&s, (1280, 720)), (1264, 696));
        assert_eq!(stretch(866, SIZE.0, MIN.0, 1900), 860);
        assert_eq!(stretch(1001, SIZE.0, MIN.0, 1900), 1000);
        assert_eq!(stretch(10, SIZE.0, SIZE.0, 1900), SIZE.0);
        assert_eq!(stretch(5000, SIZE.0, MIN.0, 1391), 1390);
        (s.settings_w, s.settings_h) = (5, 99999);
        s.sanitize();
        assert_eq!((s.settings_w, s.settings_h), (860, 1600));
    }
}
