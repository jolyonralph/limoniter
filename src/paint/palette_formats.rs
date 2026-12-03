//! Palette files, read with their names where the format has them, and written: GIMP (`.gpl`, with the `#Note:` line
//! the mindat crystal viewer writes), Lospec's `.hex`, lists of `#rrggbb`, Paint.NET's `aarrggbb` with `;` comments,
//! Adobe Swatch Exchange (`.ase`: RGB, CMYK, Lab and Gray, in groups) and Photoshop swatches (`.aco`, versions 1 and
//! 2). The older formats (JASC, RIFF `.pal`, `.act`, an IFF's CMAP, raw and assembler numbers) are read by
//! `paint_import::read_palette_file`, which asks this module first.

use super::palette::Rgb;

/// A palette read from a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub colours: Vec<Rgb>,
    /// The name of each colour, where the file gives one (the same length as `colours`).
    pub names: Vec<Option<String>>,
    /// Groups of colours (`.ase`), as (name, first colour, how many).
    pub groups: Vec<(String, usize, usize)>,
    /// The palette's own name.
    pub title: Option<String>,
    /// A `#Note:` line.
    pub note: Option<String>,
    /// Some colours were CMYK or Lab, which the screen's red, green and blue only approximate.
    pub approximate: bool,
}

impl Loaded {
    fn push(&mut self, c: Rgb, name: Option<String>) {
        self.colours.push(c);
        self.names.push(name.filter(|n| !n.trim().is_empty()));
    }

    /// A palette of colours alone.
    pub fn plain(colours: Vec<Rgb>) -> Loaded {
        let names = vec![None; colours.len()];
        Loaded { colours, names, ..Loaded::default() }
    }
}

fn hex_name(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The newer formats of this module, if the bytes are one of them.
pub fn read(bytes: &[u8]) -> Option<Loaded> {
    if bytes.starts_with(b"ASEF") {
        return read_ase(bytes);
    }
    if let Some(l) = read_aco(bytes) {
        return Some(l);
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.starts_with("GIMP Palette") {
        return read_gpl(text);
    }
    read_hex_list(text)
}

// ---------- GIMP ----------

fn read_gpl(text: &str) -> Option<Loaded> {
    let mut out = Loaded::default();
    for line in text.lines().skip(1) {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Name:") {
            out.title = Some(rest.trim().to_string()).filter(|t| !t.is_empty());
            continue;
        }
        if let Some(rest) = line.strip_prefix("#Note:").or_else(|| line.strip_prefix("# Note:")) {
            out.note = Some(rest.trim().to_string()).filter(|t| !t.is_empty());
            continue;
        }
        if line.starts_with('#') || line.starts_with("Columns:") {
            continue;
        }
        let mut words = line.split_whitespace();
        let numbers: Vec<u8> = words.by_ref().take(3).map_while(|w| w.parse().ok()).collect();
        if numbers.len() == 3 {
            let name = words.collect::<Vec<_>>().join(" ");
            // The names this program once made up are no names.
            let made_up = name == format!("Index {}", out.colours.len()) || name == "Untitled";
            out.push([numbers[0], numbers[1], numbers[2]], (!made_up).then_some(name));
        }
    }
    (!out.colours.is_empty()).then_some(out)
}

/// A GIMP palette, with a name for each colour (or "Index n" where there is none) and, if given, a `#Note:` line.
pub fn gpl(title: &str, colours: &[Rgb], names: Option<&[Option<String>]>, note: Option<&str>) -> String {
    let mut out = format!("GIMP Palette\nName: {title}\nColumns: 16\n");
    match note {
        Some(n) if !n.trim().is_empty() => out.push_str(&format!("#Note: {}\n", n.replace('\n', " "))),
        _ => out.push_str("#\n"),
    }
    for (i, c) in colours.iter().enumerate() {
        let name = names.and_then(|n| n.get(i)).cloned().flatten().unwrap_or_else(|| format!("Index {i}"));
        out.push_str(&format!("{:3} {:3} {:3}\t{name}\n", c[0], c[1], c[2]));
    }
    out
}

// ---------- Lospec .hex, #rrggbb lists, Paint.NET ----------

fn hex_token(token: &str) -> Option<Rgb> {
    let hashed = token.starts_with('#');
    let digits = token.trim_start_matches('#');
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]),
        // Paint.NET puts the alpha first; a web colour with a `#` puts it last.
        8 if hashed => Some([(v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8]),
        8 => Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]),
        _ => None,
    }
}

fn read_hex_list(text: &str) -> Option<Loaded> {
    let mut colours = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        for token in line.split(|c: char| c.is_whitespace() || c == ',') {
            if token.is_empty() {
                continue;
            }
            colours.push(hex_token(token)?);
        }
    }
    (!colours.is_empty()).then(|| Loaded::plain(colours))
}

/// Lospec's `.hex`: `rrggbb` on each line.
pub fn hex(colours: &[Rgb]) -> String {
    colours.iter().map(|c| format!("{:02x}{:02x}{:02x}\n", c[0], c[1], c[2])).collect()
}

// ---------- Colour conversions ----------

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// CMYK by the plain formula, each of the four from 0 to 1.
fn from_cmyk(c: f32, m: f32, y: f32, k: f32) -> Rgb {
    let (c, m, y, k) = (c.clamp(0.0, 1.0), m.clamp(0.0, 1.0), y.clamp(0.0, 1.0), k.clamp(0.0, 1.0));
    [byte((1.0 - c) * (1.0 - k)), byte((1.0 - m) * (1.0 - k)), byte((1.0 - y) * (1.0 - k))]
}

/// CIE Lab under D50 light (L from 0 to 100) to sRGB: to XYZ, Bradford adaptation from D50 to D65, then sRGB.
pub fn from_lab_d50(l: f32, a: f32, b: f32) -> Rgb {
    let (l, a, b) = (f64::from(l), f64::from(a), f64::from(b));
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    // The usual inverse: t^3 above the cut, else (116 t - 16) / kappa.
    let f = |t: f64| if t * t * t > 216.0 / 24389.0 { t * t * t } else { (116.0 * t - 16.0) / (24389.0 / 27.0) };
    let (xr, yr, zr) = (f(fx), if l > 8.0 { fy * fy * fy } else { l / (24389.0 / 27.0) }, f(fz));
    let (x, y, z) = (xr * 0.9642, yr, zr * 0.8249);
    // Bradford, D50 to D65.
    let xd = 0.9555766 * x - 0.0230393 * y + 0.0631636 * z;
    let yd = -0.0282895 * x + 1.0099416 * y + 0.0210077 * z;
    let zd = 0.0122982 * x - 0.0204830 * y + 1.3299098 * z;
    let lin = [3.2404542 * xd - 1.5371385 * yd - 0.4985314 * zd, -0.9692660 * xd + 1.8760108 * yd + 0.0415560 * zd, 0.0556434 * xd - 0.2040259 * yd + 1.0572252 * zd];
    let gamma = |v: f64| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    };
    [byte(gamma(lin[0]) as f32), byte(gamma(lin[1]) as f32), byte(gamma(lin[2]) as f32)]
}

fn from_hsb(h: f32, s: f32, v: f32) -> Rgb {
    let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let h = (h.rem_euclid(360.0)) / 60.0;
    let (i, f) = (h.floor() as i32 % 6, h - h.floor());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [byte(r), byte(g), byte(b)]
}

// ---------- Adobe Swatch Exchange ----------

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.bytes.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits)
    }
    /// A name: its length in 16-bit characters (counting the ending nought), then them.
    fn name(&mut self) -> Option<String> {
        let n = usize::from(self.u16()?);
        let raw = self.take(n * 2)?;
        let units: Vec<u16> = raw.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
        Some(String::from_utf16_lossy(&units))
    }
}

fn read_ase(bytes: &[u8]) -> Option<Loaded> {
    let mut cur = Cursor { bytes, at: 4 };
    cur.take(4)?;
    let blocks = cur.u32()?;
    let mut out = Loaded::default();
    let mut group: Option<(String, usize)> = None;
    for _ in 0..blocks {
        let (kind, len) = (cur.u16()?, cur.u32()? as usize);
        let end = cur.at.checked_add(len)?;
        let body = bytes.get(cur.at..end)?;
        let mut b = Cursor { bytes: body, at: 0 };
        match kind {
            0xC001 => group = Some((b.name().unwrap_or_default(), out.colours.len())),
            0xC002 => {
                if let Some((name, first)) = group.take() {
                    out.groups.push((name, first, out.colours.len() - first));
                }
            }
            0x0001 => {
                let name = b.name()?;
                let model = b.take(4)?.to_vec();
                let colour = match model.as_slice() {
                    b"RGB " => {
                        let (r, g, bl) = (b.f32()?, b.f32()?, b.f32()?);
                        [byte(r), byte(g), byte(bl)]
                    }
                    b"CMYK" => {
                        let (c, m, y, k) = (b.f32()?, b.f32()?, b.f32()?, b.f32()?);
                        out.approximate = true;
                        from_cmyk(c, m, y, k)
                    }
                    b"LAB " => {
                        let (l, a, bl) = (b.f32()?, b.f32()?, b.f32()?);
                        out.approximate = true;
                        // Adobe keeps L as a fraction of 100.
                        from_lab_d50(if l <= 1.0 { l * 100.0 } else { l }, a, bl)
                    }
                    b"Gray" => {
                        let v = byte(b.f32()?);
                        [v, v, v]
                    }
                    _ => {
                        cur.at = end;
                        continue;
                    }
                };
                let own = hex_name(colour);
                out.push(colour, Some(name).filter(|n| !n.eq_ignore_ascii_case(&own)));
            }
            _ => {}
        }
        cur.at = end;
    }
    if let Some((name, first)) = group.take() {
        out.groups.push((name, first, out.colours.len() - first));
    }
    // A single group that is the whole palette gives its name to it.
    if out.groups.len() == 1 && out.groups[0].2 == out.colours.len() {
        out.title = Some(out.groups[0].0.clone()).filter(|t| !t.is_empty());
    }
    (!out.colours.is_empty()).then_some(out)
}

/// Adobe Swatch Exchange: one group named for the palette, each colour RGB floats with its name (or its hex).
pub fn ase(title: &str, colours: &[Rgb], names: Option<&[Option<String>]>) -> Vec<u8> {
    fn name_bytes(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let mut out = (units.len() as u16).to_be_bytes().to_vec();
        out.extend(units.iter().flat_map(|u| u.to_be_bytes()));
        out
    }
    let block = |kind: u16, body: Vec<u8>| -> Vec<u8> {
        let mut out = kind.to_be_bytes().to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    };
    let mut out = b"ASEF".to_vec();
    out.extend([0, 1, 0, 0]);
    out.extend((colours.len() as u32 + 2).to_be_bytes());
    out.extend(block(0xC001, name_bytes(title)));
    for (i, c) in colours.iter().enumerate() {
        let name = names.and_then(|n| n.get(i)).cloned().flatten().unwrap_or_else(|| hex_name(*c));
        let mut body = name_bytes(&name);
        body.extend(b"RGB ");
        for v in c {
            body.extend((f32::from(*v) / 255.0).to_bits().to_be_bytes());
        }
        body.extend(2u16.to_be_bytes());
        out.extend(block(0x0001, body));
    }
    out.extend(block(0xC002, Vec::new()));
    out
}

// ---------- Photoshop swatches ----------

/// One section of an `.aco` (version 1 has no names). The colours, and where the section ends.
fn aco_section(bytes: &[u8], at: usize, names: bool) -> Option<(Loaded, usize)> {
    let mut cur = Cursor { bytes, at };
    let (version, count) = (cur.u16()?, usize::from(cur.u16()?));
    if version != if names { 2 } else { 1 } {
        return None;
    }
    let mut out = Loaded::default();
    for _ in 0..count {
        let space = cur.u16()?;
        let w = [cur.u16()?, cur.u16()?, cur.u16()?, cur.u16()?];
        let name = if names {
            cur.u16()?;
            Some(cur.name()?)
        } else {
            None
        };
        let f = |v: u16| f32::from(v) / 65535.0;
        let colour = match space {
            0 => Some([byte(f(w[0])), byte(f(w[1])), byte(f(w[2]))]),
            1 => Some(from_hsb(f(w[0]) * 360.0, f(w[1]), f(w[2]))),
            2 => {
                out.approximate = true;
                // Photoshop stores the amount of ink as 65535 less.
                Some(from_cmyk(1.0 - f(w[0]), 1.0 - f(w[1]), 1.0 - f(w[2]), 1.0 - f(w[3])))
            }
            7 => {
                out.approximate = true;
                Some(from_lab_d50(f32::from(w[0]) / 100.0, f32::from(w[1] as i16) / 100.0, f32::from(w[2] as i16) / 100.0))
            }
            8 => {
                let v = byte(f32::from(w[0]) / 10000.0);
                Some([v, v, v])
            }
            _ => None,
        };
        if let Some(c) = colour {
            out.push(c, name);
        }
    }
    Some((out, cur.at))
}

fn read_aco(bytes: &[u8]) -> Option<Loaded> {
    let first = u16::from_be_bytes([*bytes.first()?, *bytes.get(1)?]);
    let count = usize::from(u16::from_be_bytes([*bytes.get(2)?, *bytes.get(3)?]));
    let out = match first {
        1 => {
            let end = 4 + count * 10;
            if bytes.len() < end {
                return None;
            }
            let (v1, end) = aco_section(bytes, 0, false)?;
            if end == bytes.len() {
                v1
            } else {
                // The version 2 section that follows has the names.
                let (v2, after) = aco_section(bytes, end, true)?;
                if after != bytes.len() { return None } else { v2 }
            }
        }
        2 => {
            let (v2, after) = aco_section(bytes, 0, true)?;
            if after != bytes.len() {
                return None;
            }
            v2
        }
        _ => return None,
    };
    (!out.colours.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be16(v: u16) -> [u8; 2] {
        v.to_be_bytes()
    }

    fn ase_block(kind: u16, body: &[u8]) -> Vec<u8> {
        let mut out = kind.to_be_bytes().to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    fn ase_name(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let mut out = be16(units.len() as u16).to_vec();
        out.extend(units.iter().flat_map(|u| u.to_be_bytes()));
        out
    }

    fn ase_colour(name: &str, model: &[u8; 4], values: &[f32]) -> Vec<u8> {
        let mut body = ase_name(name);
        body.extend(model);
        body.extend(values.iter().flat_map(|v| v.to_bits().to_be_bytes()));
        body.extend(be16(2));
        ase_block(1, &body)
    }

    #[test]
    fn lospec_hex_in_either_case_and_hash_lists() {
        let l = read(b"ff0000\n00FF00\r\n0000ff\n").unwrap();
        assert_eq!(l.colours, vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        let l = read(b"#112233, #aabbcc\n#ffffff\n").unwrap();
        assert_eq!(l.colours, vec![[0x11, 0x22, 0x33], [0xaa, 0xbb, 0xcc], [255, 255, 255]]);
        assert!(read(b"no colours here\n").is_none());
        assert!(read(b"dc.w $0f00\n").is_none(), "assembler numbers are the older reader's");
    }

    #[test]
    fn paint_net_puts_alpha_first_and_has_comments() {
        let l = read(b"; paint.net Palette File\n; Name: x\nFFFF0000\nff00ff00\n").unwrap();
        assert_eq!(l.colours, vec![[255, 0, 0], [0, 255, 0]]);
    }

    #[test]
    fn a_mindat_style_gpl_keeps_its_names_and_note() {
        let text = "GIMP Palette\nName: Quartz\nColumns: 4\n#Note: made for a crystal\n255   0   0\tRed one\n  0 255   0\tUntitled\n  0   0 255\n";
        let l = read(text.as_bytes()).unwrap();
        assert_eq!(l.colours, vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        assert_eq!(l.names, vec![Some("Red one".to_string()), None, None]);
        assert_eq!(l.title.as_deref(), Some("Quartz"));
        assert_eq!(l.note.as_deref(), Some("made for a crystal"));
    }

    #[test]
    fn ase_reads_rgb_cmyk_lab_gray_and_groups() {
        let mut file = b"ASEF".to_vec();
        file.extend([0, 1, 0, 0]);
        file.extend(7u32.to_be_bytes());
        file.extend(ase_block(0xC001, &ase_name("Mine")));
        file.extend(ase_colour("Red", b"RGB ", &[1.0, 0.0, 0.0]));
        file.extend(ase_colour("Cyan", b"CMYK", &[1.0, 0.0, 0.0, 0.0]));
        file.extend(ase_colour("Mid grey", b"Gray", &[0.5]));
        file.extend(ase_colour("White", b"LAB ", &[1.0, 0.0, 0.0]));
        file.extend(ase_block(0xC002, &[]));
        file.extend(ase_colour("Loose", b"RGB ", &[0.0, 0.0, 1.0]));
        let l = read(&file).unwrap();
        assert_eq!(l.colours.len(), 5);
        assert_eq!(l.colours[0], [255, 0, 0]);
        assert_eq!(l.colours[1], [0, 255, 255]);
        assert_eq!(l.colours[2], [128, 128, 128]);
        assert!(l.colours[3].iter().all(|&v| v >= 253), "Lab white is white: {:?}", l.colours[3]);
        assert_eq!(l.colours[4], [0, 0, 255]);
        assert_eq!(l.names[0].as_deref(), Some("Red"));
        assert_eq!(l.groups, vec![("Mine".to_string(), 0, 4)]);
        assert!(l.approximate);
    }

    #[test]
    fn lab_of_a_mid_red_lands_near_red() {
        // sRGB red in Lab D50 is about L 54.3, a 80.8, b 69.9.
        let c = from_lab_d50(54.3, 80.8, 69.9);
        assert!(c[0] >= 250 && c[1] <= 8 && c[2] <= 8, "{c:?}");
    }

    #[test]
    fn ase_writer_round_trips_names_and_group() {
        let colours = vec![[255, 128, 0], [1, 2, 3]];
        let names = vec![Some("Orange".to_string()), None];
        let bytes = ase("Pretty", &colours, Some(&names));
        let l = read(&bytes).unwrap();
        assert_eq!(l.colours, colours);
        assert_eq!(l.names, names);
        assert_eq!(l.title.as_deref(), Some("Pretty"));
        assert!(!l.approximate);
    }

    #[test]
    fn aco_version_one_and_two() {
        let colour = |space: u16, w: [u16; 4]| -> Vec<u8> {
            let mut v = be16(space).to_vec();
            v.extend(w.iter().flat_map(|x| x.to_be_bytes()));
            v
        };
        let rgb = colour(0, [65535, 0, 0, 0]);
        let cmyk = colour(2, [0, 65535, 65535, 65535]);
        let mut v1 = [be16(1), be16(2)].concat();
        v1.extend(&rgb);
        v1.extend(&cmyk);
        let l = read(&v1).unwrap();
        assert_eq!(l.colours, vec![[255, 0, 0], [0, 255, 255]]);
        assert!(l.approximate);
        let mut both = v1.clone();
        both.extend([be16(2), be16(2)].concat());
        for (c, name) in [(&rgb, "Red"), (&cmyk, "Cyan")] {
            both.extend(c);
            both.extend(be16(0));
            both.extend(ase_name(name));
        }
        let l = read(&both).unwrap();
        assert_eq!(l.names, vec![Some("Red".to_string()), Some("Cyan".to_string())]);
        // Version 2 alone.
        let l = read(&both[v1.len()..]).unwrap();
        assert_eq!(l.colours.len(), 2);
    }

    #[test]
    fn writers_make_what_the_readers_read() {
        let colours = vec![[10, 20, 30], [250, 251, 252]];
        let names = vec![Some("Dark".to_string()), None];
        let g = read(gpl("Mine", &colours, Some(&names), Some("hello")).as_bytes()).unwrap();
        assert_eq!((g.colours.clone(), g.names.clone(), g.title.as_deref(), g.note.as_deref()), (colours.clone(), names, Some("Mine"), Some("hello")));
        assert_eq!(read(hex(&colours).as_bytes()).unwrap().colours, colours);
    }
}
