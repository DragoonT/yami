// Появление и закрытие окон программ в niri (настройки → анимации → «программы»): те же узоры, что у
// панелей шелла (gfx::Reveal), но шейдером композитора — в rules.kdl. Узор, клетка и длительность по
// умолчанию уже записаны в base.kdl, тогда здесь ни строки. Пороги повторяют dissolve_rect_as в px:
// t — когда клетка появляется, 0..1.

use crate::config::Settings;

const HEAD: &str = r#"            float ybayer2(vec2 c) { vec2 d = mod(c, 2.0); return 2.0 * d.x + 3.0 * d.y - 4.0 * d.x * d.y; }
            float ybayer(vec2 c) { return (16.0 * ybayer2(c) + 4.0 * ybayer2(floor(c / 2.0)) + ybayer2(floor(c / 4.0)) + 0.5) / 64.0; }
            float yhash(vec2 c) { return fract(sin(dot(mod(c, 289.0) + niri_random_seed * 7.0, vec2(12.9898, 78.233))) * 4375.85453); }
"#;

/// порог клетки c из n клеток окна
fn threshold(id: &str) -> &'static str {
    match id {
        "blocks" => "return ybayer(floor(c / 2.0));",
        "scan" => "return (8.0 * mod(c.y, 2.0) + 4.0 * mod(floor(c.y / 2.0), 2.0) + 2.0 * mod(floor(c.y / 4.0), 2.0) + mod(floor(c.y / 8.0), 2.0)) / 16.0;",
        "noise" => "return yhash(c);",
        "wipe" => "return (c.x + c.y) / (n.x + n.y) * 0.82 + ybayer(c) * 0.18;",
        "iris" => "return length(c - n * 0.5) / length(n * 0.5) * 0.85 + ybayer(c) * 0.15;",
        "split" => "return abs(c.x - n.x * 0.5) / (n.x * 0.5) * 0.85 + ybayer(c) * 0.15;",
        "rain" => "return yhash(vec2(floor(c.x / 2.0), 7.0)) * 0.5 + c.y / n.y * 0.5;",
        "diamond" => "vec2 d = abs(mod(c, 10.0) - 5.0); return (d.x + d.y) / 10.0 * 0.7 + (c.x + c.y) / (n.x + n.y) * 0.3;",
        "spiral" => "vec2 d = c - floor(n * 0.5); float m = max(abs(d.x), abs(d.y)); float a = d.y == -m ? d.x + m : d.x == m ? d.y + 3.0 * m : d.y == m ? 5.0 * m - d.x : 7.0 * m - d.y; return (floor(m / 4.0) + a / max(8.0 * m, 1.0)) / (floor(max(n.x, n.y) / 8.0) + 1.0);",
        _ => "return ybayer(c);",
    }
}

/// узорам, которые идут через всё окно, нужно больше времени, чем ряби на месте
fn ms(s: &Settings, id: &str) -> i32 {
    let k = if matches!(id, "wipe" | "iris" | "split" | "rain" | "diamond" | "spiral") { 1.8 } else { 1.0 };
    (s.anim_ms("apps") * k).round().clamp(30.0, 2000.0) as i32
}

fn shader(id: &str, closing: bool, cell: i32, zoom: bool) -> String {
    let (func, seen) = if closing { ("close_color", "1.0 - niri_clamped_progress") } else { ("open_color", "niri_clamped_progress") };
    if id == "fade" {
        // без пикселей: проступает и чуть подрастает
        let from = if zoom { 0.94 } else { 1.0 };
        return format!(
            "            vec4 {func}(vec3 coords_geo, vec3 size_geo) {{\n                float k = {seen};\n                k = 1.0 - (1.0 - k) * (1.0 - k);\n                vec2 at = (coords_geo.xy - 0.5) / mix({from:.2}, 1.0, k) + 0.5;\n                return texture2D(niri_tex, (niri_geo_to_tex * vec3(at, 1.0)).st) * k;\n            }}\n"
        );
    }
    let tint = if closing { "color.rgb *= 0.4 + k * 0.6;" } else { "color.rgb = mix(color.rgb, vec3(color.a), (1.0 - clamp((k - t) / 0.12, 0.0, 1.0)) * 0.35);" };
    let code = threshold(id);
    format!(
        "{HEAD}            float ywhen(vec2 c, vec2 n) {{ {code} }}\n            vec4 {func}(vec3 coords_geo, vec3 size_geo) {{\n                if (coords_geo.x < 0.0 || coords_geo.x > 1.0 || coords_geo.y < 0.0 || coords_geo.y > 1.0)\n                    return vec4(0.0);\n                float k = {seen};\n                float t = ywhen(floor(coords_geo.xy * size_geo.xy / {cell}.0), max(floor(size_geo.xy / {cell}.0), 2.0)) * 0.88;\n                if (k <= t)\n                    return vec4(0.0);\n                vec4 color = texture2D(niri_tex, (niri_geo_to_tex * coords_geo).st);\n                {tint}\n                return color;\n            }}\n"
    )
}

pub fn kdl(s: &Settings, l: &mut Vec<String>) {
    // лёгкий режим пишет своё (lite.rs)
    if s.lite {
        return;
    }
    if !s.animations {
        for x in ["// animations are off (settings → animations)", "animations { off; }", ""] {
            l.push(x.into());
        }
        return;
    }
    let (open, close) = (s.reveal_for("apps", false), s.reveal_for("apps", true));
    let close = if s.anim_close { close } else { "none" };
    let grain = s.reveal_grain.clamp(1, 4);
    let speed = s.anim_ms("apps") / crate::config::anim_base("apps");
    let base = open == "dither" && close == "dither" && grain == 1 && (speed - 1.0).abs() < 0.01;
    if base && !s.stacking {
        return;
    }
    l.push("// windows of programs (settings → animations)".into());
    l.push("animations {".into());
    if s.stacking {
        // окна едут той же пружиной, что и шапки шелла (titles.rs); пока окно в руке — без неё (App::hold_still)
        l.push("    // desk mode: one spring for windows and their title bars; off while a window is dragged".into());
        l.push(crate::config::GLIDE_KDL.into());
    }
    for (name, id, closing) in [("window-open", open, false), ("window-close", close, true)] {
        if base {
            break;
        }
        if id == "none" {
            l.push(format!("    {name} {{ off; }}"));
            continue;
        }
        l.push(format!("    {name} {{"));
        l.push(format!("        duration-ms {}", ms(s, id)));
        l.push("        curve \"linear\"".into());
        l.push(format!("        custom-shader r#\"\n{}        \"#", shader(id, closing, 4 * grain, s.anim_of("apps").motion)));
        l.push("    }".into());
    }
    l.push("}".into());
    l.push(String::new());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::REVEALS;

    /// одинаковые блоки в одном файле niri не принимает — и остаётся без всего конфига
    #[test]
    fn every_block_is_written_once() {
        for bits in 0..64u32 {
            let on = |n: u32| bits >> n & 1 == 1;
            let mut s = Settings { stacking: on(0), lite: on(1), animations: !on(2), anim_close: !on(3), ..Default::default() };
            if on(4) {
                s.reveal = "fade".into();
            }
            if on(5) {
                s.preset = "plain".into();
                s.win_radius = 8;
            }
            s.sanitize();
            for lvl in [0, 9] {
                let k = s.fx_kdl(lvl, on(3));
                let mut seen = std::collections::HashSet::new();
                for n in k.lines().filter(|l| l.ends_with('}') || l.ends_with('{')).filter(|l| !l.starts_with([' ', '/', '}'])).filter_map(|l| l.split([' ', '{']).next()) {
                    assert!(matches!(n, "window-rule" | "layer-rule") || seen.insert(n), "{n} twice: {bits:b}");
                }
                assert_eq!(k.contains(crate::config::GLIDE_KDL), s.stacking && s.anim(), "{bits:b}");
            }
        }
    }

    #[test]
    fn only_what_differs_from_the_base_config_is_written() {
        assert!(!Settings::default().fx_kdl(0, false).contains("custom-shader"));
        for id in REVEALS {
            let mut s = Settings { reveal: id.into(), ..Default::default() };
            s.sanitize();
            assert_eq!(s.reveal, id);
            let k = s.fx_kdl(0, false);
            match id {
                "dither" => assert!(!k.contains("custom-shader")),
                "none" => assert!(k.contains("window-open { off; }") && k.contains("window-close { off; }")),
                _ => assert_eq!(k.matches("custom-shader").count(), 2, "{id}"),
            }
            assert_eq!(k.matches('{').count(), k.matches('}').count(), "{id}");
        }
        let s = Settings { animations: false, ..Default::default() };
        assert!(s.fx_kdl(0, false).contains("animations { off; }"));
    }
}
