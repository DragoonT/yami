// Настройки: рисование простых вкладок (цвет, виджеты, вид, система, док, окна, скриншоты,
// о программе). Вкладки побольше — в своих файлах (bartab, fonttab, games, keys, displays,
// agents, updtab, wall); клики всех вкладок — setclick.rs.

use crate::app::State;
use crate::font::{self, PX};
use crate::gfx::{BoxStyle, C, R};
use crate::settings::{num_btn, opt_btn, title};
use crate::theme::{parse_hex, PRESETS, WHITE};
use crate::ui::{Act, Cur, Tone, Ui};
use crate::widgets::{self, name_of, ALIGNS, ANIMS, CLOCK_STYLES, COLORS, KINDS, PLATE_SHADOWS, PLATE_SHAPES, PLATE_TONES, SIZES, SOURCES, STYLES};

pub(crate) fn tab_color(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let mut y = title(ui, b.x, b.y, b.w, "палитра");
    // по пять в ряд: имя влезает на любом языке
    let cw = (b.w - 4 * 8) / 5;
    for (i, p) in PRESETS.iter().enumerate() {
        let r = R::new(b.x + i as i32 % 5 * (cw + 8), y + i as i32 / 5 * 60, cw, 52);
        let sel = s.accent.is_empty() && s.palette == p.id;
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if sel { t.selection } else { t.surface }, if sel { t.ember } else if hov { t.red } else { t.border }).bevel(true).shadow(2));
        let sw = R::new(r.x + 8, r.y + 7, r.w - 16, 18);
        let c = C(0xff000000 | p.accent);
        ui.cv.pxbox(sw, &BoxStyle::new(c, c.lerp(WHITE, 0.3)).bevel(true));
        ui.text_center(PX, R::new(r.x, r.y + 28, r.w, 20), p.name, if sel { t.text_hi } else { t.text_dim });
        ui.zone(r, Act::SPreset(i), Cur::Pointer);
    }
    y += PRESETS.len().div_ceil(5) as i32 * 60 + 10;
    // палитра из обоев (#26): акцент из картинки, от него фон, панели, рамки и 16 цветов терминала;
    // та же галочка, что во вкладке «обои», пресет её снимает
    let ph = if s.wall_skwd && s.wall_skwd_colors { "палитру ведёт skwd-wall" } else { "акцент из картинки, с новыми обоями — заново" };
    ui.toggle(R::new(b.x, y, b.w, 40), "палитра из обоев", ph, s.wall_accent, Act::SWall("accent"));
    y += 50;
    // схема (#31): какой тон картинки брать и насколько его довести
    if s.wall_accent && !(s.wall_skwd && s.wall_skwd_colors) {
        let name = crate::wall::SCHEMES.iter().find(|x| x.0 == s.wall_scheme).map_or("тональная", |x| x.1);
        opt_btn(ui, R::new(b.x, y, b.w, 26), "схема палитры из обоев", name, Act::SWall("scheme"));
        y += 34;
    }
    y = title(ui, b.x, y, b.w, "свой цвет");
    let ok = parse_hex(&st.hex.text).is_some();
    let focused = st.field_focus == Some("hex");
    ui.field(R::new(b.x, y, 200, 30), &st.hex, "#rrggbb", focused, false, Act::SField("hex"));
    if let Some(h) = parse_hex(&st.hex.text) {
        let c = C(0xff000000 | h);
        ui.cv.pxbox(R::new(b.x + 210, y, 30, 30), &BoxStyle::new(c, t.border).bevel(true));
    }
    ui.button(R::new(b.x + 250, y + 2, 110, 26), "применить", "check", Tone::Primary, false, ok, Act::SCycle("hex_apply"));
    ui.text_in(PX, R::new(b.x + 370, y, b.w - 370, 30), if s.wall_accent { "сейчас: из обоев" } else if s.accent.is_empty() { "сейчас: пресет" } else { "сейчас: свой" }, t.text_faint);
    y += 36;
    // #33: при палитре из обоев свой цвет без этой строки казался бы пропавшим
    if s.wall_accent {
        ui.text_in(PX, R::new(b.x, y, b.w, 18), "свой цвет или пресет снимут палитру из обоев", t.text_faint);
        y += 22;
    }
    y += 10;
    y = title(ui, b.x, y, b.w, "оттенки");
    // по два ползунка в ряд: цвет фона слева, прозрачность справа
    let hw = (b.w - 24) / 2;
    let (lx, rx) = (b.x, b.x + hw + 24);
    let pct = |v: f32| format!("{:.0}%", v * 100.0);
    ui.slider(R::new(lx, y, hw, 40), "насыщенность фона", s.tint / 2.0, &format!("{:.1}", s.tint), 12, Act::SSlider("tint", 0.0, 2.0, 20));
    ui.slider(R::new(rx, y, hw, 40), "плотность панелей", (s.glass - 0.15) / 0.85, &pct(s.glass), 12, Act::SSlider("glass", 0.15, 1.0, 17));
    y += 50;
    ui.slider(R::new(lx, y, hw, 40), "яркость панелей", s.lift, &pct(s.lift), 12, Act::SSlider("lift", 0.0, 1.0, 20));
    ui.slider(R::new(rx, y, hw, 40), "карточки и графики", (s.inner - 0.2) / 0.8, &pct(s.inner), 12, Act::SSlider("inner", 0.2, 1.0, 16));
    y += 50;
    ui.slider(R::new(lx, y, hw, 40), "затемнение под меню", s.dim / 0.8, &pct(s.dim), 12, Act::SSlider("dim", 0.0, 0.8, 16));
    // тема: тёмная или светлая — та же палитра, весь райс вместе с шеллом
    ui.text_in(PX, R::new(rx, y, hw, 20), "тема", t.text);
    let bw = (hw - 8) / 2;
    ui.button(R::new(rx, y + 20, bw, 24), "тёмная", "moon", Tone::Plain, !s.light, true, Act::SCycle("theme_dark"));
    ui.button(R::new(rx + bw + 8, y + 20, bw, 24), "светлая", "sun", Tone::Plain, s.light, true, Act::SCycle("theme_light"));
    y += 54;
    // образец
    let r = R::new(b.x, y, b.w, (b.bottom() - y).min(70));
    if r.h > 30 {
        ui.cv.pxbox(r, &BoxStyle::new(t.glass_panel(), t.border));
        let mut x = r.x + 10;
        for c in [t.bg, t.panel, t.surface, t.surface_hi, t.border, t.dim, t.blood, t.red, t.glow, t.ember, t.text_dim, t.text] {
            ui.cv.pxbox(R::new(x, r.y + 10, 26, r.h - 20), &BoxStyle::new(c, t.border));
            x += 32;
        }
    }
}

/// чужие программы в цветах палитры (themeApps, #17): по умолчанию выключены — каждую выбирает
/// пользователь; выключенную yami не трогает (у подключённых через include/import строка уходит)
pub(crate) fn tab_apps(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let mut y = crate::fonttab::terminal_panel(ui, st, b);
    y = title(ui, b.x, y, b.w, "программы в цветах палитры");
    // быстрые границы yami: не трогать чужое / только базовые / все + откат правок
    let w4 = (b.w - 18) / 4;
    let apps_n = s.theme_apps.len();
    ui.button(R::new(b.x, y, w4, 26), "только шелл", "shield", Tone::Plain, apps_n == 0, true, Act::SCycle("restyle_none"));
    ui.button(R::new(b.x + w4 + 6, y, w4, 26), "базовые", "drop", Tone::Plain, apps_n > 0 && apps_n <= 4, true, Act::SCycle("restyle_basic"));
    ui.button(R::new(b.x + (w4 + 6) * 2, y, w4, 26), "все", "spark", Tone::Plain, apps_n > 4, true, Act::SCycle("restyle_all"));
    ui.button(R::new(b.x + (w4 + 6) * 3, y, w4, 26), "откатить чужое", "reboot", Tone::Danger, false, true, Act::SCycle("theme_revert"));
    y += 36;
    for (i, (id, name, hint)) in crate::config::THEME_APPS.iter().enumerate() {
        let on = s.theme_apps.iter().any(|a| a == id);
        let x = if i % 2 == 0 { b.x } else { b.x + half + 20 };
        ui.toggle(R::new(x, y, half, 40), name, hint, on, Act::SThemeApp(id));
        if i % 2 == 1 {
            y += 46;
        }
    }
    if crate::config::THEME_APPS.len() % 2 == 1 {
        y += 46;
    }
    // #31: Nautilus и другие приложения libadwaita — в своём виде, остальной GTK — в палитре
    if s.theme_apps.iter().any(|a| a == "gtk") {
        ui.toggle(R::new(b.x, y, b.w, 40), "GTK 4 тоже", "libadwaita: Nautilus, приложения GNOME; выкл — их собственный вид", s.theme_gtk4, Act::SBool("theme_gtk4"));
        y += 46;
    }
    ui.wrap(PX, R::new(b.x, y, b.w, 40), "по умолчанию красится только сам шелл: чужие программы не трогаются, пока не включишь их здесь", t.text_faint, 2);
    y += 48;
    // свой конфиг fastfetch, своя палитра starship (#27): yami их не перезаписывает и говорит об этом
    for n in crate::restyle::app_notes(&st.restyle) {
        ui.wrap(PX, R::new(b.x, y, b.w, 40), &n, t.text_dim, 2);
        y += 40;
    }
    y += 6;
    y = title(ui, b.x, y, b.w, "свои шаблоны");
    let help = "файл в ~/.config/yami/templates — конфиг программы, где цвета записаны как {{accent}}, {{bg}}, {{text}}, {{color1}}… (.strip — без #, .rgb — r, g, b). Строка «yami-output: ~/путь» — куда писать, «yami-reload: USR1 программа» — кому сказать перечитать. Изменённый руками файл не перезаписывается, шаблон с неизвестным цветом не пишется; правка в папке шаблонов применяется сама.";
    ui.wrap(PX, R::new(b.x, y, b.w, 120), help, t.text_dim, 6);
    y += 124;
    ui.button(R::new(b.x, y, 220, 28), "папка шаблонов", "folder", Tone::Plain, false, true, Act::SCycle("templates_open"));
    ui.button(R::new(b.x + 230, y, 220, 28), "перекрасить сейчас", "reboot", Tone::Plain, false, true, Act::SCycle("theme_rerun"));
    y += 40;
    // что вышло у каждого шаблона в последний раз (restyle.json)
    y = crate::restyle::draw(ui, st, b, y);
    // готовые шаблоны (#31): вшиты в шелл, «добавить» кладёт копию к своим
    y = title(ui, b.x, y + 6, b.w, "готовые шаблоны");
    ui.wrap(PX, R::new(b.x, y, b.w, 40), "для программ, которых yami не знает: копия ляжет к твоим шаблонам, а программе нужна одна строка справа", t.text_dim, 2);
    y += 44;
    for (i, (file, name, hint, _)) in crate::catalog::ALL.iter().enumerate() {
        let have = st.restyle.tpls.iter().any(|tp| tp.file == *file);
        ui.cv.text_in(ui.f, PX, R::new(b.x, y, 110, 30), name, if have { t.text_dim } else { t.text });
        ui.cv.text_in(ui.f, PX, R::new(b.x + 116, y, b.w - 116 - 140, 30), hint, t.text_faint);
        ui.button(R::new(b.right() - 130, y + 2, 130, 26), if have { "добавлен" } else { "добавить" }, if have { "check" } else { "plus" }, Tone::Plain, have, !have, Act::STplAdd(i));
        y += 32;
    }
}

pub(crate) fn tab_themes(ui: &mut Ui, st: &State, b: R) {
    crate::themetab::tab(ui, st, b, b.w);
}

/// значки программ и курсор: вид, окраска, наборы
pub(crate) fn tab_icons(ui: &mut Ui, st: &State, b: R) {
    let mut y = crate::iconsets::draw_look(ui, st, b);
    y = title(ui, b.x, y, b.w, "наборы значков");
    y = crate::iconsets::draw_icons(ui, st, b, y);
    y = title(ui, b.x, y, b.w, "курсор");
    crate::iconsets::draw_cursors(ui, st, b, y);
}

pub(crate) fn tab_widgets(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let y0 = title(ui, b.x, b.y, b.w, "виджеты рабочего стола");
    // список слева
    let lw = 200;
    let mut y = y0;
    for w in &s.widgets {
        let r = R::new(b.x, y, lw, 28);
        let sel = st.sel_widget == w.id;
        ui.button(r, "", "", Tone::Ghost, sel, true, Act::SWidgetSel(w.id));
        if w.on {
            ui.cv.dot_mark(R::new(r.x + 8, r.cy() - 3, 6, 6), t.ok);
        } else {
            ui.cv.icon("eye_off", r.x + 4, r.cy() - 7, 2, t.text_faint);
        }
        let extra = if w.kind == "graph" { format!(" · {}", crate::i18n::tr(name_of(SOURCES, &w.source))) } else { String::new() };
        ui.text_in(PX, R::new(r.x + 22, r.y, r.w - 26, r.h), &format!("{}{}", crate::i18n::tr(name_of(KINDS, &w.kind)), extra), if sel { t.text_hi } else if w.on { t.text } else { t.text_faint });
        y += 30;
    }
    y += 8;
    ui.text_in(PX, R::new(b.x, y, lw, 20), "добавить:", t.text_dim);
    y += 22;
    let can_add = s.widgets.len() < 32;
    for (i, (k, n)) in KINDS.iter().enumerate() {
        let r = R::new(b.x + (i as i32 % 2) * (lw / 2 + 2), y + (i as i32 / 2) * 28, lw / 2 - 2, 24);
        ui.button(r, n, "", Tone::Plain, false, can_add, Act::SWidgetAdd(k));
    }
    // параметры справа
    let px = b.x + lw + 20;
    let pw = b.right() - px;
    let Some(w) = s.widgets.iter().find(|w| w.id == st.sel_widget) else {
        ui.text_in(PX, R::new(px, y0, pw, 20), "выбери виджет слева", t.text_faint);
        return;
    };
    let id = w.id;
    let mut y = y0;
    ui.toggle(R::new(px, y, pw, 26), "показывать", "", w.on, Act::SWidgetOpt(id, "on"));
    y += 34;
    let row = |ui: &mut Ui, y: &mut i32, label: &str, val: &str, key: &'static str| {
        opt_btn(ui, R::new(px, *y, pw, 26), label, val, Act::SWidgetOpt(id, key));
        *y += 30;
    };
    match w.kind.as_str() {
        "graph" => {
            row(ui, &mut y, "источник", name_of(SOURCES, &w.source), "source");
            row(ui, &mut y, "вид графика", name_of(STYLES, &w.style), "style");
            row(ui, &mut y, "анимация", name_of(ANIMS, &w.anim), "anim");
        }
        "net" => {
            row(ui, &mut y, "вид графика", name_of(STYLES, &w.style), "style");
            row(ui, &mut y, "анимация", name_of(ANIMS, &w.anim), "anim");
        }
        "media" | "scene" | "viz" => {
            if w.kind != "viz" {
                row(ui, &mut y, "расположение", name_of(widgets::layouts(&w.kind), widgets::layout(w)), "layout");
                row(ui, &mut y, "обложка", name_of(widgets::COVERS, &w.cover), "cover");
            }
            row(ui, &mut y, "визуализатор", name_of(crate::viz::STYLES, &w.style), "style");
            opt_btn(ui, R::new(px, y, pw, 26), "цвета, эффекты, текст песни", "музыка", Act::STab("music"));
            y += 30;
        }
        "clock" => {
            row(ui, &mut y, "циферблат", name_of(CLOCK_STYLES, &w.clock_style), "clock_style");
            // у стрелок цифр нет
            if w.clock_style != "analog" {
                opt_btn(ui, R::new(px, y, pw, 26), "шрифт", &crate::dialfont::label(id, &w.clock_font, false), Act::FPick(id));
                y += 30;
            }
            row(ui, &mut y, "слой", if w.depth_behind { "за объектом" } else { "спереди" }, "depth_behind");
            row(ui, &mut y, "выравнивание", name_of(ALIGNS, &w.align), "align");
        }
        "script" => {
            // имя файла — как есть, не переводится
            opt_btn(ui, R::new(px, y, pw, 26), "скрипт", if w.source.is_empty() { "—" } else { &w.source }, Act::SWidgetOpt(id, "source"));
            y += 30;
            if crate::plugins::scripts().is_empty() {
                ui.wrap(crate::font::PX, R::new(px, y, pw, 40), "положи исполняемый скрипт в ~/.config/yami/scripts (как модуль бара)", t.text_faint, 2);
                y += 40;
            }
        }
        _ => {}
    }
    row(ui, &mut y, "размер", name_of(SIZES, &w.size), "size");
    // своя ширина и высота в пикселях (плюс кнопка «авто» к пресету)
    let (cw, ch) = widgets::size_of(w);
    let custom_sz = w.w > 0 || w.h > 0;
    let sz_lbl = format!("{}×{}", cw - 4, ch - 4);
    ui.text_in(PX, R::new(px, y, 120, 26), &crate::tf!("свой: {}", "custom: {}", "tam.: {}", sz_lbl), t.text_dim);
    let mut sx = px + pw;
    if custom_sz {
        let aw = ui.w(PX, "авто") + 14;
        sx -= aw;
        ui.button(R::new(sx, y, aw, 24), "авто", "", Tone::Plain, false, true, Act::SWidgetOpt(id, "size_auto"));
        sx -= 6;
    }
    for (lbl, key) in [("H+", "h_plus"), ("H−", "h_minus"), ("W+", "w_plus"), ("W−", "w_minus")] {
        let bw = 34;
        sx -= bw;
        ui.button(R::new(sx, y, bw, 24), lbl, "", Tone::Plain, false, true, Act::SWidgetOpt(id, key));
        sx -= 4;
    }
    y += 30;
    let col_lbl = if crate::theme::parse_hex(&w.color).is_some() { w.color.as_str() } else { name_of(COLORS, &w.color) };
    row(ui, &mut y, "цвет", col_lbl, "color");
    row(ui, &mut y, "видимость", &format!("{}%", (w.opacity * 100.0).round() as i32), "opacity");
    y += 4;
    ui.toggle(R::new(px, y, if w.kind == "clock" { pw / 3 } else { pw / 2 }, 26), "подложка", "", w.frame, Act::SWidgetOpt(id, "frame"));
    if matches!(w.kind.as_str(), "graph" | "net" | "media" | "viz") {
        ui.toggle(R::new(px + pw / 2, y, pw / 2, 26), "подпись", "", w.label, Act::SWidgetOpt(id, "label"));
    }
    if w.kind == "clock" {
        ui.toggle(R::new(px + pw / 3, y, pw / 3, 26), "секунды", "", w.seconds, Act::SWidgetOpt(id, "seconds"));
        ui.toggle(R::new(px + pw * 2 / 3, y, pw / 3, 26), "дата", "", w.date, Act::SWidgetOpt(id, "date"));
    }
    y += 34;
    if w.frame {
        row(ui, &mut y, "форма", name_of(PLATE_SHAPES, &w.plate_shape), "plate_shape");
        row(ui, &mut y, "фон", name_of(PLATE_TONES, &w.plate_tone), "plate_tone");
        row(ui, &mut y, "тень", name_of(PLATE_SHADOWS, &w.plate_shadow), "plate_shadow");
    }
    y += 6;
    // живое превью графика
    if matches!(w.kind.as_str(), "graph" | "net") {
        let r = R::new(px, y, pw, 70);
        ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, t.border));
        let (ser, full) = if w.kind == "net" { (&st.sys.h_rx, st.sys.h_rx.max().max(65536.0)) } else { st.sys.series(&w.source) };
        let data: Vec<f32> = ser.tail(160).iter().map(|v| v / full).collect();
        widgets::graph(ui, r.inset(6), &data, &w.style, &w.anim, st.sys_phase(), widgets::color(&t, &w.color), None);
        y += 80;
    }
    let bw = (pw - 12) / 3;
    ui.button(R::new(px, y, bw, 28), "расставить", "drag", Tone::Primary, false, true, Act::SEdit);
    ui.button(R::new(px + bw + 6, y, bw, 28), "на место", "reboot", Tone::Plain, false, true, Act::SResetPos);
    ui.button(R::new(px + 2 * (bw + 6), y, bw, 28), "убрать", "trash", Tone::Danger, false, true, Act::SWidgetDel(id));
    y += 44;
    // для всех виджетов без подложки: читаемы на любых обоях
    y = title(ui, px, y, pw, "без подложки");
    ui.toggle(R::new(px, y, pw, 40), "в тон обоям", "на светлом — тёмный текст с тенью", s.widget_contrast, Act::SBool("widget_contrast"));
}

/// пиксельность одним ползунком: 0 — гладко, 1 — мягче, 2 — только yami, 3 — всё пиксельное (по умолчанию)
pub(crate) const PIXEL_LEVELS: [&str; 4] = ["гладко", "мягче", "только yami", "всё пиксельное"];

/// где сейчас ползунок пиксельности: по шрифтам, значкам и курсору (свои сочетания — ближайшее)
pub(crate) fn pixel_level(s: &crate::config::Settings) -> usize {
    let smooth = |f: &str| !f.is_empty() && !font::is_pixel_family(f);
    if smooth(&s.font_shell) {
        0
    } else if !s.icon_pixel || smooth(&s.font_files) || smooth(&s.font_view) {
        1
    } else if smooth(&s.font_ui) {
        2
    } else {
        3
    }
}

pub(crate) fn tab_look(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let half = (b.w - 20) / 2;
    // стиль — общий для шелла и всех модулей (style.json); свой у модуля — style.<модуль>.json
    let mut y = title(ui, b.x, b.y, b.w, "стиль всех модулей");
    style_pair(ui, st, R::new(b.x, y, b.w, 30));
    y += 38;
    opt_btn(ui, R::new(b.x, y, half, 26), "углы", corners_name(&s.corners), Act::SCycle("corners"));
    let rad = if s.radius < 0 { "как у стиля".to_string() } else { format!("{} px", s.radius) };
    opt_btn(ui, R::new(b.x + half + 20, y, half, 26), "радиус углов", &rad, Act::SCycle("radius"));
    y += 32;
    opt_btn(ui, R::new(b.x, y, half, 26), "тень", shadow_name(&s.shadow), Act::SCycle("shadow"));
    opt_btn(ui, R::new(b.x + half + 20, y, half, 26), "грань на кнопках", like_style(&s.style_bevel, &[("on", "есть"), ("off", "нет")]), Act::SCycle("style_bevel"));
    y += 32;
    opt_btn(ui, R::new(b.x, y, half, 26), "значки и детали", like_style(&s.style_icons, &[("pixel", "пиксельные"), ("line", "гладкие")]), Act::SCycle("style_icons"));
    let stroke = match s.style_stroke.as_str() { "thin" => "тонкие", "bold" => "толстые", _ => "обычные" };
    opt_btn(ui, R::new(b.x + half + 20, y, half, 26), "линии значков", stroke, Act::SCycle("style_stroke"));
    y += 32;
    opt_btn(ui, R::new(b.x, y, half, 26), "шкалы и ползунки", like_style(&s.style_gauges, &[("cells", "клетками"), ("solid", "сплошные")]), Act::SCycle("style_gauges"));
    y += 38;
    // пиксельность и лёгкий режим — первыми: их ищут, когда стиль надоел или стол тормозит
    y = title(ui, b.x, y, b.w, "пиксельность и нагрузка");
    if s.preset == "plain" {
        ui.toggle(R::new(b.x, y, half, 40), "значки программ пикселями", "рисунок по сетке, как в старой игре", s.icon_pixel, Act::SBool("icon_pixel"));
    } else {
        level_slider(ui, st, R::new(b.x, y, half, 40));
    }
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "лёгкий режим", "без размытия и анимаций", s.lite, Act::SBool("lite"));
    y += 48;
    // размытие рисует niri (ext-background-effect), каждый кадр
    ui.toggle(R::new(b.x, y, half, 26), "размытие под панелями", "", s.blur_shell, Act::SBool("blur_shell"));
    ui.toggle(R::new(b.x + half + 20, y, half, 26), "размытие под терминалами", "", s.blur_term, Act::SBool("blur_term"));
    y += 38;
    // анимации — своя вкладка (animtab.rs); развёртка — только шелл
    ui.toggle(R::new(b.x, y, b.w, 40), "строки развёртки", "эффект старого монитора на панелях шелла", s.scanlines, Act::SBool("scanlines"));
    y += 48;
    y = title(ui, b.x, y, b.w, "размеры окон шелла");
    num_btn(ui, R::new(b.x, y, half, 26), "программы и буфер: ширина", s.num("launcher_w"), "launcher_w");
    num_btn(ui, R::new(b.x + half + 20, y, half, 26), "сколько строк", s.num("launcher_rows"), "launcher_rows");
    y += 32;
    num_btn(ui, R::new(b.x, y, half, 26), "выбор обоев: в ряду", s.num("wall_cols"), "wall_cols");
    num_btn(ui, R::new(b.x + half + 20, y, half, 26), "рядов", s.num("wall_rows"), "wall_rows");
    y += 32;
    if s.settings_w == 0 && s.settings_h == 0 {
        ui.text_in(PX, R::new(b.x, y, b.w, 24), "окно настроек: потяни за край или угол", ui.t.text_faint);
    } else {
        ui.button(R::new(b.x, y, half, 26), "настройки: обычный размер", "refresh", Tone::Plain, false, true, Act::SCycle("settings_size"));
    }
}

/// главный выбор вида: пиксельный или гладкий, целиком
pub(crate) fn style_pair(ui: &mut Ui, st: &State, r: R) {
    let plain = st.set.preset == "plain";
    let hw = (r.w - 8) / 2;
    ui.button(R::new(r.x, r.y, hw, r.h), "пиксельный", "mosaic", Tone::Plain, !plain, true, Act::WPlain(false));
    ui.button(R::new(r.right() - hw, r.y, hw, r.h), "гладкий", "drop", Tone::Plain, plain, true, Act::WPlain(true));
}

/// насколько пиксельный вид yami: от одних панелей до шрифтов программ и курсора
pub(crate) fn level_slider(ui: &mut Ui, st: &State, r: R) {
    let lvl = pixel_level(&st.set);
    ui.slider(r, "пиксельность", lvl as f32 / 3.0, PIXEL_LEVELS[lvl], 4, Act::SSlider("pixel_level", 0.0, 3.0, 3));
}

fn like_style(id: &str, names: &[(&str, &'static str)]) -> &'static str {
    names.iter().find(|n| n.0 == id).map_or("как у стиля", |n| n.1)
}

fn corners_name(id: &str) -> &'static str {
    match id {
        "notch" => "срезанные",
        "round" => "скруглённые",
        "square" => "прямые",
        _ => "как у стиля",
    }
}

fn shadow_name(id: &str) -> &'static str {
    match id {
        "hard" => "жёсткая",
        "soft" => "мягкая",
        "none" => "нет",
        _ => "как у стиля",
    }
}

/// подпись узора проявления (gfx::Reveal)
pub(crate) fn reveal_name(id: &str) -> &'static str {
    match id {
        "fade" => "плавно",
        "none" => "сразу",
        "scan" => "развёртка",
        "noise" => "шум",
        "wipe" => "диагональ",
        "blocks" => "блоки",
        "iris" => "круг",
        "split" => "створки",
        "rain" => "дождь",
        "diamond" => "ромбы",
        "spiral" => "спираль",
        _ => "дизеринг",
    }
}

pub(crate) fn tab_system(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let (lx, rx) = (b.x, b.x + half + 20);
    let mut y = title(ui, b.x, b.y, b.w, "простой");
    let mins = |m: u32| if m == 0 { "никогда".to_string() } else { crate::tf!("{m} мин", "{m} min", "{m} min") };
    ui.slider(R::new(lx, y, half, 40), "заблокировать через", s.lock_after as f32 / 60.0, &mins(s.lock_after), 12, Act::SSlider("lock_after", 0.0, 60.0, 20));
    ui.slider(R::new(rx, y, half, 40), "погасить экран через", s.screen_off_after as f32 / 60.0, &mins(s.screen_off_after), 12, Act::SSlider("screen_off_after", 0.0, 60.0, 20));
    y += 52;
    ui.toggle(R::new(lx, y, half, 40), "запирать перед сном", "крышка, suspend, таймер системы", s.lock_sleep, Act::SBool("lock_sleep"));
    y += 46;
    // ночной свет: wlsunset; по координатам — от заката до восхода, иначе по часам
    y = title(ui, b.x, y, b.w, "ночной свет: по солнцу или по часам");
    let has = crate::doctor::which("wlsunset");
    ui.toggle(R::new(lx, y, half, 40), "теплее вечером", if has { "wlsunset" } else { "нужен wlsunset" }, s.night, Act::SBool("night"));
    num_btn(ui, R::new(rx, y + 6, half, 26), "температура, K", s.num("night_temp"), "night_temp");
    y += 46;
    // координаты есть — по закату и восходу, часы тогда не нужны
    let gf = st.field_focus == Some("night_geo");
    let by_sun = crate::night::geo(&s.night_geo).is_some();
    ui.field(R::new(lx, y, half, 26), &st.geo_field, if s.night_geo.is_empty() { "широта, долгота — по солнцу" } else { &s.night_geo }, gf, false, Act::SField("night_geo"));
    if by_sun {
        ui.text_in(PX, R::new(rx + 8, y, half - 8, 26), "по закату и восходу", ui.t.text_faint);
    } else {
        let qw = (half - 8) / 2;
        num_btn(ui, R::new(rx, y, qw, 26), "с", s.num("night_on_h"), "night_on_h");
        num_btn(ui, R::new(rx + qw + 8, y, qw, 26), "до", s.num("night_off_h"), "night_off_h");
    }
    y += 40;
    y = title(ui, b.x, y, b.w, "язык и вход");
    // название языка — на нём самом (не переводится: opt_btn пропускает его через таблицу как есть)
    let lang = if s.lang.is_empty() { "авто" } else { yami_px::i18n::name(&s.lang) };
    opt_btn(ui, R::new(lx, y, half, 26), "язык", lang, Act::SCycle("lang"));
    ui.toggle(R::new(rx, y, half, 26), "вернуть программы при входе", "", s.session_restore, Act::SBool("session_restore"));
    y += 40;
    // sway и прочие: их конфиг подключать нечем — этого раздела нет
    if crate::compcfg::linkable() {
        // конфиг niri — человека: yami только строка include в его начале, части включаются здесь
        let hypr = crate::compcfg::hypr();
        y = title(ui, b.x, y, b.w, if hypr { "Hyprland: что приносит yami" } else { "niri: что приносит yami" });
        let nl = &st.niri_link;
        let (state, c) = if nl.connected {
            (crate::tf!("подключён: {}", "connected: {}", "conectado: {}", yami_px::paths::pretty(&nl.path)), ui.t.ok)
        } else if nl.exists {
            (crate::tf!("не подключён к {}", "not in {}", "fora de {}", yami_px::paths::pretty(&nl.path)), ui.t.warn)
        } else if hypr {
            ("конфига Hyprland пока нет".to_string(), ui.t.warn)
        } else {
            ("конфига niri пока нет".to_string(), ui.t.warn)
        };
        ui.text_in(PX, R::new(lx, y, half, 28), &state, c);
        if nl.connected {
            ui.button(R::new(rx, y, half, 28), "убрать строку yami", "close", Tone::Plain, false, true, Act::SCycle("niri_disconnect"));
        } else {
            ui.button(R::new(rx, y, half, 28), "подключить одной строкой", "plus", Tone::Primary, false, true, Act::SCycle("niri_connect"));
        }
        y += 34;
        if !st.niri_note.is_empty() {
            y += ui.wrap(PX, R::new(lx, y, b.w, 40), &st.niri_note, ui.t.text_dim, 3) + 6;
        }
        y = niri_parts(ui, st, b, y);
    }
    y = title(ui, b.x, y, b.w, "быстро");
    let bw = (b.w - 18) / 4;
    for (i, (label, icon, act)) in [("запереть", "lock", Act::SCycle("do_lock")), ("микшер", "speaker", Act::STab("sound")), ("процессы", "cpu", Act::SysMon), ("перечитать", "reboot", Act::SCycle("reload"))].into_iter().enumerate() {
        ui.button(R::new(b.x + i as i32 * (bw + 6), y, bw, 28), label, icon, Tone::Plain, false, true, act);
    }
    y += 34;
    // для тех, кто правит руками: файл или папка модульных конфигов conf.d
    let cw = (b.w - 12) / 3;
    ui.button(R::new(b.x, y, cw, 28), "файл настроек", "pen", Tone::Plain, false, true, Act::SCycle("open_config"));
    ui.button(R::new(b.x + cw + 6, y, cw, 28), "папка conf.d", "file", Tone::Plain, false, true, Act::SCycle("open_confd"));
    ui.text_in(PX, R::new(b.x + (cw + 6) * 2 + 4, y, cw, 28), "yami config split", ui.t.text_faint);
}

/// части yami в конфиге niri (вкладка «система» и шаг первой настройки): каждая — свой include
pub(crate) fn niri_parts(ui: &mut Ui, st: &State, b: R, mut y: i32) -> i32 {
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let (lx, rx) = (b.x, b.x + half + 20);
    let hypr = crate::compcfg::hypr();
    for (i, (k, name, hint, on)) in [
        ("niri_look", if hypr { "вид Hyprland от yami" } else { "вид niri от yami" }, "ввод, окна, анимации", s.niri_look),
        ("niri_keys", "клавиши yami", "настройки → клавиши", s.niri_keys),
        ("niri_rules", "правила окон", "размытие, игры, плавающие окна", s.niri_rules),
        ("niri_colors", "цвета и курсор", "рамки окон в палитре", s.niri_colors),
        ("niri_screens", "экраны", "настройки → экраны", s.niri_screens),
    ]
    .into_iter()
    .enumerate()
    {
        let x = if i % 2 == 0 { lx } else { rx };
        ui.toggle(R::new(x, y, half, 40), name, hint, on, Act::SBool(k));
        if i % 2 == 1 {
            y += 46;
        }
    }
    y += 46;
    let note = if hypr { "что написано в hyprland.lua ниже строки yami — главнее любой части" } else { "что написано в config.kdl ниже строки yami — главнее любой части" };
    y += ui.wrap(PX, R::new(lx, y, b.w, 40), note, ui.t.text_faint, 2) + 12;
    y
}

/// уведомления: как ведут себя карточки, где они и где громкость с яркостью
pub(crate) fn tab_notif(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let (lx, rx) = (b.x, b.x + half + 20);
    let mut y = title(ui, b.x, b.y, b.w, "карточки");
    ui.toggle(R::new(lx, y, half, 40), "не беспокоить", "только срочные", s.dnd, Act::SBool("dnd"));
    ui.slider(R::new(rx, y, half, 40), "сколько висит", (s.notif_timeout as f32 - 2.0) / 28.0, &crate::tf!("{} с", "{} s", "{} s", s.notif_timeout), 12, Act::SSlider("notif_timeout", 2.0, 30.0, 14));
    y += 48;
    ui.toggle(R::new(lx, y, half, 40), "картинки в карточках", "значки и превью от программ", s.notif_images, Act::SBool("notif_images"));
    ui.toggle(R::new(rx, y, half, 40), "в записи и трансляциях", "выкл — зрители их не видят", s.notif_cast, Act::SBool("notif_cast"));
    y += 46;
    opt_btn(ui, R::new(lx, y, half, 26), "на экране сразу", &s.notif_max.to_string(), Act::SCycle("notif_max"));
    opt_btn(ui, R::new(rx, y, half, 26), "в истории", &s.notif_history.to_string(), Act::SCycle("notif_history"));
    y += 40;
    y = title(ui, b.x, y, b.w, "где на экране — щёлкни место на схеме");
    // две схемы экрана: углы карточек и места OSD; бар — у своего края, туда не встают
    let mh = crate::screenmap::draw(ui, st, R::new(lx + 6, y + 4, half - 12, 160), crate::screenmap::Pick::Notif);
    crate::screenmap::draw(ui, st, R::new(rx + 6, y + 4, half - 12, 160), crate::screenmap::Pick::Osd);
    y += mh + 8;
    opt_btn(ui, R::new(lx, y, half, 26), "карточки", crate::widgets::name_of(crate::notif::POS, &s.notif_pos), Act::SCycle("notif_pos"));
    opt_btn(ui, R::new(rx, y, half, 26), "громкость и яркость", crate::widgets::name_of(crate::notif::OSD_POS, &s.osd_pos), Act::SCycle("osd_pos"));
    y += 32;
    num_btn(ui, R::new(lx, y, half, 26), "от края", s.num("notif_offset"), "notif_offset");
    if s.osd_pos != "center" {
        num_btn(ui, R::new(rx, y, half, 26), "от края", s.num("osd_offset"), "osd_offset");
    }
    y += 36;
    // всплывашки по краю экрана: каждая своим переключателем (яркость — только подсветка ноутбука)
    ui.toggle(R::new(lx, y, half, 40), "громкость на экране", "при смене звука клавишами", s.osd_volume, Act::SBool("osd_volume"));
    ui.toggle(R::new(rx, y, half, 40), "яркость на экране", "при смене подсветки ноутбука", s.osd_bright, Act::SBool("osd_bright"));
    y += 46;
    ui.toggle(R::new(lx, y, half, 40), "раскладка на экране", "при переключении клавишами", s.osd_layout, Act::SBool("osd_layout"));
    ui.toggle(R::new(rx, y, half, 40), "шторка на экране", "при переключении шторки", s.osd_curtain, Act::SBool("osd_curtain"));
    y += 50;
    y = title(ui, b.x, y, b.w, "сервер");
    ui.toggle(R::new(lx, y, b.w, 40), "сервер уведомлений yami", "выкл — mako, dunst и т.п. (после перезапуска шелла)", s.agent_notif, Act::SBool("agent_notif"));
}

pub(crate) fn tab_input(ui: &mut Ui, st: &State, b: R) {
    if !crate::comp::niri() && !crate::comp::hyprland() {
        let y = title(ui, b.x, b.y, b.w, "мышь и тачпад");
        ui.wrap(PX, R::new(b.x, y, b.w, 60), "мышь и тачпад настраиваются в конфиге композитора", ui.t.text_faint, 3);
        return;
    }
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let tp = st.mods_here.hw.touchpad || s.show_all_tabs;
    // у niri флаг из подключённого конфига своим не выключить — потому переключатели здесь
    let mut y = title(ui, b.x, b.y, b.w, if tp { "мышь и тачпад" } else { "мышь" });
    ui.toggle(R::new(b.x, y, b.w, 40), "фокус за мышью", "окно под курсором получает клавиатуру; без него — по щелчку", s.focus_follows_mouse, Act::SBool("focus_follows_mouse"));
    y += 46;
    if crate::comp::niri() {
        ui.toggle(R::new(b.x, y, b.w, 40), "листать у края экрана", "вести мышь к краю — соседняя колонка входит в вид", s.edge_scroll, Act::SBool("edge_scroll"));
        y += 46;
    }
    if tp {
        ui.toggle(R::new(b.x, y, half, 40), "касание — щелчок", "лёгкое касание тачпада", s.touchpad_tap, Act::SBool("touchpad_tap"));
        ui.toggle(R::new(b.x + half + 20, y, half, 40), "естественная прокрутка", "тачпад листает, как телефон", s.touchpad_natural, Act::SBool("touchpad_natural"));
        y += 46;
        ui.toggle(R::new(b.x, y, half, 40), "отключать при печати", "молчит, пока печатаешь", s.touchpad_dwt, Act::SBool("touchpad_dwt"));
        ui.toggle(R::new(b.x + half + 20, y, half, 40), "тащить касанием", "удерживая, двигать окна", s.touchpad_drag, Act::SBool("touchpad_drag"));
        y += 46;
        ui.toggle(R::new(b.x, y, half, 40), "средняя кнопка тремя пальцами", "трёхпальцевый щелчок", s.touchpad_middle, Act::SBool("touchpad_middle"));
        ui.toggle(R::new(b.x + half + 20, y, half, 40), "естественная прокрутка мыши", "колесо листает, как телефон", s.pointer_natural, Act::SBool("pointer_natural"));
        y += 46;
        ui.toggle(R::new(b.x, y, b.w, 40), "мышь для левши", "кнопки наоборот", s.pointer_left, Act::SBool("pointer_left"));
        y += 46;
        opt_btn(ui, R::new(b.x, y, b.w, 26), "клик тачпада", crate::widgets::name_of(crate::config::TOUCHPAD_CLICK_METHODS, &s.touchpad_click_method), Act::SCycle("touchpad_click_method"));
        y += 32;
        opt_btn(ui, R::new(b.x, y, b.w, 26), "прокрутка тачпада", crate::widgets::name_of(crate::config::TOUCHPAD_SCROLL_METHODS, &s.touchpad_scroll_method), Act::SCycle("touchpad_scroll_method"));
        y += 34;
        ui.slider(R::new(b.x, y, half, 40), "скорость мыши", (s.pointer_accel + 1.0) / 2.0, &format!("{:.1}", s.pointer_accel), 20, Act::SSlider("pointer_accel", -1.0, 1.0, 20));
        ui.slider(R::new(b.x + half + 20, y, half, 40), "скорость тачпада", (s.touchpad_accel + 1.0) / 2.0, &format!("{:.1}", s.touchpad_accel), 20, Act::SSlider("touchpad_accel", -1.0, 1.0, 20));
    } else {
        ui.toggle(R::new(b.x, y, half, 40), "естественная прокрутка мыши", "колесо листает, как телефон", s.pointer_natural, Act::SBool("pointer_natural"));
        ui.toggle(R::new(b.x + half + 20, y, half, 40), "мышь для левши", "кнопки наоборот", s.pointer_left, Act::SBool("pointer_left"));
        y += 46;
        ui.slider(R::new(b.x, y, b.w, 40), "скорость мыши", (s.pointer_accel + 1.0) / 2.0, &format!("{:.1}", s.pointer_accel), 20, Act::SSlider("pointer_accel", -1.0, 1.0, 20));
    }
}

pub(crate) fn tab_windows(ui: &mut Ui, st: &State, b: R) {
    let sway = st.niri.comp == crate::comp::Comp::Sway;
    if !crate::comp::niri() && !crate::comp::hyprland() && !sway {
        let y = title(ui, b.x, b.y, b.w, "окна");
        ui.wrap(PX, R::new(b.x, y, b.w, 60), "окна этого композитора настраиваются в его конфиге", ui.t.text_faint, 3);
        return;
    }
    let s = &st.set;
    let t = ui.t;
    let half = (b.w - 20) / 2;
    // вид окон: отступы, рамка, тень, прозрачность — winlook.rs (применяется сразу)
    let mut y = crate::winlook::section(ui, st, b, b.y);
    if sway {
        return de_mode(ui, st, b, y);
    }
    y = title(ui, b.x, y, b.w, "плавающие окна");
    ui.toggle(R::new(b.x, y, half, 40), "фото и видео", "Telegram, yami-view, mpv…", s.float_media, Act::SBool("float_media"));
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "картинка в картинке", "в правом нижнем углу", s.float_pip, Act::SBool("float_pip"));
    y += 46;
    ui.slider(R::new(b.x, y, half, 40), "ширина", (s.float_w - 0.3) / 0.65, &format!("{:.0}%", s.float_w * 100.0), 13, Act::SSlider("float_w", 0.3, 0.95, 13));
    ui.slider(R::new(b.x + half + 20, y, half, 40), "высота", (s.float_h - 0.3) / 0.65, &format!("{:.0}%", s.float_h * 100.0), 13, Act::SSlider("float_h", 0.3, 0.95, 13));
    y += 50;
    y = title(ui, b.x, y, b.w, "свои программы");
    let focused = st.field_focus == Some("float_apps");
    ui.field(R::new(b.x, y, b.w - 130, 30), &st.float_field, "app-id через запятую: org.telegram.desktop, imv", focused, false, Act::SField("float_apps"));
    ui.button(R::new(b.right() - 120, y + 2, 120, 26), "применить", "check", Tone::Primary, false, true, Act::SCycle("float_apply"));
    y += 40;
    let hint = if crate::comp::hyprland() { "class окна: hyprctl clients · правила пишутся в ~/.config/yami/hypr/rules.lua" } else { "app-id окна: niri msg windows · правила пишутся в ~/.config/yami/niri/rules.kdl" };
    ui.text_in(PX, R::new(b.x, y, b.w, 20), hint, t.text_faint);
    y += 28;
    // castHide: зрители трансляций видят на месте этих программ чёрное (правило niri block-out-from)
    y = title(ui, b.x, y, b.w, "не показывать в трансляциях");
    let focused = st.field_focus == Some("cast_hide");
    ui.field(R::new(b.x, y, b.w - 300, 30), &st.cast_field, if s.cast_hide.is_empty() { "app-id через запятую" } else { &s.cast_hide }, focused, false, Act::SField("cast_hide"));
    ui.button(R::new(b.right() - 290, y + 2, 120, 26), "применить", "check", Tone::Primary, false, true, Act::SCycle("cast_apply"));
    // выбрать окно щелчком умеет только niri (PickWindow); у других — впиши app-id / class
    if crate::comp::niri() {
        ui.button(R::new(b.right() - 160, y + 2, 160, 26), "выбрать окно", "window", Tone::Plain, false, true, Act::CastPick);
    }
    y += 40;
    ui.text_in(PX, R::new(b.x, y, b.w, 20), "зрители видят на их месте чёрное, у тебя на экране всё как обычно", t.text_faint);
    y += 28;
    de_mode(ui, st, b, y);
}

/// окна плавают, как в DE, и их шапки
fn de_mode(ui: &mut Ui, st: &State, b: R, mut y: i32) {
    let s = &st.set;
    let t = ui.t;
    let half = (b.w - 20) / 2;
    y = title(ui, b.x, y, b.w, "режим DE");
    ui.toggle(R::new(b.x, y, half, 40), "окна плавают, как в DE", "Mod+Shift+Space — назад к ленте", s.stacking, Act::SBool("stacking"));
    if matches!(st.niri.comp, crate::comp::Comp::Niri | crate::comp::Comp::Sway) {
        ui.toggle(R::new(b.x + half + 20, y, half, 40), "заголовки окон", "полоса с кнопками над окном", s.titlebars, Act::SBool("titlebars"));
    }
    y += 46;
    if crate::comp::niri() && s.titlebars {
        let tstyle = match s.title_style.as_str() {
            "compact" => "компактный",
            "accent" => "акцентный",
            _ => "обычный",
        };
        opt_btn(ui, R::new(b.x, y, half, 26), "стиль шапочки", tstyle, Act::SCycle("title_style"));
        ui.toggle(R::new(b.x + half + 20, y - 6, half, 38), "кнопки слева", "как в macOS (выкл — справа)", s.title_left, Act::SBool("title_left"));
        y += 40;
        ui.toggle(R::new(b.x, y, b.w, 38), "окна прилипают к краям", "бока экрана — половина, углы — четверть, верх — на весь экран", s.title_snap, Act::SBool("title_snap"));
        y += 44;
        // у кого своя шапка: наша поверх неё была бы второй
        let own = s.title_off != crate::config::TITLE_OFF;
        ui.text_in(PX, R::new(b.x, y, b.w - if own { 170 } else { 0 }, 26), "у программ со своей шапкой нашей нет; включить или снять — в меню окна", t.text_faint);
        if own {
            ui.button(R::new(b.right() - 160, y, 160, 26), "как было", "reset", Tone::Ghost, false, true, Act::SCycle("title_off_reset"));
        }
    }
}

/// значки рабочего стола (desktop.rs, deskops.rs)
pub(crate) fn tab_desk(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let mut y = title(ui, b.x, b.y, b.w, "значки на рабочем столе");
    ui.toggle(R::new(b.x, y, half, 40), "файлы и ярлыки на столе", "рабочий стол ~/Desktop по сетке", s.desk_icons, Act::SBool("desk_icons"));
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "открывать одним кликом", "выкл — двойным кликом", s.desk_single_click, Act::SBool("desk_single_click"));
    y += 46;
    if s.desk_icons {
        ui.slider(R::new(b.x, y, half, 40), "размер значков стола", (s.desk_icon_size as f32 - 28.0) / 44.0, &format!("{} px", s.desk_icon_size), 11, Act::SSlider("desk_icon_size", 28.0, 72.0, 11));
        ui.slider(R::new(b.x + half + 20, y, half, 40), "шаг сетки стола", (s.desk_grid as f32 - 76.0) / 72.0, &format!("{} px", s.desk_grid), 18, Act::SSlider("desk_grid", 76.0, 148.0, 18));
        y += 48;
        let align = match s.desk_align.as_str() {
            "right" => "справа",
            "top" => "по верху",
            _ => "слева",
        };
        let sort = match s.desk_sort.as_str() {
            "kind" => "по типу",
            "mtime" => "по дате",
            "size" => "по размеру",
            _ => "по имени",
        };
        opt_btn(ui, R::new(b.x, y, half, 26), "раскладка", align, Act::SCycle("desk_align"));
        opt_btn(ui, R::new(b.x + half + 20, y, half, 26), "сортировка", sort, Act::SCycle("desk_sort"));
        y += 34;
        ui.toggle(R::new(b.x, y, half, 40), "значок «Дом»", "домашняя папка на столе", s.desk_home, Act::SBool("desk_home"));
        ui.toggle(R::new(b.x + half + 20, y, half, 40), "значок «Корзина»", "на рабочем столе", s.desk_trash, Act::SBool("desk_trash"));
        y += 46;
        ui.toggle(R::new(b.x, y, half, 40), "подложка подписей", "выкл — тень прямо на обоях", s.desk_label_bg, Act::SBool("desk_label_bg"));
        ui.toggle(R::new(b.x + half + 20, y, half, 40), "скрытые файлы", "показывать файлы с точкой", s.desk_hidden, Act::SBool("desk_hidden"));
    }
}

pub(crate) fn tab_shots(ui: &mut Ui, st: &State, b: R) {
    let s = &st.set;
    let c = &st.shot_cfg;
    let half = (b.w - 20) / 2;
    let mut y = title(ui, b.x, b.y, b.w, "куда");
    ui.toggle(R::new(b.x, y, half, 40), "в буфер обмена", "сразу вставляй куда угодно", c.copy, Act::SBool("shot_copy"));
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "в папку", "файл png с датой в имени", c.save, Act::SBool("shot_save"));
    y += 50;
    let focused = st.field_focus == Some("shot_dir");
    let shown = c.folder().display().to_string().replace(&crate::config::home().to_string_lossy().to_string(), "~");
    ui.field(R::new(b.x, y, b.w - 130, 30), &st.shot_field, &shown, focused, false, Act::SField("shot_dir"));
    ui.button(R::new(b.right() - 120, y + 2, 120, 26), "применить", "check", Tone::Primary, false, true, Act::SCycle("shot_dir_apply"));
    y += 46;
    y = title(ui, b.x, y, b.w, "оверлей");
    ui.toggle(R::new(b.x, y, half, 40), "лупа", "пиксели под мышью, ctrl+c — цвет", c.loupe, Act::SBool("shot_loupe"));
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "уведомление", "с миниатюрой и кнопками", c.notify, Act::SBool("shot_notify"));
    y += 50;
    let d = crate::tf!("{} с", "{} s", "{} s", c.delay);
    opt_btn(ui, R::new(b.x, y, b.w, 26), "таймер (кнопка ◷ в оверлее)", &d, Act::SCycle("shot_delay"));
    y += 32;
    let conf = if c.confirm == "instant" { "сразу, как отпустил мышь" } else { "пробелом или enter" };
    opt_btn(ui, R::new(b.x, y, b.w, 26), "снимок", conf, Act::SCycle("shot_confirm"));
    y += 40;
    y = title(ui, b.x, y, b.w, "панель под выделением");
    let iw = (b.w - 18) / 4;
    for (i, (key, icon, name)) in crate::shotcfg::ITEMS.iter().enumerate() {
        let r = R::new(b.x + i as i32 % 4 * (iw + 6), y + i as i32 / 4 * 32, iw, 28);
        let on = !c.hide.iter().any(|h| h == key);
        ui.button(r, name, if on { icon } else { "eye_off" }, if on { Tone::Plain } else { Tone::Ghost }, false, true, Act::ShotItem(key));
    }
    y += (crate::shotcfg::ITEMS.len() as i32 + 3) / 4 * 32 + 6;
    if c.colors.iter().any(|x| !x.is_empty()) {
        // свои быстрые цвета: выбирают их в оверлее, здесь видно, какие, и можно вернуть обычные
        let mut x = b.x + ui.text_in(PX, R::new(b.x, y, b.w - 200, 28), "свои цвета", ui.t.text_dim) + 12;
        for v in c.colors.iter().filter_map(|v| crate::theme::parse_hex(v)).take(8) {
            ui.cv.pxbox(R::new(x, y + 4, 20, 20), &BoxStyle::new(crate::gfx::C::hex(v), ui.t.border));
            x += 26;
        }
        ui.button(R::new(b.right() - 170, y, 170, 28), "вернуть обычные", "reload", Tone::Plain, false, true, Act::SCycle("shot_colors"));
        y += 40;
    }
    // шторка: зрители трансляции видят её, ты — экран (curtain.rs)
    y = title(ui, b.x, y, b.w, "скрыть экран в трансляции");
    opt_btn(ui, R::new(b.x, y, b.w, 26), "шторка", crate::curtain::style_name(&s.curtain_style), Act::SCycle("curtain_style"));
    y += 34;
    ui.slider(R::new(b.x, y, b.w, 40), "размер пикселей шторки", (s.curtain_cell as f32 - 8.0) / 56.0, &format!("{} px", s.curtain_cell), 14, Act::SSlider("curtain_cell", 8.0, 64.0, 14));
    y += 46;
    let t = ui.t;
    if !st.niri.cast_only {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "этот niri не умеет шторку: окна в трансляции станут чёрными", t.warn);
        y += 24;
    }
    y = title(ui, b.x, y, b.w, "клавиши");
    for (k, v) in [("print", "область · окно · экран"), ("mod+shift+h", "скрыть экран в трансляции"), ("в оверлее", "1–7 инструменты · tab режим · enter готово · ctrl+s файл")] {
        ui.text_in(PX, R::new(b.x, y, 130, 20), k, t.red);
        ui.text_in(PX, R::new(b.x + 140, y, b.w - 140, 20), v, t.text_dim);
        y += 22;
    }
}

pub(crate) fn tab_about(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let mut y = b.y;
    let face = font::px(32);
    ui.text(face, b.x, y, "YAMI", t.red);
    y += ui.f.line(face) + 4;
    ui.text_in(PX, R::new(b.x, y, b.w, 20), &crate::tf!("yami-shell {} — лёгкий Wayland-шелл для niri, Hyprland и wlroots", "yami-shell {} — a light Wayland shell for niri, Hyprland and wlroots", "yami-shell {} — um shell Wayland leve para niri, Hyprland e wlroots", env!("CARGO_PKG_VERSION")), t.text_dim);
    y += 34;
    let up = st.started.elapsed().as_secs();
    let rows = [
        ("память шелла", crate::tf!("{:.1} МБ", "{:.1} MB", "{:.1} MB", st.rss)),
        ("работает", crate::tf!("{} ч {} мин", "{} h {} min", "{} h {} min", up / 3600, up / 60 % 60)),
        ("композитор", if st.niri.yami { "yami-niri (форк)".to_string() } else if st.niri.comp == crate::comp::Comp::Niri { "niri".to_string() } else { crate::comp::name(st.niri.comp) }),
        ("окон", st.niri.wins.len().to_string()),
        ("уведомлений в истории", st.notifs.history.len().to_string()),
        ("настройки", "~/.config/yami/shell.json".to_string()),
        ("команды", "yami-shell msg launcher|power|settings|lock|…".to_string()),
    ];
    for (k, v) in rows {
        ui.text_in(PX, R::new(b.x, y, 200, 22), k, t.text_faint);
        ui.text_in(PX, R::new(b.x + 210, y, b.w - 210, 22), &v, t.text);
        y += 26;
    }
    y += 10;
    // шкала памяти: шелл против бюджета 64 МБ
    ui.cv.gauge(R::new(b.x, y, b.w, 12), 32, (st.rss / 64.0).min(1.0), t.red, t.surface.lerp(t.border, 0.3), 2);
    y += 30;
    let bw = (b.w - 12) / 2;
    ui.button(R::new(b.x, y, bw, 30), "первая настройка заново", "about", Tone::Plain, false, true, Act::SCycle("open_welcome"));
    ui.button(R::new(b.x + bw + 12, y, bw, 30), "модули: поставить или убрать", "gear", Tone::Primary, false, true, Act::SCycle("open_setup"));
}
