// Полка файлов, чистка: сведения о том, кто, где и чем снял, вынимаются из картинки, не трогая ни одной точки, —
// файл разбирается на куски, лишние не переписываются. jpg, png, webp, gif, jxl; у avif и heic всё держится на
// смещениях, поэтому там лишнее затирается на месте. Поворот и цветовой профиль остаются. Видео и звук чистит
// ffmpeg без перекодирования (squeeze.rs), здесь — только разбор его меток. Файл чужой: за край не читаем никогда.

/// что нашлось внутри
pub type Found = u8;
pub const PLACE: Found = 1;
pub const CAMERA: Found = 2;
pub const AUTHOR: Found = 4;
pub const DATE: Found = 8;
pub const PROGRAM: Found = 16;
pub const OTHER: Found = 32;
/// то, что выдаёт человека: об этом полка говорит заранее
pub const TELLS: Found = PLACE | CAMERA | AUTHOR;

const NAMES: &[(Found, &str)] = &[(PLACE, "место съёмки"), (CAMERA, "камера"), (AUTHOR, "автор"), (DATE, "дата"), (PROGRAM, "программа"), (OTHER, "прочее")];

/// «место, камера, дата»: не больше четырёх, важное первым
pub fn names(f: Found) -> String {
    NAMES.iter().filter(|n| f & n.0 != 0).take(4).map(|n| crate::i18n::tr(n.1)).collect::<Vec<_>>().join(", ")
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const EXIF: &[u8] = b"Exif\0\0";

fn be32(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// число из n байт (0–8), старший первым
fn be(b: &[u8], i: usize, n: usize) -> Option<usize> {
    let s = b.get(i..i.checked_add(n)?).filter(|_| n <= 8)?;
    usize::try_from(s.iter().fold(0u64, |a, x| a << 8 | *x as u64)).ok()
}

fn has(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

// ── что внутри ──────────────────────────────────────────────────────────────

/// Exif: что в нём сказано и как повёрнута картинка (1 — никак)
fn exif(b: &[u8]) -> (Found, u8) {
    let b = b.strip_prefix(EXIF).unwrap_or(b);
    let little = match b.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        // не разобрать — значит, прочее, но затёртое нулями уже пусто
        _ => return (if b.iter().all(|x| *x == 0) { 0 } else { OTHER }, 1),
    };
    let num = |i: usize, n: usize| -> Option<usize> {
        let s = b.get(i..i.checked_add(n)?)?;
        let add = |a: usize, x: &u8| a << 8 | *x as usize;
        Some(if little { s.iter().rev().fold(0, add) } else { s.iter().fold(0, add) })
    };
    let (mut found, mut turn) = (0, 1u8);
    let mut left: Vec<(usize, u8)> = num(4, 4).map(|i| (i, 0)).into_iter().collect();
    // оглавлений бывает четыре-пять; больше — файл водит по кругу
    let mut seen = 0;
    while let Some((at, kind)) = left.pop() {
        seen += 1;
        let Some(n) = num(at, 2).filter(|_| seen <= 8 && at >= 8) else { continue };
        for k in 0..n {
            let i = at + 2 + k * 12;
            let (Some(tag), Some(val)) = (num(i, 2), num(i + 8, 4)) else { break };
            match (kind, tag) {
                (0, 0x0112) => turn = num(i + 8, 2).filter(|v| (1..=8).contains(v)).unwrap_or(1) as u8,
                (0, 0x8769) => left.push((val, 1)),
                (0, 0x8825) => left.push((val, 2)),
                // версия раздела места бывает и без самого места
                (2, 0) => {}
                (2, 0x1d) => found |= DATE,
                (2, _) => found |= PLACE,
                // второе оглавление — уменьшенная копия, часто ещё до обрезки
                (3, _) => found |= OTHER,
                (_, 0x010f | 0x0110 | 0xa431..=0xa435 | 0x927c | 0xc614) => found |= CAMERA,
                (_, 0x013b | 0x8298 | 0xa430 | 0x9c9d) => found |= AUTHOR,
                (_, 0x0132 | 0x9003 | 0x9004) => found |= DATE,
                (_, 0x0131 | 0x000b) => found |= PROGRAM,
                // размер, плотность, цвет — о самой картинке, а не о человеке
                (_, 0x0100..=0x0103 | 0x0106 | 0x0115 | 0x011a | 0x011b | 0x0128 | 0x0213 | 0x9000 | 0x9101 | 0xa000..=0xa003 | 0xa005) => {}
                _ => found |= OTHER,
            }
        }
        if kind == 0 {
            if let Some(next) = num(at + 2 + n * 12, 4).filter(|v| *v > 0) {
                left.push((next, 3));
            }
        }
    }
    (found, turn)
}

/// Exif, в котором остался один поворот
fn turned(o: u8) -> Vec<u8> {
    let mut v = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    v.extend([o, 0, 0, 0, 0, 0, 0, 0]);
    v
}

fn xmp(b: &[u8]) -> Found {
    if b.iter().all(|c| c.is_ascii_whitespace()) {
        return 0;
    }
    let l: &[(&[u8], Found)] = &[
        (b"GPSL", PLACE),
        (b"photoshop:City", PLACE),
        (b"LocationShown", PLACE),
        (b"tiff:Make", CAMERA),
        (b"tiff:Model", CAMERA),
        (b"SerialNumber", CAMERA),
        (b"dc:creator", AUTHOR),
        (b"dc:rights", AUTHOR),
        (b"CreateDate", DATE),
        (b"DateTimeOriginal", DATE),
        (b"CreatorTool", PROGRAM),
    ];
    l.iter().filter(|(w, _)| has(b, w)).fold(OTHER, |a, x| a | x.1)
}

/// подпись png: «Author\0…»
fn text(b: &[u8]) -> Found {
    let key = b.split(|c| *c == 0).next().unwrap_or(b).to_ascii_lowercase();
    match key.as_slice() {
        b"author" | b"copyright" => AUTHOR,
        b"creation time" | b"date:create" | b"date:modify" | b"date:timestamp" => DATE,
        b"software" => PROGRAM,
        b"xml:com.adobe.xmp" => xmp(b),
        _ => OTHER,
    }
}

/// метка видео или звука из ffprobe; служебное (язык, марка контейнера) — не о человеке
pub fn tag(key: &str, val: &str) -> Found {
    let k = key.to_ascii_lowercase();
    let any = |l: &[&str]| l.iter().any(|w| k.contains(w));
    // дата «ноль» — её просто нет
    if val.trim().is_empty() || val.starts_with("1970-01-01") || val.starts_with("1904-01-01") {
        return 0;
    }
    if any(&["location", "gps", "iso6709", "xyz"]) {
        PLACE
    } else if any(&["language", "handler", "vendor", "brand", "minor_version", "duration", "bps", "number_of", "_statistics", "encoder", "alpha_mode", "stereo_mode", "timecode"]) {
        0
    } else if any(&["make", "model", "camera", "lens", "android", "device"]) {
        CAMERA
    } else if any(&["artist", "author", "composer", "copyright", "director", "performer", "publisher", "encoded_by"]) {
        AUTHOR
    } else if any(&["creation", "date", "year", "time"]) {
        DATE
    } else if any(&["software", "tool"]) {
        PROGRAM
    } else {
        OTHER
    }
}

// ── чистка ──────────────────────────────────────────────────────────────────

/// чистая картинка и то, что из неё ушло; None — вид незнаком или файл битый
pub fn image(b: &[u8]) -> Option<(Vec<u8>, Found)> {
    match b {
        _ if b.starts_with(b"\xff\xd8\xff") => jpeg(b),
        _ if b.starts_with(PNG) => png(b),
        _ if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") => webp(b),
        _ if b.starts_with(b"GIF8") => gif(b),
        _ if b.starts_with(b"\0\0\0\x0cJXL ") => jxl(b),
        // голый поток jxl: сведениям в нём нет места
        _ if b.starts_with(b"\xff\x0a") => Some((b.to_vec(), 0)),
        _ if b.get(4..8) == Some(b"ftyp") => heif(b),
        _ => None,
    }
}

/// куски jpeg до данных картинки и между её проходами; всё после конца — вторые снимки, видео, хвосты камер
fn jpeg(b: &[u8]) -> Option<(Vec<u8>, Found)> {
    let mut out = Vec::with_capacity(b.len());
    out.extend_from_slice(&b[..2]);
    let (mut i, mut found, mut turn) = (2, 0, 1);
    // где встанет поворот: сразу за JFIF, если он есть
    let mut slot = 2;
    let mut scans = 0;
    loop {
        if *b.get(i)? != 0xff {
            return None;
        }
        while *b.get(i)? == 0xff {
            i += 1;
        }
        let m = *b.get(i)?;
        i += 1;
        if m == 0xd9 {
            out.extend([0xff, 0xd9]);
            break;
        }
        if matches!(m, 0x01 | 0xd0..=0xd8) {
            continue;
        }
        let n = be(b, i, 2).filter(|n| *n >= 2)?;
        let part = b.get(i..i + n)?;
        let data = &part[2..];
        i += n;
        let keep = match m {
            0xe0 => data.starts_with(b"JFIF\0"),
            0xe2 => data.starts_with(b"ICC_PROFILE\0"),
            // без него краски cmyk и rgb прочтутся наизнанку
            0xee => data.starts_with(b"Adobe"),
            0xe1..=0xef | 0xfe => false,
            _ => true,
        };
        if keep {
            // уменьшенная копия внутри JFIF: сам заголовок без неё — 14 байт
            if m == 0xe0 && data.len() > 14 {
                found |= OTHER;
                out.extend([0xff, 0xe0, 0, 16]);
                out.extend_from_slice(&data[..12]);
                out.extend([0, 0]);
            } else {
                out.extend([0xff, m]);
                out.extend_from_slice(part);
            }
            if m == 0xe0 {
                slot = out.len();
            }
        } else if m == 0xe1 && data.starts_with(EXIF) {
            let (f, t) = exif(data);
            found |= f;
            if t != 1 {
                turn = t;
            }
        } else {
            found |= if m == 0xe1 { xmp(data) } else { OTHER };
        }
        if m == 0xda {
            scans += 1;
            let from = i;
            // до следующей метки: ff 00 — это сам байт, ff d0–d7 — счётчик внутри прохода
            i = loop {
                i += b.get(i..)?.iter().position(|x| *x == 0xff).unwrap_or(b.len());
                match b.get(i + 1) {
                    Some(0 | 0xd0..=0xd7) => i += 2,
                    Some(0xff) => i += 1,
                    Some(_) => break i,
                    // оборван на полуслове: просмотрщики такое показывают
                    None => {
                        out.extend_from_slice(b.get(from..)?);
                        return Some((put_turn(out, slot, turn), found));
                    }
                }
            };
            out.extend_from_slice(b.get(from..i)?);
        }
    }
    if i < b.len() && b[i..].iter().any(|x| *x != 0) {
        found |= OTHER;
    }
    (scans > 0).then(|| (put_turn(out, slot, turn), found))
}

fn put_turn(mut out: Vec<u8>, slot: usize, turn: u8) -> Vec<u8> {
    if turn != 1 {
        let t = turned(turn);
        let mut seg = vec![0xff, 0xe1, 0, (2 + EXIF.len() + t.len()) as u8];
        seg.extend_from_slice(EXIF);
        seg.extend(t);
        out.splice(slot..slot, seg);
    }
    out
}

fn crc(b: &[u8]) -> u32 {
    !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ *x as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
}

fn png(b: &[u8]) -> Option<(Vec<u8>, Found)> {
    let mut out = Vec::with_capacity(b.len());
    out.extend_from_slice(PNG);
    let (mut i, mut found) = (8usize, 0);
    loop {
        let end = i.checked_add(be32(b, i)?)?.checked_add(12)?;
        let part = b.get(i..end)?;
        let (name, data) = (&part[4..8], &part[8..part.len() - 4]);
        i = end;
        match name {
            b"eXIf" => {
                let (f, turn) = exif(data);
                found |= f;
                if turn != 1 {
                    let mut c = b"eXIf".to_vec();
                    c.extend(turned(turn));
                    out.extend(((c.len() - 4) as u32).to_be_bytes());
                    out.extend_from_slice(&c);
                    out.extend(crc(&c).to_be_bytes());
                }
            }
            b"tEXt" | b"zTXt" | b"iTXt" => found |= text(data),
            b"tIME" => found |= DATE,
            // цвет, прозрачность, плотность, кадры анимации
            b"tRNS" | b"gAMA" | b"cHRM" | b"sRGB" | b"iCCP" | b"cICP" | b"mDCV" | b"mDCv" | b"cLLI" | b"cLLi" | b"sBIT" | b"bKGD" | b"pHYs" | b"hIST" | b"sPLT" | b"acTL" | b"fcTL" | b"fdAT" => out.extend_from_slice(part),
            // заглавная первая — без куска картинки не будет
            _ if name[0].is_ascii_uppercase() => out.extend_from_slice(part),
            _ => found |= OTHER,
        }
        if name == b"IEND" {
            break;
        }
    }
    // после конца бывает остаток прежней, необрезанной картинки
    if i < b.len() {
        found |= OTHER;
    }
    Some((out, found))
}

fn webp(b: &[u8]) -> Option<(Vec<u8>, Found)> {
    let mut out = Vec::with_capacity(b.len());
    out.extend_from_slice(&b[..12]);
    let whole = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize;
    let end = whole.checked_add(8).filter(|e| *e <= b.len())?;
    let (mut i, mut found, mut flags, mut turn) = (12, 0, None, 1);
    while i + 8 <= end {
        let n = u32::from_le_bytes(b.get(i + 4..i + 8)?.try_into().ok()?) as usize;
        let stop = i.checked_add(8)?.checked_add(n)?;
        let data = b.get(i + 8..stop)?;
        let part = b.get(i..(stop + (n & 1)).min(b.len()))?;
        match &b[i..i + 4] {
            b"VP8X" => {
                flags = Some(out.len() + 8);
                out.extend_from_slice(part);
            }
            b"VP8 " | b"VP8L" | b"ALPH" | b"ANIM" | b"ANMF" | b"ICCP" => out.extend_from_slice(part),
            b"EXIF" => {
                let (f, t) = exif(data);
                found |= f;
                turn = t;
            }
            b"XMP " => found |= xmp(data),
            _ => found |= OTHER,
        }
        i = stop + (n & 1);
    }
    if end < b.len() {
        found |= OTHER;
    }
    if let Some(f) = flags.and_then(|i| out.get_mut(i)) {
        // биты «есть Exif» и «есть XMP»
        *f &= !0b1100;
        if turn != 1 {
            *f |= 0b1000;
            let t = turned(turn);
            out.extend_from_slice(b"EXIF");
            out.extend((t.len() as u32).to_le_bytes());
            out.extend(t);
        }
    }
    let n = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&n.to_le_bytes());
    Some((out, found))
}

fn gif(b: &[u8]) -> Option<(Vec<u8>, Found)> {
    let table = |f: u8| if f & 0x80 != 0 { 3usize << ((f & 7) + 1) } else { 0 };
    let mut i = 13 + table(*b.get(10)?);
    let mut out = Vec::with_capacity(b.len());
    out.extend_from_slice(b.get(..i)?);
    let mut found = 0;
    // цепочка кусочков «длина, байты» до нулевой длины
    let chain = |mut i: usize| -> Option<usize> {
        loop {
            let n = *b.get(i)? as usize;
            i += 1 + n;
            if n == 0 {
                return Some(i);
            }
        }
    };
    loop {
        let from = i;
        match *b.get(i)? {
            0x3b => {
                out.push(0x3b);
                i += 1;
                break;
            }
            0x2c => {
                i = chain(i + 11 + table(*b.get(i + 9)?))?;
                out.extend_from_slice(b.get(from..i)?);
            }
            0x21 => {
                let kind = *b.get(i + 1)?;
                i = chain(i + 2)?;
                let part = b.get(from..i)?;
                // повтор анимации — тоже «программа», но нужная
                if kind == 0xf9 || (kind == 0xff && matches!(part.get(3..14), Some(b"NETSCAPE2.0" | b"ANIMEXTS1.0"))) {
                    out.extend_from_slice(part);
                } else {
                    found |= if kind == 0xff && has(part, b"XMP DataXMP") { xmp(part) } else { OTHER };
                }
            }
            _ => return None,
        }
    }
    if i < b.len() && b[i..].iter().any(|x| *x != 0) {
        found |= OTHER;
    }
    Some((out, found))
}

/// коробка mp4 или jxl: имя, где началась, где её данные, где кончилась
type Boxed = ([u8; 4], usize, usize, usize);

/// коробки подряд
fn boxes(b: &[u8], from: usize, to: usize) -> Option<Vec<Boxed>> {
    let (mut i, mut l) = (from, vec![]);
    while i < to {
        let name: [u8; 4] = b.get(i + 4..i + 8)?.try_into().ok()?;
        let (head, n) = match be32(b, i)? {
            0 => (8, to - i),
            1 => (16, be(b, i + 8, 8)?),
            n => (8, n),
        };
        let end = i.checked_add(n).filter(|e| n >= head && *e <= to)?;
        l.push((name, i, i + head, end));
        i = end;
    }
    Some(l)
}

fn jxl(b: &[u8]) -> Option<(Vec<u8>, Found)> {
    let (mut out, mut found) = (Vec::with_capacity(b.len()), 0);
    for (name, i, data, end) in boxes(b, 0, b.len())? {
        match &name {
            // впереди — четыре байта смещения
            b"Exif" => found |= exif(b.get(data + 4..end).unwrap_or(&[])).0,
            b"xml " => found |= xmp(&b[data..end]),
            b"JXL " | b"ftyp" | b"jxlc" | b"jxlp" | b"jxll" | b"jxli" | b"jhgm" => out.extend_from_slice(&b[i..end]),
            // сжатые сведения; jbrd — рецепт прежнего jpeg вместе с его подписями
            _ => found |= OTHER,
        }
    }
    Some((out, found))
}

/// avif и heic: оглавление помнит смещения, поэтому длина файла не меняется
fn heif(b: &[u8]) -> Option<(Vec<u8>, Found)> {
    let mut out = b.to_vec();
    let mut found = 0;
    for (name, i, data, end) in boxes(b, 0, b.len())? {
        match &name {
            b"meta" => found |= items(b, &mut out, data + 4, end)?,
            b"uuid" | b"udta" => {
                found |= if has(&b[data..end], b"xmpmeta") { xmp(&b[data..end]) } else { OTHER };
                out[i + 4..i + 8].copy_from_slice(b"free");
                out[data..end].fill(0);
            }
            _ => {}
        }
    }
    Some((out, found))
}

/// предметы внутри meta: Exif и XMP затереть там, где они лежат
fn items(b: &[u8], out: &mut [u8], from: usize, to: usize) -> Option<Found> {
    let l = boxes(b, from, to)?;
    let find = |n: &[u8; 4]| l.iter().find(|x| x.0 == *n);
    let (Some(info), Some(loc)) = (find(b"iinf"), find(b"iloc")) else { return Some(0) };
    let idat = find(b"idat").map(|x| (x.2, x.3));
    let wide = if *b.get(info.2)? == 0 { 2 } else { 4 };
    // номер → это Exif
    let mut bad: Vec<(usize, bool)> = vec![];
    for (name, _, d, _) in boxes(b, info.2 + 4 + wide, info.3)? {
        let n = match *b.get(d)? {
            2 => 2,
            3 => 4,
            _ => continue,
        };
        let kind = b.get(d + 4 + n + 2..d + 4 + n + 6)?;
        if &name == b"infe" && matches!(kind, b"Exif" | b"mime" | b"uri ") {
            bad.push((be(b, d + 4, n)?, kind == b"Exif"));
        }
    }
    let (ver, mut i) = (*b.get(loc.2)?, loc.2 + 4);
    let sizes = be(b, i, 2)?;
    let (off, len, base) = (sizes >> 12, sizes >> 8 & 15, sizes >> 4 & 15);
    let index = if ver > 0 { sizes & 15 } else { 0 };
    i += 2;
    let id = if ver < 2 { 2 } else { 4 };
    let count = be(b, i, id)?;
    i += id;
    let mut found = 0;
    for _ in 0..count {
        let item = be(b, i, id)?;
        i += id;
        let inside = ver > 0 && be(b, i, 2)? & 15 == 1;
        i += if ver > 0 { 4 } else { 2 };
        let start = be(b, i, base)?;
        i += base;
        let parts = be(b, i, 2)?;
        i += 2;
        for _ in 0..parts {
            i += index;
            let (o, n) = (be(b, i, off)?, be(b, i + off, len)?);
            i += off + len;
            let Some((_, is_exif)) = bad.iter().find(|x| x.0 == item) else { continue };
            let (shift, end) = if inside { idat? } else { (0, b.len()) };
            let at = shift.checked_add(start)?.checked_add(o)?;
            let stop = if n == 0 { end } else { at.checked_add(n)? };
            let old = b.get(at..stop).filter(|_| stop <= end)?;
            if *is_exif {
                // впереди — смещение до самого Exif
                let skip = be32(old, 0).and_then(|s| s.checked_add(4)).filter(|s| *s < old.len()).unwrap_or(4.min(old.len()));
                found |= exif(&old[skip..]).0;
                let new = &mut out[at..stop];
                new.fill(0);
                // пустое, но верное оглавление: придирчивый просмотрщик не споткнётся
                if new.len() >= 18 {
                    new[4..14].copy_from_slice(b"MM\0*\0\0\0\x08\0\0");
                }
            } else {
                found |= xmp(old);
                out[at..stop].fill(b' ');
            }
        }
    }
    Some(found)
}

// ── прочее о jpeg ───────────────────────────────────────────────────────────

/// ширина, высота и число красок: ими pdf описывает страницу
pub fn jpeg_size(b: &[u8]) -> Option<(usize, usize, u8)> {
    let mut i = 2;
    if !b.starts_with(b"\xff\xd8") {
        return None;
    }
    loop {
        while *b.get(i)? == 0xff {
            i += 1;
        }
        let m = *b.get(i)?;
        if matches!(m, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            return Some((be(b, i + 6, 2)?, be(b, i + 4, 2)?, *b.get(i + 8)?)).filter(|s| s.0 > 0 && s.1 > 0);
        }
        i = i.checked_add(1)?.checked_add(be(b, i + 1, 2).filter(|n| *n >= 2 && m != 0xda)?)?;
    }
}

/// лежит ли картинка прямо: иначе её надо повернуть заранее
pub fn upright(b: &[u8]) -> bool {
    !b.starts_with(b"\xff\xd8") || !b.get(..b.len().min(256 << 10)).is_some_and(|h| h.windows(6).position(|w| w == EXIF).is_some_and(|i| exif(&h[i..]).1 != 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exif с местом, камерой, автором, датой и поворотом
    fn telling(turn: u8) -> Vec<u8> {
        let tags: &[(u16, u16, u32)] = &[(0x010f, 2, u32::from_le_bytes(*b"abc\0")), (0x0112, 3, turn as u32), (0x0132, 2, 0), (0x013b, 2, 0x41), (0x8825, 4, 74)];
        let mut b = b"II*\0\x08\0\0\0".to_vec();
        b.extend((tags.len() as u16).to_le_bytes());
        for (t, k, v) in tags {
            b.extend(t.to_le_bytes());
            b.extend(k.to_le_bytes());
            b.extend(1u32.to_le_bytes());
            b.extend(v.to_le_bytes());
        }
        b.extend([0; 4]);
        assert_eq!(b.len(), 74);
        b.extend(1u16.to_le_bytes());
        b.extend([2, 0, 5, 0, 1, 0, 0, 0, 0x34, 0x12, 0, 0, 0, 0, 0, 0]);
        b
    }

    const ALL: Found = PLACE | CAMERA | AUTHOR | DATE;

    fn seg(m: u8, d: &[u8]) -> Vec<u8> {
        let mut v = vec![0xff, m];
        v.extend((d.len() as u16 + 2).to_be_bytes());
        v.extend_from_slice(d);
        v
    }

    fn photo(turn: u8) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8];
        b.extend(seg(0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"));
        b.extend(seg(0xe1, &[EXIF, &telling(turn)].concat()));
        b.extend(seg(0xe2, b"ICC_PROFILE\0\x01\x01color"));
        b.extend(seg(0xfe, b"secret note"));
        b.extend(seg(0xc0, &[8, 0, 3, 0, 5, 3, 0, 0, 0]));
        b.extend(seg(0xda, &[0; 6]));
        b.extend([1, 2, 0xff, 0, 3, 0xff, 0xd0, 4, 0xff, 0xd9]);
        b.extend(b"second picture");
        b
    }

    fn chunk(n: &[u8; 4], d: &[u8]) -> Vec<u8> {
        let c = [n.as_slice(), d].concat();
        [&(d.len() as u32).to_be_bytes()[..], &c, &crc(&c).to_be_bytes()].concat()
    }

    fn riff(n: &[u8; 4], d: &[u8]) -> Vec<u8> {
        let mut v = [n.as_slice(), &(d.len() as u32).to_le_bytes(), d].concat();
        v.resize(v.len() + d.len() % 2, 0);
        v
    }

    fn bx(n: &[u8; 4], d: &[u8]) -> Vec<u8> {
        [&(d.len() as u32 + 8).to_be_bytes()[..], n, d].concat()
    }

    fn samples() -> Vec<(&'static str, Vec<u8>)> {
        let ihdr = chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
        let png = [PNG, &ihdr, &chunk(b"eXIf", &telling(6)), &chunk(b"tEXt", b"parameters\0a cat"), &chunk(b"gAMA", &[0, 0, 1, 1]), &chunk(b"IDAT", b"zz"), &chunk(b"IEND", b""), b"tail"].concat();
        let body = [riff(b"VP8X", &[0b1100, 0, 0, 0, 0, 0, 0, 0, 0, 0]), riff(b"VP8 ", b"abc"), riff(b"EXIF", &telling(8)), riff(b"XMP ", b"<x:xmpmeta dc:creator/>")].concat();
        let webp = [b"RIFF".as_slice(), &(body.len() as u32 + 4).to_le_bytes(), b"WEBP", &body].concat();
        let gif = [b"GIF89a\x01\0\x01\0\0\0\0".as_slice(), b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0", b"\x21\xfe\x05hello\0", b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x4c\x01\0", b"\x3b"].concat();
        let jxl = [b"\0\0\0\x0cJXL \r\n\x87\n".to_vec(), bx(b"ftyp", b"jxl \0\0\0\0jxl "), bx(b"Exif", &[&[0; 4], telling(1).as_slice()].concat()), bx(b"jxlc", b"\xff\x0azz")].concat();
        // heic: Exif — предмет 7, лежит в mdat
        let exif = [&[0; 4], telling(1).as_slice()].concat();
        let infe = bx(b"infe", &[&[2, 0, 0, 0, 0, 7, 0, 0], b"Exif".as_slice(), &[0]].concat());
        let iinf = bx(b"iinf", &[&[0, 0, 0, 0, 0, 1], infe.as_slice()].concat());
        let head = bx(b"ftyp", b"heic\0\0\0\0heic");
        let iloc = |at: u32| bx(b"iloc", &[&[0, 0, 0, 0, 0x44, 0, 0, 1, 0, 7, 0, 0, 0, 1], at.to_be_bytes().as_slice(), &(exif.len() as u32).to_be_bytes()].concat());
        let meta = |at| bx(b"meta", &[&[0; 4], iinf.as_slice(), &iloc(at)].concat());
        let at = head.len() + meta(0).len() + 8 + 3;
        let heic = [head, meta(at as u32), bx(b"mdat", &[b"pic", exif.as_slice(), b"end"].concat())].concat();
        vec![("jpg", photo(6)), ("png", png), ("webp", webp), ("gif", gif), ("jxl", jxl), ("heic", heic)]
    }

    #[test]
    fn nothing_tells_after_cleaning() {
        for (name, b) in samples() {
            let (out, found) = image(&b).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(found & ALL, if name == "gif" { 0 } else { ALL }, "{name}");
            assert_ne!(found, 0, "{name}");
            // второй раз убирать нечего, и файл уже не меняется
            assert_eq!(image(&out), Some((out.clone(), 0)), "{name}");
            for w in [b"secret note".as_slice(), b"second picture", b"a cat", b"tail", b"hello", b"creator", b"abc\0\x12"] {
                assert!(!has(&out, w), "{name}: {}", String::from_utf8_lossy(w));
            }
        }
    }

    #[test]
    fn picture_turn_and_colour_stay() {
        let l = samples();
        let get = |n: &str| image(&l.iter().find(|s| s.0 == n).unwrap().1).unwrap().0;
        let j = get("jpg");
        assert!(has(&j, b"ICC_PROFILE\0\x01\x01color") && has(&j, &[1, 2, 0xff, 0, 3, 0xff, 0xd0, 4, 0xff, 0xd9]) && j.starts_with(b"\xff\xd8\xff\xe0"));
        assert!(has(&j, &turned(6)) && !upright(&j) && upright(&image(&photo(1)).unwrap().0));
        assert_eq!(jpeg_size(&j), Some((5, 3, 3)));
        let p = get("png");
        assert!(has(&p, &chunk(b"eXIf", &turned(6))) && has(&p, b"gAMA") && p.ends_with(&chunk(b"IEND", b"")));
        let w = get("webp");
        assert!(has(&w, &turned(8)) && has(&w, b"VP8 \x03\0\0\0abc\0") && w[20] == 0b1000);
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize + 8, w.len());
        assert!(has(&get("gif"), b"NETSCAPE2.0") && has(&get("jxl"), b"jxlc"));
        let (h, old) = (get("heic"), &l[5].1);
        assert!(h.len() == old.len() && has(&h, b"pic") && has(&h, b"end") && has(&h, b"MM\0*\0\0\0\x08\0\0"));
        assert_eq!(crc(b"IEND"), 0xae42_6082);
    }

    /// битое, обрезанное и нарочно кривое: отказ, а не падение и не вечный круг
    #[test]
    fn odd_files_do_no_harm() {
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize % n
        };
        for (_, b) in samples() {
            for cut in 0..b.len() {
                let _ = image(&b[..cut]);
                let _ = jpeg_size(&b[..cut]);
            }
            for _ in 0..20_000 {
                let mut x = b.clone();
                for _ in 0..1 + rnd(4) {
                    let i = rnd(x.len());
                    x[i] = [0, 1, 0x7f, 0x80, 0xff, rnd(256) as u8][rnd(6)];
                }
                if let Some((out, _)) = image(&x) {
                    assert!(out.len() <= x.len() + 64);
                }
                let _ = (jpeg_size(&x), upright(&x));
            }
        }
        // оглавление, которое ссылается само на себя
        let mut round = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x08\0\0\0\x08\0\0\0".to_vec();
        assert_eq!(exif(&round).1, 1);
        round[8] = 0xff;
        let _ = exif(&round);
    }

    #[test]
    fn tags_of_video() {
        assert_eq!(tag("com.apple.quicktime.location.ISO6709", "+55+37/"), PLACE);
        assert_eq!((tag("com.android.version", "16"), tag("artist", "x"), tag("creation_time", "2026-12-28")), (CAMERA, AUTHOR, DATE));
        assert_eq!((tag("language", "rus"), tag("handler_name", "x"), tag("creation_time", "1970-01-01T00:00:00Z"), tag("major_brand", "isom")), (0, 0, 0, 0));
        assert_eq!((tag("comment", "hi"), tag("comment", " ")), (OTHER, 0));
    }
}
