// Калькулятор лаунчера: выражение в поиске («2+2*3», «=sqrt(2)») считается на лету, Enter копирует ответ. Свой разбор рекурсивным спуском:
// + - * / % ^, скобки, унарный минус, десятичная точка или запятая, 0x/0b, константы pi и e,
// функции sqrt abs round floor ceil ln log sin cos tan. Ни потоков, ни crate'ов.

/// перевод единиц измерения: «180 cm to ft», «32 c to f», «512 mb in gb», «2.5 kg -> lb»
pub fn convert(q: &str) -> Option<(String, String)> {
    let q = q.trim().trim_start_matches('=').trim();
    let low = q.to_lowercase();
    let (lhs, rhs) = low.split_once(" to ").or_else(|| low.split_once(" in ")).or_else(|| low.split_once(" -> ")).or_else(|| low.split_once(" в "))?; // i18n-ok
    let lhs = lhs.trim();
    let to = rhs.trim();
    if lhs.is_empty() || to.is_empty() || to.contains(' ') {
        return None;
    }
    // отделить число (или выражение без пробелов) от исходной единицы: «180 cm» или «180cm»
    let (num_s, from) = if let Some((a, b)) = lhs.rsplit_once(char::is_whitespace) {
        (a.trim(), b.trim())
    } else {
        let split = lhs.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ',' | '-' | '+'))?;
        (&lhs[..split], lhs[split..].trim())
    };
    if num_s.is_empty() || from.is_empty() {
        return None;
    }
    let val: f64 = num_s.replace(',', ".").parse().ok()?;
    if !val.is_finite() {
        return None;
    }
    let res = convert_units(val, from, to)?;
    if !res.is_finite() {
        return None;
    }
    let num = format(res);
    let label = unit_label(to);
    Some((format!("{num} {label}"), num))
}

fn unit_label(u: &str) -> &str {
    match u {
        "°c" | "celsius" => "°C",
        "°f" | "fahrenheit" => "°F",
        "k" | "kelvin" => "K",
        "c" => "°C",
        "f" => "°F",
        _ => u,
    }
}

fn convert_units(v: f64, from: &str, to: &str) -> Option<f64> {
    // температура (нелинейная)
    let temp = |u: &str| match u {
        "c" | "°c" | "celsius" => Some(0u8),
        "f" | "°f" | "fahrenheit" => Some(1),
        "k" | "kelvin" => Some(2),
        _ => None,
    };
    if let (Some(a), Some(b)) = (temp(from), temp(to)) {
        let c = match a {
            0 => v,
            1 => (v - 32.0) * 5.0 / 9.0,
            _ => v - 273.15,
        };
        return Some(match b {
            0 => c,
            1 => c * 9.0 / 5.0 + 32.0,
            _ => c + 273.15,
        });
    }
    // линейные группы: (группа, коэффициент к базовой единице)
    let lin = |u: &str| -> Option<(u8, f64)> {
        Some(match u {
            // длина (база: метр)
            "mm" => (1, 1e-3),
            "cm" => (1, 1e-2),
            "m" => (1, 1.0),
            "km" => (1, 1e3),
            "in" | "inch" | "inches" => (1, 0.0254),
            "ft" | "foot" | "feet" => (1, 0.3048),
            "yd" => (1, 0.9144),
            "mi" | "mile" | "miles" => (1, 1609.344),
            // масса (база: грамм)
            "mg" => (2, 1e-3),
            "g" => (2, 1.0),
            "kg" => (2, 1e3),
            "t" => (2, 1e6),
            "oz" => (2, 28.349523125),
            "lb" | "lbs" => (2, 453.59237),
            // данные (база: байт)
            "b" | "bytes" => (3, 1.0),
            "kb" => (3, 1e3),
            "mb" => (3, 1e6),
            "gb" => (3, 1e9),
            "tb" => (3, 1e12),
            "kib" => (3, 1024.0),
            "mib" => (3, 1024.0 * 1024.0),
            "gib" => (3, 1024.0 * 1024.0 * 1024.0),
            "tib" => (3, 1024.0 * 1024.0 * 1024.0 * 1024.0),
            // время (база: секунда)
            "ms" => (4, 1e-3),
            "s" | "sec" => (4, 1.0),
            "min" => (4, 60.0),
            "h" | "hr" | "hrs" => (4, 3600.0),
            "d" | "day" | "days" => (4, 86400.0),
            // скорость (база: м/с)
            "m/s" | "mps" => (5, 1.0),
            "km/h" | "kmh" | "kph" => (5, 1.0 / 3.6),
            "mph" => (5, 0.44704),
            "kn" | "kt" => (5, 1852.0 / 3600.0),
            // углы (база: градус)
            "deg" => (6, 1.0),
            "rad" => (6, 180.0 / std::f64::consts::PI),
            _ => return None,
        })
    };
    let ((g1, k1), (g2, k2)) = (lin(from)?, lin(to)?);
    (g1 == g2).then_some(v * k1 / k2)
}

/// выражение ли это вообще: «=» в начале, конвертер единиц или цифры с оператором. Иначе обычный
/// поиск программ («7zip», «2048») не превращается в калькулятор.
pub fn looks_like(q: &str) -> bool {
    if convert(q).is_some() {
        return true;
    }
    let q = q.trim();
    if let Some(r) = q.strip_prefix('=') {
        return !r.trim().is_empty();
    }
    let has_digit = q.chars().any(|c| c.is_ascii_digit());
    let has_op = q.chars().skip(1).any(|c| "+-*/%^×÷".contains(c)) || q.contains('(');
    let only = q.chars().all(|c| c.is_ascii_alphanumeric() || " .,+-*/%^()×÷_".contains(c));
    has_digit && has_op && only
}

/// посчитать; None — не выражение или ошибка (деление на ноль, лишняя скобка)
pub fn eval(q: &str) -> Option<f64> {
    let q = q.trim().trim_start_matches('=');
    let src: Vec<char> = q.chars().map(|c| match c {
        '×' => '*',
        '÷' => '/',
        ',' => '.',
        c => c.to_ascii_lowercase(),
    }).filter(|c| !c.is_whitespace()).collect();
    if src.is_empty() || src.len() > 256 {
        return None;
    }
    let mut p = P { s: &src, i: 0, depth: 0 };
    let v = p.sum()?;
    (p.i == src.len() && v.is_finite()).then_some(v)
}

/// ответ для строки: до 12 значащих цифр, без хвостовых нулей и «-0»
pub fn format(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() >= 1e15 || v.abs() < 1e-9 {
        return format!("{v:e}");
    }
    let digits = (12 - v.abs().log10().floor() as i32 - 1).clamp(0, 12) as usize;
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

struct P<'a> {
    s: &'a [char],
    i: usize,
    /// вложенность скобок и функций: «((((…» в тысячу уровней не уронит стек
    depth: u32,
}

impl P<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        loop {
            if self.eat('+') {
                v += self.product()?;
            } else if self.eat('-') {
                v -= self.product()?;
            } else {
                return Some(v);
            }
        }
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v *= self.unary()?;
            } else if self.eat('/') {
                let d = self.unary()?;
                if d == 0.0 {
                    return None;
                }
                v /= d;
            } else if self.eat('%') {
                let d = self.unary()?;
                if d == 0.0 {
                    return None;
                }
                v %= d;
            } else {
                return Some(v);
            }
        }
    }
    /// минус слабее степени: -3^2 = -9
    fn unary(&mut self) -> Option<f64> {
        if self.eat('-') {
            return Some(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        self.power()
    }
    /// степень правоассоциативна: 2^3^2 = 2^9; показатель может быть отрицательным
    fn power(&mut self) -> Option<f64> {
        let b = self.atom()?;
        if self.eat('^') {
            let e = self.unary()?;
            return Some(b.powf(e));
        }
        Some(b)
    }
    fn atom(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let r = self.atom_inner();
        self.depth -= 1;
        r
    }
    fn atom_inner(&mut self) -> Option<f64> {
        if self.eat('(') {
            let v = self.sum()?;
            return self.eat(')').then_some(v);
        }
        let c = self.peek()?;
        if c.is_ascii_digit() || c == '.' {
            return self.number();
        }
        if c.is_ascii_alphabetic() {
            let start = self.i;
            while self.peek().is_some_and(|c| c.is_ascii_alphanumeric()) {
                self.i += 1;
            }
            let name: String = self.s[start..self.i].iter().collect();
            return match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                _ => {
                    let f: fn(f64) -> f64 = match name.as_str() {
                        "sqrt" => f64::sqrt,
                        "abs" => f64::abs,
                        "round" => f64::round,
                        "floor" => f64::floor,
                        "ceil" => f64::ceil,
                        "ln" => f64::ln,
                        "log" => f64::log10,
                        "sin" => f64::sin,
                        "cos" => f64::cos,
                        "tan" => f64::tan,
                        _ => return None,
                    };
                    let a = self.atom()?;
                    Some(f(a))
                }
            };
        }
        None
    }
    fn number(&mut self) -> Option<f64> {
        // 0x1f, 0b101
        if self.peek() == Some('0') && matches!(self.s.get(self.i + 1), Some('x') | Some('b')) {
            let radix = if self.s[self.i + 1] == 'x' { 16 } else { 2 };
            self.i += 2;
            let start = self.i;
            while self.peek().is_some_and(|c| c.is_digit(radix)) {
                self.i += 1;
            }
            let t: String = self.s[start..self.i].iter().collect();
            return u64::from_str_radix(&t, radix).ok().map(|v| v as f64);
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            self.i += 1;
        }
        let t: String = self.s[start..self.i].iter().collect();
        t.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic() {
        assert_eq!(eval("2+2*3"), Some(8.0));
        assert_eq!(eval("(2+2)*3"), Some(12.0));
        assert_eq!(eval("2^3^2"), Some(512.0));
        assert_eq!(eval("-3^2"), Some(-9.0));
        assert_eq!(eval("2^-1"), Some(0.5));
        assert_eq!(eval("10 % 4"), Some(2.0));
        assert_eq!(eval("1,5*2"), Some(3.0));
        assert_eq!(eval("0x10+0b11"), Some(19.0));
        assert_eq!(eval("=sqrt(16)"), Some(4.0));
        assert_eq!(eval("6×7"), Some(42.0));
        assert_eq!(eval("1/0"), None);
        assert_eq!(eval("(1+2"), None);
        assert_eq!(eval("foo(2)"), None);
        assert_eq!(eval(&"(".repeat(500)), None);
    }
    #[test]
    fn detect() {
        assert!(looks_like("2+2"));
        assert!(looks_like("= pi"));
        assert!(!looks_like("7zip"));
        assert!(!looks_like("2048"));
        assert!(!looks_like("firefox"));
        assert!(!looks_like("-5"));
    }
    #[test]
    fn fmt() {
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(1.0 / 3.0), "0.333333333333");
        assert_eq!(format(42.0), "42");
        assert_eq!(format(-0.0), "0");
    }

    #[test]
    fn unit_converter() {
        assert_eq!(convert("0 c to f").map(|x| x.0).as_deref(), Some("32 °F"));
        assert_eq!(convert("212 f -> c").map(|x| x.0).as_deref(), Some("100 °C"));
        assert_eq!(convert("1 km to m").map(|x| x.0).as_deref(), Some("1000 m"));
        assert_eq!(convert("1024 mib to gib").map(|x| x.0).as_deref(), Some("1 gib"));
        assert_eq!(convert("100 kg in lb").map(|x| x.1.starts_with("220.46")), Some(true));
        assert_eq!(convert("90 min to h").map(|x| x.0).as_deref(), Some("1.5 h"));
        assert_eq!(convert("10 km to kg"), None);
        assert!(looks_like("32 c to f"));
    }
}
