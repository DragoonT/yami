// Вкладка «музыка»: визуализатор плитками (каждая живая), обложка, модуль бара, всплывашка по наведению,
// окно музыки, текст песни. Играет музыка — образцы слушают её, тихо — стоят на снимке звука и
// оживают под курсором.

use crate::app::State;
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::settings::{num_btn, num_text, opt_btn, title};
use crate::spectrum::Spectrum;
use crate::ui::{Act, Cur, Tone, Ui};
use crate::widgets::name_of;
use crate::{cover, music, songtext, viz};

const GAP: i32 = 10;

/// рамка плитки-выбора и подпись под ней; возвращает место внутри
fn tile(ui: &mut Ui, r: R, name: &str, on: bool, act: Act) -> R {
    let t = ui.t;
    let hov = ui.hover(r);
    ui.note(name, "", r);
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, if on { t.red } else if hov { t.text_faint } else { t.border }));
    if on {
        ui.cv.outline(r.inset(1), t.red, 1);
    }
    let foot = R::new(r.x + 4, r.bottom() - 21, r.w - 8, 18);
    ui.text_center(PX, foot, name, if on { t.text_hi } else { t.text_dim });
    ui.zone(r, act, Cur::Pointer);
    R::new(r.x + 6, r.y + 6, r.w - 12, r.h - 28)
}

fn slider(ui: &mut Ui, st: &State, r: R, name: &str, key: &'static str, text: &str) {
    let Some(&(k, from, to, seg)) = music::RANGES.iter().find(|x| x.0 == key) else { return };
    let v = st.set.music.get(k);
    ui.slider(r, name, (v - from) / (to - from), text, seg, Act::SSlider(k, from, to, seg));
}

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let m = &s.music;
    let half = (b.w - 20) / 2;
    let x2 = b.x + half + 20;
    let c = t.red;

    // ── визуализатор
    let mut y = title(ui, b.x, b.y, b.w, "визуализатор");
    let cols = 4;
    let (tw, th) = ((b.w - (cols - 1) * GAP) / cols, 92);
    let rows = (viz::STYLES.len() as i32 + cols - 1) / cols;
    let grid = R::new(b.x, y, b.w, rows * (th + GAP));
    // тихо — снимок; под курсором он движется
    let live = st.viz.on;
    let moving = !live && ui.hover(grid) && s.anim() && !st.still;
    ui.anim |= moving;
    let quiet = (!live).then(|| Spectrum::mock(if moving { st.started.elapsed().as_secs_f32() } else { 1.3 }));
    let v = quiet.as_ref().unwrap_or(&st.viz);
    for (i, (id, name)) in viz::STYLES.iter().enumerate() {
        let i = i as i32;
        let r = R::new(b.x + i % cols * (tw + GAP), y + i / cols * (th + GAP), tw, th);
        let q = tile(ui, r, name, s.media_viz == *id, Act::SPlace("mus_viz", id));
        viz::draw_of(ui, st, v, q, id, c);
    }
    y += grid.h;
    ui.toggle(R::new(b.x, y, half, 40), "показывать", "выкл — звук не слушается вовсе", s.media_viz != "off", Act::SPlace("mus_viz", if s.media_viz == "off" { "bars" } else { "off" }));
    ui.toggle(R::new(x2, y, half, 40), "вспышки на удар", "бас подсвечивает всё", m.beat, Act::SBool("mus_beat"));
    y += 46;
    opt_btn(ui, R::new(b.x, y, half, 26), "цвета", name_of(viz::COLORS, &m.color), Act::SCycle("mus_color"));
    num_btn(ui, R::new(x2, y, half, 26), "размер клетки", s.num("mus_cell"), "mus_cell");
    y += 34;
    slider(ui, st, R::new(b.x, y, half, 40), "чувствительность", "mus_gain", &format!("×{:.1}", m.gain));
    slider(ui, st, R::new(x2, y, half, 40), "плавность", "mus_smooth", &format!("{:.0}%", m.smooth * 100.0));
    y += 46;
    ui.toggle(R::new(b.x, y, half, 26), "пики", "", m.peaks, Act::SBool("mus_peaks"));
    ui.toggle(R::new(x2, y, half, 26), "отражение", "", m.reflect, Act::SBool("mus_reflect"));
    y += 32;
    ui.toggle(R::new(b.x, y, half, 26), "искры", "", m.sparks, Act::SBool("mus_sparks"));
    opt_btn(ui, R::new(x2, y, half, 26), "кадров в секунду", if m.fps <= 30 { "30" } else { "60" }, Act::SCycle("mus_fps"));
    y += 42;

    // ── обложка
    y = title(ui, b.x, y, b.w, "обложка");
    let th = 126;
    for (i, (id, name)) in cover::STYLES.iter().enumerate() {
        let r = R::new(b.x + i as i32 * (tw + GAP), y, tw, th);
        let q = tile(ui, r, name, m.cover == *id, Act::SPlace("mus_cover", id));
        // вместе с выехавшей пластинкой — по центру
        let side = q.h.min(q.w * 5 / 7);
        let x = q.x + (q.w - side - cover::extra(id, side)) / 2;
        cover::draw(ui, st, R::new(x, q.y + (q.h - side) / 2, side, side), id);
    }
    y += th + GAP;
    ui.toggle(R::new(b.x, y, half, 40), "окна в цветах обложки", "всплывашки и модуль бара", m.tint, Act::SBool("mus_tint"));
    ui.toggle(R::new(x2, y, half, 40), "свет от обложки", "мягкий, в такт басу", m.glow, Act::SBool("mus_glow"));
    y += 46;
    ui.toggle(R::new(b.x, y, half, 40), "обложки из сети", "по ссылке плеера; выкл — только файлы", s.media_art_net, Act::SBool("media_art_net"));
    opt_btn(ui, R::new(x2, y + 7, half, 26), "полоса позиции", name_of(music::SEEK, &m.seek), Act::SCycle("mus_seek"));
    y += 54;

    // ── бар
    y = title(ui, b.x, y, b.w, "модуль в баре");
    if !s.on_bar("media") {
        ui.text_in(PX, R::new(b.x, y, b.w - 210, 26), "сейчас его в баре нет", t.text_dim);
        ui.button(R::new(b.right() - 200, y, 200, 26), "поставить в бар", "plus", Tone::Primary, false, true, Act::SModNew("media".into()));
        y += 34;
    }
    opt_btn(ui, R::new(b.x, y, half, 26), "надпись", name_of(music::BAR_TEXT, &m.bar_text), Act::SCycle("mus_bar_text"));
    num_btn(ui, R::new(x2, y, half, 26), "ширина", s.num("mus_bar_width"), "mus_bar_width");
    y += 32;
    ui.toggle(R::new(b.x, y, half, 26), "обложка в баре", "", m.bar_cover, Act::SBool("mus_bar_cover"));
    ui.toggle(R::new(x2, y, half, 26), "длинное название едет", "", m.bar_scroll, Act::SBool("mus_bar_scroll"));
    y += 32;
    ui.toggle(R::new(b.x, y, half, 26), "нить позиции", "", m.bar_seek, Act::SBool("mus_bar_seek"));
    y += 42;

    // ── всплывашки
    y = title(ui, b.x, y, b.w, "всплывашка по наведению");
    ui.toggle(R::new(b.x, y, half, 40), "выпрыгивает под курсором", "навёл в баре — плеер, щелчок — окно", m.hover, Act::SBool("mus_hover"));
    slider(ui, st, R::new(x2, y, half, 40), "задержка", "mus_hover_ms", &crate::tf!("{} мс", "{} ms", "{} ms", m.hover_ms));
    y += 46;
    opt_btn(ui, R::new(b.x, y, half, 26), "вид", name_of(music::HOVER, &m.hover_view), Act::SCycle("mus_hover_view"));
    ui.toggle(R::new(x2, y, half, 26), "строка песни в ней", "", m.hover_lyrics, Act::SBool("mus_hover_lyrics"));
    y += 32;
    opt_btn(ui, R::new(b.x, y, half, 26), "большое окно", name_of(crate::config::MEDIA_VIEWS, &s.media_view), Act::SCycle("media_view"));
    y += 42;

    // ── текст песни
    y = title(ui, b.x, y, b.w, "текст песни");
    let r = R::new(b.x, y, b.w, 104);
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, t.border));
    let q = r.inset(12);
    if songtext::synced(st).is_some() {
        songtext::stage(ui, st, q, m.lyr_size as u16, true);
    } else {
        songtext::sample(ui, st, q);
    }
    y += 114;
    opt_btn(ui, R::new(b.x, y, half, 26), "шрифт", &crate::dialfont::label(crate::dialfont::LYRICS, &m.lyr_font), Act::FPick(crate::dialfont::LYRICS));
    opt_btn(ui, R::new(x2, y, half, 26), "размер", &format!("{} px", m.lyr_size), Act::SCycle("mus_lyr_size"));
    y += 32;
    opt_btn(ui, R::new(b.x, y, half, 26), "подсветка", name_of(songtext::ANIMS, &m.lyr_anim), Act::SCycle("mus_lyr_anim"));
    opt_btn(ui, R::new(x2, y, half, 26), "цвет", name_of(songtext::COLORS, &m.lyr_color), Act::SCycle("mus_lyr_color"));
    y += 32;
    opt_btn(ui, R::new(b.x, y, half, 26), "выравнивание", name_of(songtext::ALIGNS, &m.lyr_align), Act::SCycle("mus_lyr_align"));
    let shift = crate::tf!("{} с", "{} s", "{} s", format!("{:+.1}", m.lyr_shift as f32 / 1000.0));
    num_text(ui, R::new(x2, y, half, 26), "раньше или позже", &shift, Act::SNum("mus_lyr_shift", -1), Act::SNum("mus_lyr_shift", 1));
    y += 40;
    ui.toggle(R::new(b.x, y, half, 40), "искать в сети", "lrclib.net; выкл — плеер и .lrc", s.lyrics_net, Act::SBool("lyrics_net"));
    opt_btn(ui, R::new(x2, y + 7, half, 26), "совпадение", name_of(crate::lyrfind::MATCH, &m.lyr_match), Act::SCycle("mus_lyr_match"));
    y += 48;
    ui.wrap(PX, R::new(b.x, y, b.w, 40), "«точно» — только та самая запись, «свободно» — ещё каверы, концерты и ремиксы", t.text_faint, 2);
    y += 26;
    let l = &st.lyrics;
    let busy = l.busy || !l.done;
    let what = if st.media.title.is_empty() {
        "тишина — ничего не играет"
    } else if busy {
        "ищу текст…"
    } else if l.failed {
        "служба текстов не ответила"
    } else if l.instrumental {
        "без слов — только музыка"
    } else if l.lines.is_empty() {
        "текста не нашлось"
    } else if l.synced {
        "текст есть, с метками времени"
    } else {
        "текст есть, без меток времени"
    };
    ui.text_in(PX, R::new(b.x, y, half, 28), what, t.text_dim);
    ui.button(R::new(x2, y, half, 28), "другой текст", "reboot", Tone::Plain, false, s.lyrics_net && !busy && !st.media.title.is_empty(), Act::LyrNext);
}
