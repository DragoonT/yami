// Командная строка: `yami <команда>` (ссылка ~/.local/bin/yami → yami-shell) и то же самое
// через `yami-shell <команда>`. Без команды `yami` печатает справку, а `yami-shell` запускает
// шелл (так его зовёт niri). Справка — в цветах палитры, на языке шелла; NO_COLOR — без цвета.
// Команды для настроек — cli.rs, проверка системы — doctor.rs, обновления — update.rs.
// i18n: inline pairs

use crate::config::Settings;
use std::io::IsTerminal;

/// раскраска терминала: акцент палитры (truecolor), тусклый, жирный, итоги проверок
pub struct Sty {
    on: bool,
    acc: (u8, u8, u8),
}

impl Sty {
    pub fn new(s: &Settings) -> Sty {
        let on = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() && std::env::var("TERM").map(|t| t != "dumb").unwrap_or(true);
        let a = s.accent_rgb();
        Sty { on, acc: ((a >> 16) as u8, (a >> 8) as u8, a as u8) }
    }
    fn wrap(&self, code: &str, s: &str) -> String {
        if self.on {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }
    pub fn acc(&self, s: &str) -> String {
        self.wrap(&format!("38;2;{};{};{}", self.acc.0, self.acc.1, self.acc.2), s)
    }
    pub fn head(&self, s: &str) -> String {
        self.wrap(&format!("1;38;2;{};{};{}", self.acc.0, self.acc.1, self.acc.2), s)
    }
    pub fn bold(&self, s: &str) -> String {
        self.wrap("1", s)
    }
    pub fn dim(&self, s: &str) -> String {
        self.wrap("2", s)
    }
    pub fn ok(&self, s: &str) -> String {
        self.wrap("32", s)
    }
    pub fn warn(&self, s: &str) -> String {
        self.wrap("33", s)
    }
    pub fn bad(&self, s: &str) -> String {
        self.wrap("31", s)
    }
    /// цветной квадратик (образец палитры)
    pub fn swatch(&self, rgb: u32) -> String {
        if self.on {
            format!("\x1b[38;2;{};{};{}m██\x1b[0m", (rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
        } else {
            String::new()
        }
    }
    /// «▪ заголовок» и строки «  имя   что делает»
    pub fn section(&self, name: &str) {
        println!("\n {} {}", self.acc("▪"), self.head(&name.to_uppercase()));
    }
    pub fn row(&self, cmd: &str, what: &str) {
        // длинная команда — на своей строке, описание под ней в той же колонке
        let n = cmd.chars().count();
        if n >= 24 {
            println!("   {}\n   {}{}", self.bold(cmd), " ".repeat(24), self.dim(what));
        } else {
            println!("   {}{}{}", self.bold(cmd), " ".repeat(24 - n), self.dim(what));
        }
    }
}

fn banner(y: &Sty) {
    println!();
    println!(" {} {}  {}", y.acc("▚▞"), y.head(&format!("YAMI {}", env!("CARGO_PKG_VERSION"))), y.dim(&crate::tf!("пиксельный рабочий стол для {}", "pixel desktop for {}", "desktop em pixel para {}", crate::comp::name(crate::comp::running()))));
}

fn help(y: &Sty, me: &str) {
    banner(y);
    println!("\n {}  {me} {} {}", y.dim(&crate::tf!("как", "usage", "uso")), y.acc(&crate::tf!("<команда>", "<command>", "<comando>")), y.dim(&crate::tf!("[аргументы]", "[args]", "[argumentos]")));
    y.section(&crate::tf!("сеанс", "session", "sessão"));
    y.row("open <panel>", &crate::tf!("launcher clipboard settings[:вкладка] power lock screenshot …", "launcher clipboard settings[:tab] power lock screenshot …", "launcher clipboard settings[:tab] power lock screenshot …"));
    y.row("msg <cmd>", &crate::tf!("прямая команда шеллу (yami help msg)", "a raw command to the running shell (yami help msg)", "um comando direto para o shell em execução (yami help msg)"));
    y.row("setup [step]", &crate::tf!("первая настройка заново: язык, вид, бар, клавиши, niri, модули (шаг: modules, niri…)", "the first-run setup again: language, look, bar, keys, niri, modules (step: modules, niri…)", "a configuração inicial de novo: idioma, visual, barra, atalhos, niri, módulos (passo: modules, niri…)"));
    y.row("restart", &crate::tf!("перезапустить шелл (подождёт, если играешь)", "restart the shell (waits while you play)", "reiniciar o shell (aguarda enquanto você joga)"));
    y.row("status", &crate::tf!("что работает: шелл, портал, niri, службы D-Bus", "what is running: shell, portal, niri, D-Bus services", "o que está em execução: shell, portal, niri e serviços D-Bus"));
    y.row("run", &crate::tf!("запустить шелл (так делает niri)", "run the shell (niri does this)", "iniciar o shell (o niri faz isso)"));
    y.section(&crate::tf!("вид", "look", "visual"));
    y.row("palette [name|#hex]", &crate::tf!("палитры или сменить: blood ash sakura …", "list palettes or switch: blood ash sakura …", "listar paletas ou trocar: blood ash sakura …"));
    y.row("palette show | export NAME", &crate::tf!("все цвета палитры с HEX; сохранить её как тему", "every colour of the palette with its hex; keep it as a theme", "todas as cores da paleta com o hex; guardá-la como tema"));
    y.row("wallpaper [path]", &crate::tf!("свои обои; без пути — пиксельные из палитры", "own picture; no path: the palette's pixel art", "imagem personalizada; sem caminho: pixel art da paleta"));
    y.row("icons [name|auto|add path]", &crate::tf!("наборы значков: список, сменить, поставить свой из архива или папки", "icon sets: list, switch, install your own from an archive or a folder", "conjuntos de ícones: listar, trocar, instalar o seu de um arquivo ou pasta"));
    y.row("cursor [name|size N|add path]", &crate::tf!("курсоры: yami, любой установленный, system; размер; свой набор", "cursors: yami, any installed one, system; size; your own set", "cursores: yami, qualquer instalado, system; tamanho; o seu conjunto"));
    y.section(&crate::tf!("настройки", "config", "configuração"));
    y.row("theme export | import FILE|URL", &crate::tf!("тема одним файлом: поделиться и поставить чужую (только вид)", "a theme as one file: share yours, apply others' (the look only)", "um tema em um arquivo: compartilhe o seu e aplique outros (apenas a aparência)"));
    y.row("theme save | list | apply NAME", &crate::tf!("свои темы: сохранить вид, список, применить (remove — удалить)", "your themes: keep the look, list, apply (remove deletes)", "seus temas: salvar o visual, listar e aplicar (remove exclui)"));
    y.row("backup [save [LABEL] | restore FILE]", &crate::tf!("резервные копии всех настроек: список, снять, вернуть (сама — раз в сутки)", "backups of every setting: list, take one, restore (one a day by itself)", "cópias de todas as configurações: listar, salvar, restaurar (uma por dia sozinha)"));
    y.row("templates [force NAME]", &crate::tf!("свои шаблоны: отрисовать и показать, что вышло (force — перезаписать изменённый руками)", "your templates: render them and show what came out (force overwrites one changed by hand)", "seus modelos: renderizar e mostrar o resultado (force sobrescreve um alterado à mão)"));
    y.row("export | import FILE", &crate::tf!("все настройки одним файлом: переезд на новую систему", "every setting as one file: move to a new system", "todas as configurações num arquivo: migrar para outro sistema"));
    y.row("config …", &crate::tf!("все настройки: list get set reset check path kdl files split merge", "every setting: list get set reset check path kdl files split merge", "todas as configurações: list get set reset check path kdl files split merge"));
    y.row("binds …", &crate::tf!("клавиши: list print write", "keybindings: list print write", "atalhos: list print write"));
    y.row("outside [off]", &crate::tf!("что yami пишет в чужие конфиги; off — отпустить всё", "what yami writes into configs of others; off lets go of all of it", "o que o yami escreve em configurações alheias; off solta tudo"));
    y.row("niri [connect|disconnect]", &crate::tf!("часть yami в конфиге niri: подключить одной строкой, убрать, состояние", "yami in niri's config: connect with one line, take out, status", "o yami na configuração do niri: conectar com uma linha, remover, estado"));
    y.row("hypr [connect|disconnect]", &crate::tf!("часть yami в конфиге Hyprland: подключить одной строкой, убрать, состояние", "yami in Hyprland's config: connect with one line, take out, status", "o yami na configuração do Hyprland: conectar com uma linha, remover, estado"));
    y.section(&crate::tf!("обслуживание", "maintenance", "manutenção"));
    y.row("update [check]", &crate::tf!("что нового в репозитории", "what is new upstream", "novidades no projeto original"));
    y.row("update apply", &crate::tf!("собрать и поставить новое (прежнее — в откат)", "build and install it (the old one is kept)", "compilar e instalar (a versão anterior é preservada)"));
    y.row("update rollback", &crate::tf!("вернуть то, что было до обновления", "go back to what was there before", "voltar ao que havia antes"));
    y.row("update status | log", &crate::tf!("что стоит, откуда, последний лог", "what is installed, from where, the last log", "o que está instalado, de onde veio e o último registro"));
    y.row("doctor", &crate::tf!("проверить зависимости и службы, сказать, чего нет", "check dependencies and services, say what is missing", "verificar dependências e serviços e informar o que falta"));
    y.row("doctor games", &crate::tf!("ntsync, gamemode, MangoHud: что есть и как добавить", "ntsync, gamemode, MangoHud: what is there, how to add it", "ntsync, gamemode e MangoHud: o que há e como adicionar"));
    y.row("ocr FILE", &crate::tf!("текст с картинки (как «текст» на скриншоте)", "text from an image (like «text» in screenshots)", "texto de uma imagem (como «texto» nas capturas de tela)"));
    y.row("log [-f] [--source X] [--level L]", &crate::tf!("общий журнал: шелл, службы, модули, композитор (debug on — подробно)", "the common log: shell, services, modules, compositor (debug on for details)", "o registro comum: shell, serviços, módulos, compositor (debug on para detalhes)"));
    y.row("report [-o FILE]", &crate::tf!("архив для issue: версии, doctor, журнал, конфиги без секретов", "an archive for an issue: versions, doctor, journal, configs without secrets", "um arquivo para relatar problemas: versões, diagnóstico, registros e configurações sem segredos"));
    y.row("login sync", &crate::tf!("отдать экрану входа вид шелла сейчас (шелл делает это сам)", "give the login screen the shell's look now (the shell does it by itself)", "dar agora à tela de login a aparência do shell (o shell faz isso sozinho)"));
    y.row("login status | log", &crate::tf!("экран входа: стоит ли, как прошёл последний запуск, его журнал", "the login screen: installed or not, how its last start went, its log", "a tela de login: instalada ou não, como foi a última inicialização, o log"));
    y.row("login preview", &crate::tf!("экран входа поверх стола (пароль yami или Esc)", "the login screen over the desktop (password yami or Esc)", "a tela de login sobre a área de trabalho (senha yami ou Esc)"));
    y.row("clean [--dry-run] [--all]", &crate::tf!("убрать кеш сборки: исходники yami-niri и target шелла (--all — ещё миниатюры и кеши)", "remove the build cache: yami-niri sources and the shell's target (--all also drops thumbnails and caches)", "remover o cache de compilação: código-fonte do yami-niri e target do shell (--all também remove miniaturas e caches)"));
    y.row("uninstall [--dry-run]", &crate::tf!("удалить yami и вернуть конфиги (настройки в ~/.config/yami останутся)", "remove yami and restore configs (settings in ~/.config/yami stay)", "remover o yami e restaurar configurações (as configurações em ~/.config/yami ficam)"));
    y.row("version", &crate::tf!("версии всех частей", "versions of every part", "versões de cada componente"));
    y.row("shot …", &crate::tf!("панели в PNG без Wayland (разработка)", "panels to PNG without Wayland (development)", "painéis em PNG sem Wayland (desenvolvimento)"));
    println!("\n {} {}", y.dim(&crate::tf!("подробнее:", "more:", "mais:")), y.dim(&crate::tf!("yami help <команда> · docs/CONFIG.md · NO_COLOR=1 — без цвета", "yami help <command> · docs/CONFIG.md · NO_COLOR=1 for plain output", "yami help <comando> · docs/CONFIG.md · NO_COLOR=1 para saída sem cores")));
    println!();
}

fn help_msg(y: &Sty) {
    y.section(&crate::tf!("команды шеллу", "shell commands", "comandos do shell"));
    for (c, ru, en) in [
        ("launcher | clipboard | emoji", "программы / буфер обмена / эмодзи", "apps / clipboard / emoji picker"),
        ("launcher TEXT", "программы с набранным текстом: ?настройка, /файл, >команда", "apps with the text typed in: ?setting, /file, >command"),
        ("settings [tab]", "настройки (на вкладке)", "settings (on a tab)"),
        ("power | lock", "питание / заблокировать", "power menu / lock"),
        ("screenshot [area|window|screen] [s]", "скриншот, задержка в секундах", "screenshot, delay in seconds"),
        ("record [area|window|screen] [gif|webm|mp4]", "запись экрана; ещё раз — стоп", "record the screen; again to stop"),
        ("record stop|pause|cancel", "остановить запись, пауза, выбросить её", "stop the recording, pause it, throw it away"),
        ("shelf [FILE…]", "сжать, сменить формат, собрать в архив", "compress files, change their format, pack them"),
        (&format!("popup {}", crate::popups::KINDS.join("|")), "всплывашка бара", "a bar popup"),
        ("bar | edit | stacking | desk-icons", "бар / правка виджетов / режим «стол» / значки стола", "bar / edit widgets / desk mode / desktop icons"),
        ("minimize | maximize | restore", "свернуть / развернуть / вернуть окно", "minimize / maximize / restore a window"),
        ("wallpaper [path] | maskedit | curtain [on|off]", "обои / обвести объект для часов / шторка", "wallpaper / trace depth-clock subject / privacy curtain"),
        ("cast-hide", "щелчком по окну спрятать программу из трансляций (или вернуть)", "click a window to hide its app from screen sharing (or show it again)"),
        ("walls", "выбор обоев: картинки папки обоев", "wallpaper picker: the wallpaper folder's pictures"),
        ("media play-pause|next|previous|player", "плееру, что в баре; player — другой плеер", "to the player shown in the bar; player switches to another one"),
        ("profile", "следующий профиль питания", "next power profile"),
        ("night | autorotate", "ночной свет / автоповорот экрана", "night light / auto-rotate screen"),
        ("touchpad on|off", "OSD состояния тачпада", "touchpad status OSD"),
        ("caffeine [on|off|toggle|30m]", "не засыпать (caffeine)", "stay awake (caffeine)"),
        ("control", "центр управления", "control center"),
        ("timer 10m [TEXT] | off", "таймер: 10m, 1h30m, 1:30; off — снять все", "a timer: 10m, 1h30m, 1:30; off drops them all"),
        ("pick-color", "пипетка: цвет точки экрана — в буфер", "colour picker: a point of the screen into the clipboard"),
        ("bright up|down|+N|-N|N", "яркость: экран ноутбука, иначе монитор по DDC/CI", "brightness: the laptop screen, else a monitor over DDC/CI"),
        ("reload | restart | quit", "перечитать настройки / перезапуск / выход", "reload settings / restart / quit"),
        ("ping", "жив ли шелл: ответит pong", "is the shell alive: answers pong"),
    ] {
        y.row(c, crate::i18n::select(ru, en));
    }
    println!();
}

fn help_open(y: &Sty) {
    y.section(&crate::tf!("что открыть", "what to open", "o que abrir"));
    y.row("launcher clipboard emoji power walls", "");
    y.row("settings[:tab]", &crate::settings::tabs().map(|t| t.id).collect::<Vec<_>>().join(" "));
    y.row("screenshot[:area|window|screen]", "");
    y.row(&crate::popups::KINDS.join(" "), &crate::tf!("всплывашки бара", "bar popups", "painéis da barra"));
    println!();
}

fn help_update(y: &Sty) {
    y.section(&crate::tf!("обновления", "updates", "atualizações"));
    y.row("update [check] [--json]", &crate::tf!("проверить обновления и подписи (--json — для скриптов)", "check for updates and signatures (--json for scripts)", "verificar atualizações e assinaturas (--json para scripts)"));
    y.row("update apply [flags]", &crate::tf!("поставить обновление: --dry-run, --from-source, --prebuilt [DIR|URL], --prebuilt-only, --only LIST", "install update: --dry-run, --from-source, --prebuilt [DIR|URL], --prebuilt-only, --only LIST", "instalar atualização: --dry-run, --from-source, --prebuilt [DIR|URL], --prebuilt-only, --only LIST"));
    y.row("update diff [X.Y.Z]", &crate::tf!("список коммитов и изменившихся модулей до обновления", "commits and changed modules before updating", "commits e módulos alterados antes de atualizar"));
    y.row("update verify [--json]", &crate::tf!("проверить ключи, подпись установленной версии, бинари и снимки", "verify signing keys, installed signature, binaries and snapshots", "verificar chaves, assinatura instalada, binários e pontos de restauração"));
    y.row("update rollback [SNAP]", &crate::tf!("вернуть последнюю или выбранную точку отката (сразу)", "restore the latest or chosen rollback point (instant)", "restaurar o ponto de restauração mais recente ou escolhido (instantâneo)"));
    y.row("update snapshot [create|prune]", &crate::tf!("снять точку отката вручную или очистить старые", "create a manual rollback point or prune old ones", "criar um ponto de restauração manual ou limpar os antigos"));
    y.row("update snapshots", &crate::tf!("точки отката: хранятся три последние", "the rollback points: the last three are kept", "os pontos de restauração: os três últimos são mantidos"));
    y.row("update list", &crate::tf!("выпуски, на которые можно перейти, и их подписи", "releases you can switch to and their signatures", "versões disponíveis para troca e suas assinaturas"));
    y.row("update to X.Y.Z [flags]", &crate::tf!("перейти на выбранный подписанный выпуск (вкл. пререлизы)", "switch to the chosen signed release (incl. prereleases)", "mudar para a versão assinada escolhida (incl. pré-lançamentos)"));
    y.row("update skip [VER|clear]", &crate::tf!("пропустить уведомление о версии или сбросить пропуск", "skip update notification for a version or clear it", "ignorar notificação de uma versão ou limpar"));
    y.row("update cancel", &crate::tf!("отменить идущее обновление", "cancel a running update", "cancelar uma atualização em andamento"));
    y.row("update status [--json]", &crate::tf!("версия, коммит, канал, способ, подписи, автооткат", "version, commit, channel, mode, signatures, auto-rollback", "versão, commit, canal, modo, assinaturas e reversão automática"));
    y.row("update log", &crate::tf!("лог последнего обновления", "the log of the last update", "registro da última atualização"));
    y.row("update need [--run]", &crate::tf!("пакеты, которых не хватает новым функциям: одна команда (--run — поставить)", "packages new features miss: one command (--run installs them)", "pacotes que faltam para as novidades: um comando (--run instala)"));
    println!("\n   {}", y.dim(&crate::tf!("канал (release|beta|main), способ (auto|prebuilt|source), подписи: настройки → обновления", "channel (release|beta|main), mode (auto|prebuilt|source), signatures: settings → updates", "canal (release|beta|main), modo (auto|prebuilt|source), assinaturas: configurações → atualizações")));
    println!();
}

/// команда шеллу понятна ему (App::ipc): опечатка — ошибка здесь, а не молчаливое «ok»
pub fn msg_ok(cmd: &str) -> bool {
    let mut w = cmd.split_whitespace();
    let head = w.next().unwrap_or("");
    let one = |w: &mut std::str::SplitWhitespace| w.next().is_none();
    match head {
        // лаунчер с набранным текстом: любые слова
        "launcher" => true,
        "clipboard" | "emoji" | "power" | "lock" | "bar" | "stacking" | "win-drag" | "minimize" | "maximize" | "restore" | "desk-icons" | "edit" | "reload" | "quit" | "ping" | "restart" | "profile" | "night" | "autorotate" | "walls" | "cast-hide" | "control" | "pick-color" => one(&mut w),
        "timer" => crate::timer::valid(cmd["timer".len()..].trim()),
        "touchpad" => w.next().is_some_and(|a| matches!(a, "on" | "off" | "1" | "0" | "true" | "false")) && one(&mut w),
        // яркость: up, down, +N, -N, N (проценты, «%» можно)
        "bright" => w.next().is_some_and(|a| matches!(a, "up" | "down") || a.trim_end_matches('%').trim_start_matches(['+', '-']).parse::<u32>().is_ok_and(|n| n <= 100)) && one(&mut w),
        "settings" => w.next().is_none_or(|t| crate::settings::find(t).is_some()) && one(&mut w),
        "welcome" => w.next().is_none_or(crate::welcome::has_step) && one(&mut w),
        "popup" => w.next().is_some_and(|k| crate::popups::KINDS.contains(&k)) && one(&mut w),
        "screenshot" => w.next().is_none_or(|m| matches!(m, "area" | "window" | "screen")) && w.next().is_none_or(|d| d.parse::<u32>().is_ok()) && one(&mut w),
        "record" => crate::recmod::argv(cmd).is_some(),
        "recording" => one(&mut w),
        "shelf" => true,
        "fireworks" => one(&mut w),
        "curtain" => w.next().is_none_or(|a| matches!(a, "on" | "off" | "toggle")) && one(&mut w),
        "caffeine" => w.next().is_none_or(|a| matches!(a, "on" | "off" | "toggle") || a.strip_suffix('m').unwrap_or(a).parse::<u32>().is_ok_and(|m| m > 0 && m <= 1440)) && one(&mut w),
        "media" => w.next().is_some_and(|a| matches!(a, "play-pause" | "play" | "pause" | "stop" | "next" | "previous" | "player")) && one(&mut w),
        // путь к картинке (с пробелами) или пусто — пиксельные из палитры
        "wallpaper" => true,
        "wallpaper-output" => w.next().is_some(),
        h => h.starts_with("update-"),
    }
}

/// шелл не отвечает — понятная ошибка вместо молчания (код 1: клавиша яркости тогда берёт brightnessctl)
fn send(y: &Sty, cmd: &str) -> i32 {
    if crate::ipc::send(cmd) {
        0
    } else {
        eprintln!(" {} {}", y.bad("✕"), crate::tf!("шелл не запущен (yami run или войди в свой сеанс)", "the shell is not running (yami run, or log into your session)", "o shell não está em execução (yami run ou entre na sua sessão)"));
        1
    }
}

/// `msg shelf ФАЙЛ…`: пути считаются от папки, где набрана команда, и едут адресами
fn shelf(y: &Sty, files: &[&str]) -> i32 {
    let mut l = vec![];
    for f in files {
        match std::path::absolute(f).ok().filter(|p| std::fs::symlink_metadata(p).is_ok()) {
            Some(p) => l.push(p),
            None => {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("нет такого файла: {}", "no such file: {}", "arquivo inexistente: {}", f));
                return 2;
            }
        }
    }
    crate::shelf::wire(&l).iter().map(|c| send(y, c)).find(|rc| *rc != 0).unwrap_or(0)
}

fn open(y: &Sty, what: &str) -> i32 {
    let (a, b) = what.split_once(':').unwrap_or((what, ""));
    let cmd = match a {
        "launcher" | "clipboard" | "emoji" | "power" | "lock" | "walls" => a.to_string(),
        "settings" if b.is_empty() => "settings".into(),
        "settings" if crate::settings::find(b).is_some() => format!("settings {b}"),
        "settings" => {
            eprintln!(" {} {}", y.bad("✕"), crate::tf!("нет такой вкладки: {} (yami help open)", "no such tab: {} (yami help open)", "aba inexistente: {} (yami help open)", b));
            return 2;
        }
        "screenshot" if b.is_empty() || matches!(b, "area" | "window" | "screen") => format!("screenshot {}", if b.is_empty() { "area" } else { b }),
        "screenshot" => {
            help_open(y);
            return 2;
        }
        k if crate::popups::KINDS.contains(&k) => format!("popup {a}"),
        _ => {
            help_open(y);
            return 2;
        }
    };
    send(y, &cmd)
}

fn palette(y: &Sty, args: &[&str]) -> i32 {
    let mut s = Settings::load();
    match args.first() {
        None => {
            y.section(&crate::tf!("палитры", "palettes", "paletas"));
            let cur = s.accent_rgb();
            for p in crate::theme::PRESETS {
                let mark = if p.accent == cur { y.acc("●") } else { " ".into() };
                let name = if crate::i18n::translated() { p.id.to_string() } else { format!("{} · {}", p.id, p.name) }; // i18n-ok: preset names are Russian data
                println!("   {mark} {} {}  {}", y.swatch(p.accent), y.bold(&format!("{:<8}", p.id)), y.dim(&format!("#{:06x}  {name}", p.accent)));
            }
            if s.wall_accent {
                println!("   {} {} {}  {}", y.acc("●"), y.swatch(cur), y.bold(&format!("{:<8}", "wallpaper")), y.dim(&crate::tf!("#{:06x}  из обоев", "#{:06x}  from the wallpaper", "#{:06x}  do papel de parede", cur)));
            } else if crate::theme::PRESETS.iter().all(|p| p.accent != cur) {
                println!("   {} {} {}", y.acc("●"), y.swatch(cur), y.bold(&format!("#{cur:06x}")));
            }
            println!("\n   {}\n", y.dim(&crate::tf!("сменить: yami palette ash  ·  свой цвет: yami palette '#3a9fd0'  ·  из обоев: yami palette wallpaper", "switch: yami palette ash  ·  own colour: yami palette '#3a9fd0'  ·  from the wallpaper: yami palette wallpaper", "trocar: yami palette ash  ·  cor personalizada: yami palette '#3a9fd0'  ·  do papel de parede: yami palette wallpaper")));
            0
        }
        Some(&"show") => {
            // палитра как она есть (#31): все цвета palette.json с именами и HEX — то, что получают
            // программы и свои шаблоны ({{имя}})
            let p = crate::config::state_dir().join("palette.json");
            let Some(m) = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v.as_object().cloned()) else {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("палитры ещё нет: её пишет шелл", "no palette yet: the shell writes it", "ainda não há paleta: o shell a grava"));
                return 1;
            };
            y.section(&crate::tf!("палитра", "palette", "paleta"));
            for (k, v) in &m {
                let Some(h) = v.as_str().filter(|h| h.starts_with('#')) else { continue };
                let rgb = crate::theme::parse_hex(h).unwrap_or(0);
                println!("   {} {}  {}", y.swatch(rgb), y.bold(&format!("{k:<14}")), y.dim(h));
            }
            println!("\n   {}\n", y.dim(&crate::tf!("в шаблонах: {{{{имя}}}} · сохранить как тему: yami palette export ИМЯ", "in templates: {{{{name}}}} · keep as a theme: yami palette export NAME", "nos modelos: {{{{nome}}}} · guardar como tema: yami palette export NOME")));
            0
        }
        Some(&"export") => crate::bundle::run(y, "theme-save", &args[1..]),
        Some(&"wallpaper") => {
            // акцент из обоев (#26): его достаёт шелл, когда перечитает настройки, и пересчитывает с каждой новой картинкой
            s.wall_accent = true;
            if crate::config::save_preserving_unknown(&s).is_err() {
                return 1;
            }
            println!(" {} {}", y.bold("wallpaper"), y.dim(&crate::tf!("— палитра пойдёт за обоями", "— the palette follows the wallpaper", "— a paleta acompanha o papel de parede")));
            0
        }
        Some(v) => {
            if crate::theme::parse_hex(v).is_some() {
                s.accent = v.to_string();
            } else if let Some(p) = crate::theme::PRESETS.iter().find(|p| p.id == *v) {
                s.palette = p.id.into();
                s.accent.clear();
            } else {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("нет такой палитры: {} (yami palette — список)", "no such palette: {} (yami palette lists them)", "paleta inexistente: {} (yami palette lista as opções)", v));
                return 2;
            }
            // выбрана руками: обои больше не перекрашивают
            s.wall_accent = false;
            if crate::config::save_preserving_unknown(&s).is_err() {
                return 1;
            }
            println!(" {} {} {}", y.swatch(s.accent_rgb()), y.bold(v), y.dim(&crate::tf!("— шелл перекрасит всё сам", "— the shell recolours everything itself", "— o shell recolore tudo automaticamente")));
            0
        }
    }
}

fn version(y: &Sty) -> i32 {
    let st = crate::update::installed();
    let out = |c: &str| std::process::Command::new(c).arg("--version").output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    banner(y);
    println!();
    let row = |k: &str, v: String| println!("   {}{}", y.dim(&format!("{k:<14}")), v);
    let commit: String = st.commit.chars().take(8).collect();
    row("yami", format!("{}{}", if st.version.is_empty() { env!("CARGO_PKG_VERSION") } else { &st.version }, if commit.is_empty() { String::new() } else { format!("  {}", y.dim(&commit)) }));
    row("yami-shell", env!("CARGO_PKG_VERSION").into());
    for b in ["yami-files", "yami-view", "yami-play", "yami-shot", "yami-agents", "yami-greet"] {
        // каждое из них ставится по выбору (компоненты установщика): нет — не беда
        row(b, out(b).map(|v| v.split_whitespace().last().unwrap_or("").to_string()).unwrap_or_else(|| y.dim(&crate::tf!("не установлен", "not installed", "não instalado"))));
    }
    row("niri", out("niri").unwrap_or_else(|| y.warn(&crate::tf!("не найден", "not found", "não encontrado"))));
    row(&crate::tf!("канал", "channel", "canal"), Settings::load().update_channel);
    row(&crate::tf!("источник", "source", "origem"), crate::update::short_repo(&st.repo));
    println!();
    0
}

fn status(y: &Sty) -> i32 {
    banner(y);
    crate::doctor::status(y);
    println!();
    0
}

fn restart(y: &Sty, force: bool) -> i32 {
    if !force && crate::lock::is_locked_now() {
        eprintln!(" {} {}", y.warn("!"), crate::tf!("экран заблокирован — не перезапускаю (yami restart --force)", "screen is locked: not restarting (yami restart --force)", "a tela está bloqueada: sem reiniciar (yami restart --force)"));
        return 3;
    }
    if !force && crate::niri::game_focused() {
        eprintln!(" {} {}", y.warn("!"), crate::tf!("в фокусе игра — не перезапускаю (yami restart --force)", "a game has focus: not restarting (yami restart --force)", "um jogo está em foco: sem reiniciar (yami restart --force)"));
        return 3;
    }
    send(y, "restart")
}

fn parse_apply_opts(set: &Settings, raw: &[&str]) -> crate::update::ApplyOpts {
    let mut opts = crate::update::ApplyOpts::from_settings(set);
    let mut idx = 0;
    while idx < raw.len() {
        match raw[idx] {
            "--from-source" => {
                opts.from_source = true;
                opts.prebuilt_only = false;
            }
            "--prebuilt-only" => {
                opts.prebuilt_only = true;
                opts.from_source = false;
            }
            "--dry-run" => opts.dry_run = true,
            "--prebuilt" => {
                if let Some(next) = raw.get(idx + 1).filter(|a| !a.starts_with('-')) {
                    opts.prebuilt = Some((*next).to_string());
                    idx += 1;
                } else {
                    opts.prebuilt_only = true;
                    opts.from_source = false;
                }
            }
            "--only" => {
                if let Some(next) = raw.get(idx + 1).filter(|a| !a.starts_with('-')) {
                    opts.only = Some((*next).to_string());
                    idx += 1;
                }
            }
            _ => {}
        }
        idx += 1;
    }
    opts
}

fn update(y: &Sty, args: &[&str]) -> i32 {
    if !crate::update::enabled() {
        eprintln!("{}", crate::update::managed_message());
        return 1;
    }
    let set = Settings::load();
    let notify = args.contains(&"--notify");
    let json = args.contains(&"--json");
    let raw = args;
    // собираем позиционные аргументы, пропуская значения флагов --prebuilt / --only / --components
    let mut pos: Vec<&str> = vec![];
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(*a, "--only" | "--components") {
            skip_next = true;
            continue;
        }
        if *a == "--prebuilt" {
            // --prebuilt может быть с аргументом или без; если следующий не флаг, считаем значением
            continue;
        }
        if !a.starts_with('-') {
            pos.push(*a);
        }
    }
    // если --prebuilt шёл со значением (не флагом), убираем его из pos
    if let Some(pi) = raw.iter().position(|a| *a == "--prebuilt") {
        if let Some(val) = raw.get(pi + 1).filter(|a| !a.starts_with('-')) {
            if let Some(k) = pos.iter().position(|x| x == val) {
                pos.remove(k);
            }
        }
    }
    let args = pos;
    match args.first().copied().unwrap_or("check") {
        "check" => {
            if !json {
                println!(" {} {}", y.acc("▪"), crate::tf!("проверяю {}…", "checking {}…", "verificando {}…", crate::update::short_repo(&crate::update::installed().repo)));
            }
            let i = crate::update::check(&set);
            let _ = crate::ipc::send("update-reload");
            if json {
                println!("{}", serde_json::to_string_pretty(&i).unwrap_or_default());
                return if i.err.is_empty() { 0 } else { 1 };
            }
            if !i.err.is_empty() {
                eprintln!(" {} {}", y.bad("✕"), i.err);
                return 1;
            }
            if i.reference.is_empty() {
                println!(" {} {}", y.ok("✓"), crate::tf!("выпусков ещё нет; всё новое в main: yami config set updateChannel main", "no releases yet; everything new on main: yami config set updateChannel main", "ainda sem versões publicadas; novidades na main: yami config set updateChannel main"));
                return 0;
            }
            if !i.available {
                println!(" {} {}", y.ok("✓"), crate::tf!("всё свежее ({})", "up to date ({})", "atualizado ({})", i.latest));
                return 0;
            }
            println!(" {} {}  {}", y.head(&crate::tf!("доступно {}", "{} is available", "{} está disponível", i.latest)), y.dim(&i.reference), crate::update::sig_text(&i.sig));
            if !i.modules_changed.is_empty() {
                println!("   {} {}: {}", y.dim("▸"), crate::tf!("модули", "modules", "módulos"), i.modules_changed.join(", "));
            }
            for n in i.notes() {
                println!("   {} {}", y.acc("·"), n);
            }
            if !i.sig_ok(&set.update_verify) {
                println!(" {} {}", y.warn("!"), crate::tf!("подпись не проходит правило «{}» — ставить не буду", "the signature fails the «{}» rule: it will not be installed", "a assinatura não atende à regra «{}»: não será instalado", set.update_verify));
            } else {
                println!("\n   {}", y.dim(&crate::tf!("поставить: yami update apply (план: --dry-run, коммиты: yami update diff)", "install: yami update apply (plan: --dry-run, commits: yami update diff)", "instalar: yami update apply (plano: --dry-run, commits: yami update diff)")));
            }
            0
        }
        "apply" => {
            let opts = parse_apply_opts(&set, raw);
            let r = crate::update::apply_with(&set, opts);
            let (ok, text) = match &r {
                Ok(t) => (true, t.clone()),
                Err(e) => (false, e.clone()),
            };
            if notify {
                let _ = crate::ipc::send(&format!("update-done {} {text}", if ok { "ok" } else { "fail" }));
            }
            if ok {
                println!(" {} {text}", y.ok("✓"));
                0
            } else {
                eprintln!(" {} {text}", y.bad("✕"));
                1
            }
        }
        "diff" => match crate::update::commit_diff(&set, args.get(1).copied()) {
            Ok((from, to, commits, mods)) => {
                y.section(&format!("{from} → {to}"));
                if !mods.is_empty() {
                    println!("   {} {}: {}\n", y.acc("▸"), crate::tf!("обновятся модули", "modules updated", "módulos atualizados"), mods.join(", "));
                }
                if commits.is_empty() {
                    println!("   {}", y.dim(&crate::tf!("новых коммитов нет", "no new commits", "sem novos commits")));
                } else {
                    for c in &commits {
                        println!("   {c}");
                    }
                }
                println!();
                0
            }
            Err(e) => {
                eprintln!(" {} {e}", y.bad("✕"));
                1
            }
        },
        "verify" => {
            let rep = crate::update::verify_install(&set);
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                return if rep.ok { 0 } else { 1 };
            }
            y.section(&crate::tf!("проверка целостности", "integrity check", "verificação de integridade"));
            for c in &rep.checks {
                let mark = if c.ok { y.ok("✓") } else { y.bad("✕") };
                println!("   {mark} {:<24} {}", c.name, y.dim(&c.detail));
            }
            println!();
            if rep.ok { 0 } else { 1 }
        }
        "cancel" => match crate::update::cancel() {
            Ok(t) => {
                let _ = crate::ipc::send(&format!("update-done fail {t}"));
                println!(" {} {t}", y.ok("✓"));
                0
            }
            Err(e) => {
                eprintln!(" {} {e}", y.bad("✕"));
                1
            }
        },
        "skip" => {
            let mut s = set;
            match args.get(1).copied() {
                Some("clear") | Some("none") | Some("off") => {
                    s.update_skip.clear();
                    if crate::config::save_preserving_unknown(&s).is_err() {
                        return 1;
                    }
                    let _ = crate::ipc::send("reload");
                    println!(" {} {}", y.ok("✓"), crate::tf!("пропуск версии сброшен", "skipped version cleared", "versão ignorada limpa"));
                    0
                }
                Some(v) => {
                    s.update_skip = v.trim_start_matches('v').to_string();
                    if crate::config::save_preserving_unknown(&s).is_err() {
                        return 1;
                    }
                    let _ = crate::ipc::send("reload");
                    println!(" {} {}", y.ok("✓"), crate::tf!("уведомления для {} скрыты", "notifications for {} hidden", "notificações para {} ocultas", s.update_skip));
                    0
                }
                None => {
                    if let Some(i) = crate::update::last().filter(|i| i.available && !i.latest.is_empty()) {
                        s.update_skip = i.latest;
                        if crate::config::save_preserving_unknown(&s).is_err() {
                            return 1;
                        }
                        let _ = crate::ipc::send("reload");
                        println!(" {} {}", y.ok("✓"), crate::tf!("уведомления для {} скрыты", "notifications for {} hidden", "notificações para {} ocultas", s.update_skip));
                    } else if s.update_skip.is_empty() {
                        println!("   {}", y.dim(&crate::tf!("пропущенной версии нет", "no version skipped", "nenhuma versão ignorada")));
                    } else {
                        println!("   {}: {} (yami update skip clear)", crate::tf!("пропущено", "skipped", "ignorado"), s.update_skip);
                    }
                    0
                }
            }
        }
        "snapshot" => match args.get(1).copied().unwrap_or("create") {
            "create" | "new" => match crate::update::snapshot_create() {
                Ok(name) => {
                    println!(" {} {}", y.ok("✓"), crate::tf!("снимок создан: {}", "snapshot created: {}", "ponto criado: {}", name));
                    0
                }
                Err(e) => {
                    eprintln!(" {} {e}", y.bad("✕"));
                    1
                }
            },
            "prune" => {
                let keep = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3);
                let n = crate::update::snapshot_prune(keep);
                println!(" {} {}", y.ok("✓"), crate::tf!("удалено снимков: {}", "removed snapshots: {}", "pontos removidos: {}", n));
                0
            }
            _ => {
                eprintln!(" {} yami update snapshot [create|prune [N]]", y.bad("✕"));
                2
            }
        },
        "rollback" => match crate::update::rollback_to(args.get(1).copied()) {
            Ok(t) => {
                if notify {
                    let _ = crate::ipc::send(&format!("update-done ok {t}"));
                }
                println!(" {} {t}", y.ok("✓"));
                0
            }
            Err(e) => {
                if notify {
                    let _ = crate::ipc::send(&format!("update-done fail {e}"));
                }
                eprintln!(" {} {e}", y.bad("✕"));
                1
            }
        },
        "snapshots" => {
            y.section(&crate::tf!("точки отката", "rollback points", "pontos de restauração"));
            let list = crate::update::snapshots();
            for (i, (d, v)) in list.iter().enumerate() {
                let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let hint = if i == 0 { format!("{v} · yami update rollback") } else { format!("{v} · yami update rollback {}", i + 1) };
                println!("   {} {} {}", y.dim(&format!("#{}", i + 1)), y.acc(&format!("{name:<18}")), y.dim(&hint));
            }
            if list.is_empty() {
                println!("   {}", y.dim(&crate::tf!("пока нет: точка появляется перед обновлением (или: yami update snapshot create)", "none yet: one is made before an update (or: yami update snapshot create)", "ainda nenhum: criado ao atualizar (ou: yami update snapshot create)")));
            }
            println!();
            0
        }
        "list" => {
            let i = crate::update::check(&set);
            if !i.err.is_empty() {
                eprintln!(" {} {}", y.bad("✕"), i.err);
                return 1;
            }
            let cur = crate::update::installed().version;
            y.section(&crate::tf!("выпуски", "releases", "versões"));
            if let Some(p) = crate::update::prev_version() {
                println!("   {} {}", y.acc(&format!("{:<10}", "previous")), y.dim(&crate::tf!("сборка до последнего обновления ({}) · yami update rollback", "the build before the last update ({}) · yami update rollback", "a compilação anterior à última atualização ({}) · yami update rollback", p)));
            }
            for r in &i.releases {
                let mark = if r.version == cur { y.ok(&crate::tf!("стоит", "installed", "instalado")) } else if r.sig_ok(&set.update_verify) { y.dim(&format!("yami update to {}", r.version)) } else { y.bad(&crate::tf!("не ставится", "will not install", "não será instalado")) };
                println!("   {:<10} {}  {}", r.tag, crate::update::sig_text(&r.sig), mark);
            }
            if i.releases.is_empty() {
                println!("   {}", y.dim(&crate::tf!("выпусков ещё нет", "no releases yet", "ainda sem versões publicadas")));
            }
            println!();
            0
        }
        "to" => {
            let Some(want) = args.get(1) else {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("какую версию? yami update list", "which version? yami update list", "qual versão? yami update list"));
                return 2;
            };
            let opts = parse_apply_opts(&set, raw);
            let r = crate::update::install_tag_with(&set, want, opts);
            let (ok, text) = match &r {
                Ok(t) => (true, t.clone()),
                Err(e) => (false, e.clone()),
            };
            if notify {
                let _ = crate::ipc::send(&format!("update-done {} {text}", if ok { "ok" } else { "fail" }));
            }
            if ok {
                println!(" {} {text}", y.ok("✓"));
                0
            } else {
                eprintln!(" {} {text}", y.bad("✕"));
                1
            }
        }
        "status" => {
            let st = crate::update::installed();
            if json {
                let v = serde_json::json!({
                    "stamp": st,
                    "channel": set.update_channel,
                    "mode": set.update_mode,
                    "verify": set.update_verify,
                    "autoRollback": set.update_auto_rollback,
                    "skip": set.update_skip,
                    "prebuiltCapable": crate::update::prebuilt_capable(),
                    "snapshots": crate::update::snapshots().len(),
                });
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                return 0;
            }
            y.section(&crate::tf!("установлено", "installed", "instalado"));
            let row = |k: &str, v: &str| println!("   {}{}", y.dim(&format!("{k:<14}")), v);
            row(&crate::tf!("версия", "version", "versão"), if st.version.is_empty() { "?" } else { &st.version });
            row(&crate::tf!("коммит", "commit", "commit"), &format!("{}{}", st.commit, if st.dirty { crate::tf!(" (с правками)", " (with local edits)", " (com alterações locais)") } else { String::new() }));
            let repo_shown = if !set.update_repo.is_empty() { &set.update_repo } else if !st.repo.is_empty() { &st.repo } else { crate::update::REPO };
            row(&crate::tf!("источник", "source", "origem"), repo_shown);
            row(&crate::tf!("канал", "channel", "canal"), &set.update_channel);
            row(&crate::tf!("способ", "mode", "modo"), &set.update_mode);
            row(&crate::tf!("подписи", "signatures", "assinaturas"), &set.update_verify);
            row(&crate::tf!("автооткат", "auto-rollback", "auto-reversão"), if set.update_auto_rollback { "on" } else { "off" });
            if !set.update_skip.is_empty() {
                row(&crate::tf!("пропущено", "skipped", "ignorado"), &set.update_skip);
            }
            row(&crate::tf!("клон", "clone", "clonar"), &crate::update::clone_dir().display().to_string());
            row(&crate::tf!("части", "components", "componentes"), &st.components);
            println!();
            0
        }
        "log" => match std::fs::read_to_string(crate::update::log_path()) {
            Ok(t) => {
                print!("{t}");
                0
            }
            Err(_) => {
                println!("{}", crate::tf!("обновлений ещё не было", "no update yet", "ainda sem atualização"));
                0
            }
        },
        "need" => crate::need::cli(y, raw),
        "stamp" => {
            // установщик и tools/deploy.sh: `update stamp DIR [--components "core apps …"]`
            let all: Vec<String> = std::env::args().collect();
            let dir = args.get(1).map(std::path::PathBuf::from).unwrap_or_else(|| ".".into());
            let comp = all.iter().position(|a| a == "--components").and_then(|i| all.get(i + 1)).cloned().unwrap_or_default();
            match crate::update::stamp(&dir, &comp) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        _ => {
            help_update(y);
            2
        }
    }
}

/// `yami uninstall [--user] [--dry-run] [--yes] [--force]`
fn uninstall(y: &Sty, args: &[&str]) -> i32 {
    let dry = args.contains(&"--dry-run");
    let yes = args.contains(&"--yes") || args.contains(&"-y");
    let user_only = args.contains(&"--user");
    let force = args.contains(&"--force");
    if !force && crate::lock::is_locked_now() {
        eprintln!(" {} {}", y.warn("!"), crate::tf!("экран заблокирован — не удаляю (yami uninstall --force)", "screen is locked: refusing to uninstall (yami uninstall --force)", "a tela está bloqueada: sem desinstalar (yami uninstall --force)"));
        return 3;
    }
    if !crate::update::enabled() {
        println!(" {} {}", y.warn("!"), crate::tf!("yami поставлен пакетным менеджером — удаляй бинари через него (pacman/dnf/apt/Nix).", "yami is managed by your package manager: remove its packages through it (pacman/dnf/apt/Nix).", "o yami é gerenciado pelo seu gerenciador de pacotes: remova os pacotes por ele (pacman/dnf/apt/Nix)."));
        if !user_only {
            println!("   {}", y.dim(&crate::tf!("чтобы убрать пользовательские конфиги и перекраску: yami uninstall --user", "to clean user configs and app restyling: yami uninstall --user", "para limpar configurações e temas do usuário: yami uninstall --user")));
            return 0;
        }
    } else {
        let script = crate::wizinst::source_dir().join("install.sh");
        if script.is_file() {
            let mut cmd = std::process::Command::new("bash");
            cmd.arg(&script).arg("--uninstall");
            if dry {
                cmd.arg("--dry-run");
            }
            if yes {
                cmd.arg("--yes");
            }
            if user_only {
                cmd.arg("--no-sudo");
            }
            if force {
                cmd.arg("--force");
            }
            return cmd.status().map(|s| s.code().unwrap_or(1)).unwrap_or(1);
        }
    }
    // встроенная очистка пользовательских файлов (когда install.sh уже удалён или пакетный --user)
    if dry {
        println!(" {} {}", y.acc("▪"), crate::tf!("--dry-run: отключение niri/Hyprland, откат перекраски (recolor --revert), очистка ~/.config/yami/{{niri,hypr}} и кэша", "--dry-run: disconnect niri/Hyprland, revert restyling (recolor --revert), clean ~/.config/yami/{{niri,hypr}} and cache", "--dry-run: desconectar niri/Hyprland, reverter temas (recolor --revert), limpar ~/.config/yami/{{niri,hypr}} e cache"));
        return 0;
    }
    if !yes {
        if !std::io::stdin().is_terminal() {
            eprintln!(" {} {}", y.bad("✕"), crate::tf!("нужен терминал или --yes", "a terminal or --yes is needed", "é necessário um terminal ou --yes"));
            return 2;
        }
        eprint!(" {} {} [y/N] ", y.warn("!"), crate::tf!("Убрать yami и его правки конфигов? Настройки в ~/.config/yami останутся.", "Remove yami and its config edits? Settings in ~/.config/yami stay.", "Remover o yami e suas edições de configuração? As configurações em ~/.config/yami ficam."));
        let mut ans = String::new();
        let _ = std::io::stdin().read_line(&mut ans);
        if !ans.trim().chars().next().is_some_and(|c| matches!(c.to_lowercase().next(), Some('y' | 'д' | 's'))) {
            println!(" {}", crate::tf!("отменено", "cancelled", "cancelado"));
            return 0;
        }
    }
    let Some(_lock) = crate::upinstall::lock() else {
        eprintln!("{}", crate::tf!("другая установка или обновление уже выполняется", "another install or update is in progress", "há outra instalação ou atualização em andamento"));
        return 1;
    };
    let _ = crate::niricfg::disconnect();
    let _ = crate::hyprcfg::disconnect();
    let _ = crate::recolor_apps::revert(&crate::recolor::Cx::new());
    let _ = crate::ipc::send("quit");
    let cfg = yami_px::paths::config_dir();
    let data = yami_px::paths::data_dir();
    let state = crate::config::state_dir();
    let cache = yami_px::paths::cache_dir().join("yami");
    let _ = std::fs::remove_dir_all(cfg.join("yami/niri"));
    let _ = std::fs::remove_dir_all(cfg.join("yami/hypr"));
    let _ = std::fs::remove_file(cfg.join("fontconfig/conf.d/50-yami-pixel.conf"));
    crate::portals::remove_ours();
    if crate::update::enabled() {
        let bin = yami_px::paths::home().join(".local/bin");
        for b in ["yami", "yami-shell", "yami-agents", "yami-files", "yami-view", "yami-play", "yami-shot", "yami-connect", "yami-setup"] {
            let _ = std::fs::remove_file(bin.join(b));
        }
        let _ = std::fs::remove_dir_all(data.join("yami/modules"));
        let _ = std::fs::remove_dir_all(data.join("yami/src"));
        let _ = std::fs::remove_dir_all(data.join("fonts/yami"));
        if let Ok(rd) = std::fs::read_dir(&cache) {
            for e in rd.flatten().filter(|e| !matches!(e.file_name().to_str(), Some("update.lock" | "niri-src"))) {
                let p = e.path();
                let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
            }
        }
        if let Ok(rd) = std::fs::read_dir(&state) {
            for e in rd.flatten() {
                let name = e.file_name();
                let keep = name == "counted"
                    || name == "login-dm"
                    || name.to_str().is_some_and(|n| n.starts_with("before-import-") && n.ends_with(".json"));
                if !keep {
                    let p = e.path();
                    let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
                }
            }
        }
    }
    println!(" {} {}", y.ok("✓"), crate::tf!("готово. настройки остались в {}", "done. settings are kept in {}", "concluído. as configurações ficam em {}", yami_px::paths::pretty(&cfg.join("yami"))));
    0
}

/// разбор команды; as_yami — вызвали как `yami` (без команды — справка, а не запуск шелла)
pub fn run(args: &[String], me: &str) -> i32 {
    // перекраска — отдельная работа: настройки разбирает сама, справка и цвета ей не нужны
    if args.first().map(String::as_str) == Some("recolor") {
        return crate::recolor::run(&args[1..]);
    }
    let set = Settings::load();
    crate::i18n::set(&set.lang);
    let y = Sty::new(&set);
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    // `… | head` не должен падать с паникой
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    match a.first().copied() {
        None | Some("help") | Some("-h") | Some("--help") => {
            match a.get(1).copied() {
                Some("msg") => help_msg(&y),
                Some("open") => help_open(&y),
                Some("update") => help_update(&y),
                Some("config") | Some("binds") => {
                    let _ = crate::cli::config(&["help".to_string()]);
                }
                _ => help(&y, me),
            }
            0
        }
        Some("run") => {
            crate::app::run();
            0
        }
        // запись автозапуска из пакета (/etc/xdg/autostart): первый вход, когда конфиг niri шелл ещё
        // не запускает. Подключённый конфиг запускает его сам — в цикле, который переживёт падение
        Some("autostart") => {
            let started = match crate::comp::running() {
                crate::comp::Comp::Hyprland => crate::hyprcfg::status().connected,
                crate::comp::Comp::Niri => crate::niricfg::status().connected,
                // sway и прочие wlroots не подключаются одной строкой — автозапуск пакета должен запускать шелл
                crate::comp::Comp::Sway | crate::comp::Comp::Other => false,
            };
            if !started {
                crate::app::run();
            }
            0
        }
        Some("--version") | Some("-V") => {
            println!("yami-shell {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("version") => version(&y),
        Some("msg") if a.get(1) == Some(&"shelf") && a.len() > 2 => shelf(&y, &a[2..]),
        Some("msg") => {
            let cmd = a[1..].join(" ");
            if cmd.is_empty() {
                help_msg(&y);
                return 2;
            }
            if !msg_ok(&cmd) {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("шелл не знает такой команды: {} (yami help msg)", "the shell has no such command: {} (yami help msg)", "o shell não tem esse comando: {} (yami help msg)", cmd));
                return 2;
            }
            let rc = send(&y, &cmd);
            // проверка «жив ли шелл» (#27): ответ словом, а не тишиной
            if rc == 0 && cmd == "ping" {
                println!("pong");
            }
            rc
        }
        Some("open") => match a.get(1) {
            Some(w) => open(&y, w),
            None => {
                help_open(&y);
                2
            }
        },
        Some("restart") => restart(&y, a.contains(&"--force")),
        Some("status") => status(&y),
        Some("doctor") if a.get(1) == Some(&"games") => crate::gameboost::doctor(&y),
        Some("doctor") => crate::doctor::run(&y),
        Some("report") => crate::report::run(&y, &a[1..]),
        Some("log" | "logs") => crate::logs::run(&y, &a[1..]),
        // первая настройка — окно самого шелла: язык, вид, бар, клавиши, niri, модули
        Some("setup") => match a.get(1) {
            None => send(&y, "welcome"),
            Some(s) if crate::welcome::has_step(s) => send(&y, &format!("welcome {s}")),
            Some(s) => {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("нет такого шага: {} (hello, style, wall, bar, niri, modules, done)", "no such step: {} (hello, style, wall, bar, niri, modules, done)", "passo inexistente: {} (hello, style, wall, bar, niri, modules, done)", s));
                2
            }
        },
        // распознавание живёт в модуле yami-shot
        Some("ocr") => match std::process::Command::new("yami-shot").arg("ocr").args(&a[1..]).status() {
            Ok(s) => s.code().unwrap_or(1),
            Err(_) => {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("нужен модуль yami-shot", "the yami-shot module is needed", "o módulo yami-shot é necessário"));
                1
            }
        },
        Some("theme") => match a.get(1) {
            Some(&w @ ("export" | "import" | "save" | "list" | "apply" | "remove")) => crate::bundle::run(&y, &format!("theme-{w}"), &a[2..]),
            _ => crate::bundle::run(&y, "", &[]),
        },
        Some("templates") => crate::restyle::cli(&y, &a[1..]),
        Some("backup") => crate::backups::cli(&y, &a[1..]),
        Some("icons") => crate::iconsets::cli(&y, false, &a[1..]),
        Some("cursor") => crate::iconsets::cli(&y, true, &a[1..]),
        Some("export") => crate::bundle::run(&y, "export", &a[1..]),
        Some("import") => crate::bundle::run(&y, "import", &a[1..]),
        Some("clean") => crate::clean::run(&y, &a[1..]),
        Some("uninstall") => uninstall(&y, &a[1..]),
        Some("login") => crate::login::cli(&a[1..]),
        Some("palette") => palette(&y, &a[1..]),
        Some("wallpaper") => {
            // своя картинка монитора: yami wallpaper --output DP-2 [путь]
            let (out, rest) = match (a.get(1).copied(), a.get(2)) {
                (Some("--output"), Some(o)) => (Some(o.to_string()), &a[3..]),
                _ => (None, &a[1..]),
            };
            // шелл живёт в другой папке: путь — абсолютный
            let p = rest.join(" ");
            let p = if p.is_empty() { p } else { std::fs::canonicalize(&p).map(|x| x.display().to_string()).unwrap_or(p) };
            send(&y, &match out {
                Some(o) => format!("wallpaper-output {o} {p}").trim().to_string(),
                None => format!("wallpaper {p}").trim().to_string(),
            })
        }
        Some("update") => update(&y, &a[1..]),
        Some("cutout") => crate::cutout::cli(&a[1..]),
        Some("shot") => crate::shot::run(&args[1..]),
        Some("config") => crate::cli::config(&args[1..]),
        Some("binds") => crate::cli::binds(&args[1..]),
        Some("outside") => crate::outside::cli(&y, &a[1..]),
        Some("niri") => crate::niricfg::cli(&y, &a[1..]),
        Some("hypr" | "hyprland") => crate::hyprcfg::cli(&y, &a[1..]),
        Some(c) => {
            eprintln!(" {} {}", y.bad("✕"), crate::tf!("нет такой команды: {} (yami help)", "no such command: {} (yami help)", "comando inexistente: {} (yami help)", c));
            2
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn msg_commands() {
        for ok in ["launcher", "popup cal", "popup media", "screenshot window 3", "screenshot", "settings keys", "wallpaper /a b.png", "wallpaper", "curtain on", "update-progress 1/3 x", "night", "launcher ?keys", "launcher /a b"] {
            assert!(super::msg_ok(ok), "{ok}");
        }
        for bad in ["cal", "popup foo", "screenshot win", "settings nope", "clipboard now", "curtain maybe", ""] {
            assert!(!super::msg_ok(bad), "{bad}");
        }
        // каждая команда, что вешается на клавиши, шеллу понятна
        for b in crate::keys::BINDS {
            if let Some(i) = b.act.find("\"msg\"") {
                let cmd: Vec<&str> = b.act[i + 5..].split('"').filter(|s| !s.trim().is_empty() && s.trim() != ";").collect();
                let cmd = cmd.join(" ");
                assert!(super::msg_ok(cmd.trim_end_matches(';').trim()), "{}: {cmd}", b.id);
            }
        }
    }
}
