// Настройки → главное: то, с чего начинают, на одном экране — тема, цвет, обои, пиксельность, язык —
// и дорожка к тому, что ищут чаще всего. Здесь только ярлыки: сами настройки живут в своих вкладках.

use crate::app::State;
use crate::font::PX;
use crate::gfx::{BoxStyle, C, R};
use crate::settabs::{pixel_level, PIXEL_LEVELS};
use crate::settings::{find, opt_btn, show_tab, title};
use crate::theme::{PRESETS, WHITE};
use crate::ui::{Act, Cur, Tone, Ui};

/// ярлыки: вкладка, подпись, пояснение
const TILES: &[(&str, &str, &str)] = &[
    ("net", "интернет", "Wi-Fi, кабель, VPN"),
    ("screens", "экраны", "масштаб и частота"),
    ("sound", "звук", "выход и микрофон"),
    ("keys", "клавиши", "и раскладка"),
    ("input", "мышь и тачпад", "скорость, касания"),
    ("fonts", "шрифты", "шелл и программы"),
    ("icons", "значки и курсор", "наборы и окраска"),
    ("bar", "бар", "какие модули и где"),
    ("dock", "док", "волна и скрытие"),
    ("windows", "окна", "отступы и рамка"),
    ("color-apps", "терминал", "kitty и fastfetch"),
    ("system", "сон и блокировка", "и ночной свет"),
];

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let mut y = b.y;
    // есть что поставить — первой строкой
    if let Some(i) = st.upd.info.as_ref().filter(|i| i.available && i.err.is_empty() && i.latest != s.update_skip) {
        let r = R::new(b.x, y, b.w, 38);
        ui.cv.pxbox(r, &BoxStyle::new(t.selection.alpha(0.55), t.red));
        ui.cv.icon("down", r.x + 12, r.cy() - 7, 2, t.red);
        let line = crate::tf!("вышла yami {}", "yami {} is out", "saiu o yami {}", i.latest);
        ui.text_in(PX, R::new(r.x + 38, r.y, r.w - 300, r.h), &line, t.text_hi);
        ui.button(R::new(r.right() - 250, r.y + 6, 118, 26), "что нового", "text", Tone::Ghost, false, true, Act::STab("news"));
        ui.button(R::new(r.right() - 126, r.y + 6, 118, 26), "обновить", "down", Tone::Primary, false, true, Act::STab("updates"));
        y += 50;
    }
    y = title(ui, b.x, y, b.w, "внешность");
    // слева обои, справа тема, цвет и пиксельность
    let lw = b.w * 2 / 5;
    let pic = R::new(b.x, y, lw, 152);
    let hov = ui.hover(pic);
    ui.cv.pxbox(pic, &BoxStyle::new(t.code_bg, if hov { t.red } else { t.border }));
    let inn = pic.inset(4);
    if let Some(img) = &st.wall {
        ui.cv.push_clip(inn);
        let k = (inn.w as f32 / img.w.max(1) as f32).max(inn.h as f32 / img.h.max(1) as f32);
        let (dw, dh) = ((img.w as f32 * k).ceil() as i32, (img.h as f32 * k).ceil() as i32);
        ui.cv.image_scaled(img, R::new(inn.x + (inn.w - dw) / 2, inn.y + (inn.h - dh) / 2, dw, dh), 1.0);
        ui.cv.pop_clip();
    }
    let cap = R::new(inn.x, inn.bottom() - 26, inn.w, 26);
    ui.cv.fill(cap, t.bg.alpha(0.8));
    ui.cv.icon("image", cap.x + 8, cap.cy() - 7, 2, t.red);
    ui.text_in(PX, R::new(cap.x + 30, cap.y, cap.w - 36, cap.h), "сменить обои", if hov { t.text_hi } else { t.text });
    ui.zone(pic, Act::STab("wall"), Cur::Pointer);

    let rx = b.x + lw + 20;
    let rw = b.right() - rx;
    let hw = (rw - 8) / 2;
    ui.button(R::new(rx, y, hw, 28), "тёмная", "moon", Tone::Plain, !s.light, true, Act::SCycle("theme_dark"));
    ui.button(R::new(rx + hw + 8, y, hw, 28), "светлая", "sun", Tone::Plain, s.light, true, Act::SCycle("theme_light"));
    // палитры образцами: имя — во вкладке «палитра»
    let cols = PRESETS.len().div_ceil(2) as i32;
    let cw = (rw - (cols - 1) * 6) / cols;
    for (i, p) in PRESETS.iter().enumerate() {
        let i = i as i32;
        let r = R::new(rx + i % cols * (cw + 6), y + 40 + i / cols * 30, cw, 24);
        let on = !s.wall_accent && s.accent.is_empty() && s.palette == p.id;
        let c = C(0xff00_0000 | p.accent);
        ui.cv.pxbox(r, &BoxStyle::new(c, if on { t.text_hi } else if ui.hover(r) { t.ember } else { c.lerp(WHITE, 0.25) }).bevel(true));
        if on {
            ui.cv.icon("check", r.x + (r.w - 14) / 2, r.cy() - 7, 2, crate::theme::contrast_fg(c));
        }
        ui.zone(r, Act::SPreset(i as usize), Cur::Pointer);
    }
    let lvl = pixel_level(s);
    ui.slider(R::new(rx, y + 110, rw, 40), "пиксельность", lvl as f32 / 3.0, PIXEL_LEVELS[lvl], 4, Act::SSlider("pixel_level", 0.0, 3.0, 3));
    y += 166;

    let half = (b.w - 20) / 2;
    y = title(ui, b.x, y, b.w, "под себя");
    let lang = if s.lang.is_empty() { "авто" } else { yami_px::i18n::name(&s.lang) };
    opt_btn(ui, R::new(b.x, y, half, 26), "язык", lang, Act::SCycle("lang"));
    opt_btn(ui, R::new(b.x + half + 20, y, half, 26), "бар у края", crate::widgets::name_of(crate::bar::EDGES, &s.bar_pos), Act::SCycle("bar_pos"));
    y += 36;
    ui.toggle(R::new(b.x, y, half, 40), "лёгкий режим", "без размытия и анимаций", s.lite, Act::SBool("lite"));
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "цвета из обоев", "акцент сам подстроится под картинку", s.wall_accent, Act::SWall("accent"));
    y += 50;

    y = title(ui, b.x, y, b.w, "что настроить");
    let cw = (b.w - 2 * 8) / 3;
    let shown = TILES.iter().filter(|x| show_tab(st, x.0, false));
    let mut n = 0;
    for (id, name, hint) in shown {
        let Some(tb) = find(id) else { continue };
        let r = R::new(b.x + n % 3 * (cw + 8), y + n / 3 * 54, cw, 46);
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if hov { t.red } else { t.border }).bevel(true));
        ui.cv.icon(tb.icon, r.x + 11, r.cy() - 7, 2, t.red);
        ui.text_in(PX, R::new(r.x + 36, r.y + 4, r.w - 42, 19), name, if hov { t.text_hi } else { t.text });
        ui.text_in(PX, R::new(r.x + 36, r.y + 23, r.w - 42, 17), hint, t.text_faint);
        ui.zone(r, Act::STab(tb.id), Cur::Pointer);
        n += 1;
    }
    y += (n + 2) / 3 * 54 + 6;
    let bw = (b.w - 16) / 3;
    ui.button(R::new(b.x, y, bw, 28), "сохранить настройки", "save", Tone::Plain, false, true, Act::STab("backups"));
    ui.button(R::new(b.x + bw + 8, y, bw, 28), "модули yami", "gear", Tone::Plain, false, true, Act::SCycle("open_setup"));
    ui.button(R::new(b.x + 2 * (bw + 8), y, bw, 28), "пройти заново", "reboot", Tone::Plain, false, true, Act::SCycle("open_welcome"));
}
