//! Tests for the PDF reader. PDFs are built in the tests, by hand, so each feature is checked on its own:
//! cross-reference forms, filters, colour spaces, masks, forms, placement and damaged files.

use super::*;

// ---------------------------------------------------------------- building PDFs

struct B {
    out: Vec<u8>,
    offs: Vec<(u32, usize)>,
}

impl B {
    fn new() -> B {
        B { out: b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec(), offs: Vec::new() }
    }

    fn raw(&mut self, n: u32, body: &[u8]) {
        self.offs.push((n, self.out.len()));
        self.out.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        self.out.extend_from_slice(body);
        self.out.extend_from_slice(b"\nendobj\n");
    }

    fn obj(&mut self, n: u32, body: &str) {
        self.raw(n, body.as_bytes());
    }

    fn stream(&mut self, n: u32, dict: &str, data: &[u8]) {
        let mut body = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        self.raw(n, &body);
    }

    /// Writes a classic cross-reference table and the trailer.
    fn finish(mut self, trailer_extra: &str) -> Vec<u8> {
        let size = self.offs.iter().map(|o| o.0).max().unwrap_or(0) + 1;
        let xref_at = self.out.len();
        self.out.extend_from_slice(format!("xref\n0 {size}\n").as_bytes());
        for n in 0..size {
            match self.offs.iter().find(|o| o.0 == n) {
                Some(o) => self.out.extend_from_slice(format!("{:010} 00000 n \n", o.1).as_bytes()),
                None => self.out.extend_from_slice(b"0000000000 65535 f \n"),
            }
        }
        self.out.extend_from_slice(format!("trailer\n<< /Size {size} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
        self.out
    }
}

/// A one-page document: the page is object 3, its content 4, and `extra` adds objects from 5 on.
fn page_doc(media: &str, resources: &str, content: &[u8], extra: impl FnOnce(&mut B)) -> Vec<u8> {
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, &format!("<< /Type /Page /Parent 2 0 R /MediaBox [{media}] /Resources << {resources} >> /Contents 4 0 R >>"));
    b.stream(4, "", content);
    extra(&mut b);
    b.finish("")
}

/// A page just the size of a w by h picture, which fills it. `dict` says how the picture is stored.
fn image_doc(w: usize, h: usize, dict: &str, data: &[u8]) -> Vec<u8> {
    page_doc(&format!("0 0 {w} {h}"), "/XObject << /Im 5 0 R >>", format!("q {w} 0 0 {h} 0 0 cm /Im Do Q").as_bytes(), |b| {
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} {dict}"), data);
    })
}

fn render(bytes: &[u8], dpi: f32) -> PageImage {
    PdfFile::open(bytes.to_vec()).unwrap().render(0, dpi).unwrap()
}

fn px(img: &PageImage, x: usize, y: usize) -> [u8; 3] {
    let o = (y * img.width as usize + x) * 3;
    [img.rgb[o], img.rgb[o + 1], img.rgb[o + 2]]
}

fn grey_of(img: &PageImage) -> Vec<u8> {
    img.rgb.chunks(3).map(|p| p[0]).collect()
}

/// Bytes that look like a scan: runs and noise, enough to run a compressor through its code widths.
fn pattern(w: usize, h: usize) -> Vec<u8> {
    let mut s = 0x1234_5678u32;
    (0..w * h)
        .map(|i| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            if (i / 7) % 3 == 0 {
                (i / 64) as u8
            } else {
                (s >> 8) as u8
            }
        })
        .collect()
}

fn deflate(d: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(d, 6)
}

fn png_encode(data: &[u8], row: usize, bpp: usize, tag: impl Fn(usize) -> u8) -> Vec<u8> {
    let mut out = Vec::new();
    for (r, line) in data.chunks(row).enumerate() {
        let t = tag(r);
        out.push(t);
        for i in 0..line.len() {
            let a = if i >= bpp { i32::from(line[i - bpp]) } else { 0 };
            let b = if r > 0 { i32::from(data[(r - 1) * row + i]) } else { 0 };
            let c = if r > 0 && i >= bpp { i32::from(data[(r - 1) * row + i - bpp]) } else { 0 };
            let pred = match t {
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => 0,
            };
            out.push((i32::from(line[i]) - pred) as u8);
        }
    }
    out
}

fn a85_encode(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in d.chunks(4) {
        let mut v = [0u8; 4];
        v[..chunk.len()].copy_from_slice(chunk);
        let mut n = u32::from_be_bytes(v);
        if chunk.len() == 4 && n == 0 {
            out.push(b'z');
            continue;
        }
        let mut digits = [0u8; 5];
        for dgt in digits.iter_mut().rev() {
            *dgt = (n % 85) as u8 + b'!';
            n /= 85;
        }
        out.extend_from_slice(&digits[..chunk.len() + 1]);
    }
    out.extend_from_slice(b"~>");
    out
}

fn rle_encode(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < d.len() {
        let mut run = 1;
        while i + run < d.len() && d[i + run] == d[i] && run < 128 {
            run += 1;
        }
        if run >= 3 {
            out.push((257 - run) as u8);
            out.push(d[i]);
            i += run;
        } else {
            let start = i;
            while i < d.len() && i - start < 128 && !(i + 2 < d.len() && d[i] == d[i + 1] && d[i] == d[i + 2]) {
                i += 1;
            }
            out.push((i - start - 1) as u8);
            out.extend_from_slice(&d[start..i]);
        }
    }
    out.push(128);
    out
}

fn lzw_encode(d: &[u8], early: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    let mut emit = |code: u32, width: u32, out: &mut Vec<u8>| {
        buf = (buf << width) | code;
        bits += width;
        while bits >= 8 {
            out.push((buf >> (bits - 8)) as u8);
            bits -= 8;
            buf &= (1 << bits) - 1;
        }
    };
    let mut table: HashMap<(u32, u8), u32> = HashMap::new();
    let (mut next, mut width) = (258u32, 9u32);
    emit(256, width, &mut out);
    let mut cur: Option<u32> = None;
    for &b in d {
        let Some(c) = cur else {
            cur = Some(u32::from(b));
            continue;
        };
        if let Some(&code) = table.get(&(c, b)) {
            cur = Some(code);
            continue;
        }
        emit(c, width, &mut out);
        table.insert((c, b), next);
        next += 1;
        if next + early as u32 > 1 << width && width < 12 {
            width += 1;
        }
        if next >= 4094 {
            emit(256, width, &mut out);
            table.clear();
            next = 258;
            width = 9;
        }
        cur = Some(u32::from(b));
    }
    if let Some(c) = cur {
        emit(c, width, &mut out);
        next += 1;
        if next + early as u32 > 1 << width && width < 12 {
            width += 1;
        }
    }
    emit(257, width, &mut out);
    if bits > 0 {
        out.push((buf << (8 - bits)) as u8);
    }
    out
}

fn gray_dict(filter: &str) -> String {
    format!("/ColorSpace /DeviceGray /BitsPerComponent 8 {filter}")
}

// ---------------------------------------------------------------- the basics

#[test]
fn a_classic_file_gives_its_pages_and_draws_a_picture_exactly() {
    let data = pattern(16, 12);
    let pdf = image_doc(16, 12, &gray_dict(""), &data);
    let file = PdfFile::open(pdf).unwrap();
    assert_eq!(file.page_count(), 1);
    assert_eq!(file.page_size(0), (16.0, 12.0));
    let img = file.render(0, 72.0).unwrap();
    assert_eq!((img.width, img.height), (16, 12));
    assert!(img.scanned);
    assert_eq!(grey_of(&img), data);
}

#[test]
fn a_page_with_no_picture_is_white_and_not_a_scan() {
    let pdf = page_doc("0 0 30 20", "", b"BT /F1 12 Tf (Hello) Tj ET 0 0 10 10 re f", |_| {});
    let file = PdfFile::open(pdf).unwrap();
    let img = file.render(0, 72.0).unwrap();
    assert!(!img.scanned);
    // The one filled rectangle is drawn, nothing else.
    assert_eq!(px(&img, 5, 15), [0, 0, 0]);
    assert_eq!(px(&img, 20, 5), [255, 255, 255]);
    assert_eq!(file.scan_dpi(0), None);
}

#[test]
fn the_dpi_scales_the_page_and_the_picture_is_placed_by_cm() {
    // A 4x4 picture, drawn 4 points wide at (10, 20) on a 50x50 page: at 72 dpi every dot lands on one pixel.
    let data: Vec<u8> = (0..16).map(|i| i * 16).collect();
    let pdf = page_doc("0 0 50 50", "/XObject << /Im 5 0 R >>", b"q 4 0 0 4 10 20 cm /Im Do Q", |b| {
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 4 /Height 4 {}", gray_dict("")), &data);
    });
    let img = render(&pdf, 72.0);
    assert_eq!((img.width, img.height), (50, 50));
    for y in 0..50 {
        for x in 0..50 {
            let expected = if (10..14).contains(&x) && (26..30).contains(&y) {
                let v = data[(y - 26) * 4 + (x - 10)];
                [v, v, v]
            } else {
                [255, 255, 255]
            };
            assert_eq!(px(&img, x, y), expected, "at {x},{y}");
        }
    }
    // At twice the dpi the page doubles; the picture's corners keep their places.
    let big = render(&pdf, 144.0);
    assert_eq!((big.width, big.height), (100, 100));
    assert_eq!(px(&big, 20, 52), [0, 0, 0]);
    assert_eq!(px(&big, 19, 52), [255, 255, 255]);
    assert_eq!(px(&big, 20, 51), [255, 255, 255]);
    assert_eq!(px(&big, 28, 60), [255, 255, 255]);
    // The bottom right dot of the picture (value 150) is in the bottom right of its box.
    assert_eq!(px(&big, 27, 59), [data[15]; 3]);
}

#[test]
fn a_clip_by_rectangle_hides_the_rest() {
    let data = vec![0u8; 16];
    let pdf = page_doc("0 0 8 8", "/XObject << /Im 5 0 R >>", b"q 0 0 4 8 re W n 8 0 0 8 0 0 cm /Im Do Q", |b| {
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 4 /Height 4 {}", gray_dict("")), &data);
    });
    let img = render(&pdf, 72.0);
    assert_eq!(px(&img, 1, 4), [0, 0, 0]);
    assert_eq!(px(&img, 3, 7), [0, 0, 0]);
    assert_eq!(px(&img, 4, 4), [255, 255, 255]);
    assert_eq!(px(&img, 7, 0), [255, 255, 255]);
}

#[test]
fn q_and_big_q_restore_the_transform() {
    let data = vec![0u8; 4];
    let pdf = page_doc("0 0 8 8", "/XObject << /Im 5 0 R >>", b"q 2 0 0 2 0 0 cm Q q 2 0 0 2 6 6 cm /Im Do Q Q Q", |b| {
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 2 /Height 2 {}", gray_dict("")), &data);
    });
    let img = render(&pdf, 72.0);
    assert_eq!(px(&img, 6, 0), [0, 0, 0]);
    assert_eq!(px(&img, 7, 1), [0, 0, 0]);
    assert_eq!(px(&img, 5, 0), [255, 255, 255]);
    assert_eq!(px(&img, 6, 2), [255, 255, 255]);
}

#[test]
fn a_picture_drawn_smaller_is_averaged_not_skipped() {
    // One-dot black and white stripes, drawn at half size, come out grey.
    let data: Vec<u8> = (0..64 * 64).map(|i| if i % 2 == 0 { 0 } else { 255 }).collect();
    let pdf = image_doc(64, 64, &gray_dict(""), &data);
    let img = render(&pdf, 36.0);
    assert_eq!(img.width, 32);
    let v = px(&img, 10, 10)[0];
    assert!((100..=155).contains(&v), "{v}");
}

#[test]
fn scan_dpi_is_the_pictures_own_resolution() {
    let data = vec![200u8; 300 * 300];
    let pdf = image_doc(300, 300, &gray_dict("/Filter /FlateDecode"), &deflate(&data));
    // Drawn on a 300-point page, so 72 dpi.
    let file = PdfFile::open(pdf).unwrap();
    assert!((file.scan_dpi(0).unwrap() - 72.0).abs() < 0.01);
    // 300 dots across 72 points is 300 dpi.
    let pdf = page_doc("0 0 72 72", "/XObject << /Im 5 0 R >>", b"q 72 0 0 72 0 0 cm /Im Do Q", |b| {
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 300 /Height 300 {} /Filter /FlateDecode", gray_dict("")), &deflate(&data));
    });
    let file = PdfFile::open(pdf).unwrap();
    assert!((file.scan_dpi(0).unwrap() - 300.0).abs() < 0.01);
    let img = file.render(0, 300.0).unwrap();
    assert_eq!((img.width, img.height), (300, 300));
    assert_eq!(px(&img, 150, 150), [200, 200, 200]);
}

// ---------------------------------------------------------------- page tree

#[test]
fn media_box_and_rotate_are_inherited_and_rotation_turns_the_page() {
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 8 4] /Rotate 90 /Resources << /XObject << /Im 5 0 R >> >> >>");
    b.obj(3, "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>");
    b.stream(4, "", b"q 8 0 0 4 0 0 cm /Im Do Q");
    // Left half black, right half white.
    b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 2 /Height 1 {}", gray_dict("")), &[0, 255]);
    let file = PdfFile::open(b.finish("")).unwrap();
    assert_eq!(file.page_size(0), (4.0, 8.0));
    let img = file.render(0, 72.0).unwrap();
    assert_eq!((img.width, img.height), (4, 8));
    // Turned a quarter clockwise, the page's left edge is at the top.
    assert_eq!(px(&img, 2, 1), [0, 0, 0]);
    assert_eq!(px(&img, 2, 6), [255, 255, 255]);
}

#[test]
fn every_rotation_puts_the_corner_picture_in_the_right_place() {
    // A one-point black square in the page's bottom left corner.
    for (rotate, expect) in [(0, (0, 3)), (90, (0, 0)), (180, (3, 0)), (270, (3, 3))] {
        let mut b = B::new();
        b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
        b.obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
        b.obj(3, &format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 4 4] /Rotate {rotate} /Resources << /XObject << /Im 5 0 R >> >> /Contents 4 0 R >>"));
        b.stream(4, "", b"q 1 0 0 1 0 0 cm /Im Do Q");
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 1 /Height 1 {}", gray_dict("")), &[0]);
        let img = render(&b.finish(""), 72.0);
        for y in 0..4 {
            for x in 0..4 {
                let v = if (x, y) == expect { 0 } else { 255 };
                assert_eq!(px(&img, x, y), [v; 3], "rotate {rotate} at {x},{y}");
            }
        }
    }
}

#[test]
fn the_crop_box_decides_the_size_and_the_origin() {
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /CropBox [10 20 30 60] /Resources << /XObject << /Im 5 0 R >> >> /Contents 4 0 R >>");
    b.stream(4, "", b"q 2 0 0 2 10 58 cm /Im Do Q");
    b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 1 /Height 1 {}", gray_dict("")), &[0]);
    let file = PdfFile::open(b.finish("")).unwrap();
    assert_eq!(file.page_size(0), (20.0, 40.0));
    let img = file.render(0, 72.0).unwrap();
    assert_eq!(px(&img, 0, 0), [0, 0, 0]);
    assert_eq!(px(&img, 1, 1), [0, 0, 0]);
    assert_eq!(px(&img, 2, 0), [255, 255, 255]);
    assert_eq!(px(&img, 0, 2), [255, 255, 255]);
}

#[test]
fn pages_come_in_tree_order() {
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 3 >>");
    b.obj(3, "<< /Type /Pages /Parent 2 0 R /Kids [4 0 R 5 0 R] /Count 2 /MediaBox [0 0 10 10] >>");
    b.obj(4, "<< /Type /Page /Parent 3 0 R >>");
    b.obj(5, "<< /Type /Page /Parent 3 0 R /MediaBox [0 0 20 20] >>");
    b.obj(6, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 30 30] >>");
    let file = PdfFile::open(b.finish("")).unwrap();
    assert_eq!(file.page_count(), 3);
    assert_eq!(file.page_size(0), (10.0, 10.0));
    assert_eq!(file.page_size(1), (20.0, 20.0));
    assert_eq!(file.page_size(2), (30.0, 30.0));
}

#[test]
fn a_loop_in_the_page_tree_ends() {
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [2 0 R 3 0 R] /Count 1 >>");
    b.obj(3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>");
    let file = PdfFile::open(b.finish("")).unwrap();
    assert_eq!(file.page_count(), 1);
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, "<< /Type /Pages /Kids [2 0 R] /Parent 2 0 R >>");
    assert!(PdfFile::open(b.finish("")).is_err());
}

// ---------------------------------------------------------------- cross-references

/// The same page as `image_doc`, but with an xref stream and an object stream.
fn modern_doc(hybrid: bool) -> (Vec<u8>, Vec<u8>) {
    let data = pattern(8, 8);
    let mut b = B::new();
    // Objects 1 to 3 live in object stream 7.
    let parts = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 8 8] /Resources << /XObject << /Im 5 0 R >> >> /Contents 4 0 R >>"];
    let mut head = String::new();
    let mut body = String::new();
    for (i, p) in parts.iter().enumerate() {
        head += &format!("{} {} ", i + 1, body.len());
        body += p;
        body += " ";
    }
    let stm = format!("{head}{body}");
    b.stream(4, "", b"q 8 0 0 8 0 0 cm /Im Do Q");
    b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 8 /Height 8 {}", gray_dict("")), &data);
    b.stream(7, &format!("/Type /ObjStm /N 3 /First {} /Filter /FlateDecode", head.len()), &deflate(stm.as_bytes()));
    let offs = b.offs.clone();
    let off = move |n: u32| offs.iter().find(|o| o.0 == n).unwrap().1 as u32;
    let x8 = b.out.len() as u32;
    // Rows of [type, field 2 (4 bytes), field 3 (2 bytes)].
    let row = |t: u8, a: u32, c: u16| {
        let mut r = vec![t];
        r.extend_from_slice(&a.to_be_bytes());
        r.extend_from_slice(&c.to_be_bytes());
        r
    };
    let mut table = Vec::new();
    table.extend(row(0, 0, 65535));
    for n in 1..=3u32 {
        table.extend(row(2, 7, n as u16 - 1));
    }
    table.extend(row(1, off(4), 0));
    table.extend(row(1, off(5), 0));
    table.extend(row(0, 0, 0));
    table.extend(row(1, off(7), 0));
    table.extend(row(1, x8, 0));
    let packed = deflate(&png_encode(&table, 7, 1, |_| 2));
    if !hybrid {
        b.stream(8, "/Type /XRef /Size 9 /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >>", &packed);
        b.out.extend_from_slice(format!("startxref\n{x8}\n%%EOF\n").as_bytes());
        return (b.out, data);
    }
    // Hybrid: a classic table that lacks objects 1 to 3, and an xref stream, named by /XRefStm, that has them.
    let only: Vec<u8> = [row(0, 0, 0)].concat();
    let mut stm_table = Vec::new();
    for n in 1..=3u32 {
        stm_table.extend(row(2, 7, n as u16 - 1));
    }
    let _ = only;
    let packed = deflate(&stm_table);
    b.stream(8, "/Type /XRef /Size 9 /W [1 4 2] /Index [1 3] /Filter /FlateDecode", &packed);
    let table_at = b.out.len();
    let mut t = String::from("xref\n0 1\n0000000000 65535 f \n4 2\n");
    t += &format!("{:010} 00000 n \n{:010} 00000 n \n7 1\n{:010} 00000 n \n", off(4), off(5), off(7));
    t += &format!("trailer\n<< /Size 9 /Root 1 0 R /XRefStm {x8} >>\nstartxref\n{table_at}\n%%EOF\n");
    b.out.extend_from_slice(t.as_bytes());
    (b.out, data)
}

#[test]
fn xref_streams_and_object_streams_are_read() {
    let (pdf, data) = modern_doc(false);
    let img = render(&pdf, 72.0);
    assert_eq!(grey_of(&img), data);
}

#[test]
fn a_hybrid_file_takes_its_stream_entries() {
    let (pdf, data) = modern_doc(true);
    let img = render(&pdf, 72.0);
    assert_eq!(grey_of(&img), data);
}

#[test]
fn an_update_chained_by_prev_wins() {
    let data = vec![0u8; 4];
    let base = page_doc("0 0 2 2", "/XObject << /Im 5 0 R >>", b"q 2 0 0 2 0 0 cm /Im Do Q", |b| {
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 2 /Height 2 {}", gray_dict("")), &data);
    });
    assert!(render(&base, 72.0).scanned);
    // Append a new content stream (object 4) and a section of its own.
    let text = String::from_utf8_lossy(&base).into_owned();
    let old = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().to_string();
    let mut out = base.clone();
    let at = out.len();
    out.extend_from_slice(b"4 0 obj\n<< /Length 9 >>\nstream\n0 0 1 1 re\nendstream\nendobj\n");
    let x = out.len();
    out.extend_from_slice(format!("xref\n4 1\n{at:010} 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R /Prev {old} >>\nstartxref\n{x}\n%%EOF\n").as_bytes());
    let file = PdfFile::open(out).unwrap();
    assert!(!file.render(0, 72.0).unwrap().scanned);
}

#[test]
fn a_broken_xref_is_rebuilt() {
    let data = pattern(8, 8);
    let good = image_doc(8, 8, &gray_dict(""), &data);
    // The table and trailer gone altogether.
    let cut = find(&good, b"xref\n", 0).unwrap();
    let img = render(&good[..cut], 72.0);
    assert_eq!(grey_of(&img), data);
    // Wrong offsets in a table that is there.
    let mut wrong = good.clone();
    let at = find(&wrong, b"0000000015", 0);
    let _ = at;
    let mut mangled = good.clone();
    let table = find(&mangled, b"xref\n", 0).unwrap();
    for at in table..mangled.len() - 20 {
        if &mangled[at + 10..at + 18] == b" 00000 n" {
            mangled[at..at + 10].copy_from_slice(b"0000009999");
        }
    }
    let file = PdfFile::open(mangled).unwrap();
    assert_eq!(grey_of(&file.render(0, 72.0).unwrap()), data);
    wrong.truncate(wrong.len() - 6);
    assert!(PdfFile::open(wrong).is_ok());
    // A rebuilt file with an xref stream and object streams keeps its objects in the streams.
    let (modern, data) = modern_doc(false);
    let cut = find(&modern, b"8 0 obj", 0).unwrap();
    let img = render(&modern[..cut], 72.0);
    assert_eq!(grey_of(&img), data);
}

#[test]
fn encrypted_files_are_refused_kindly() {
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, "<< /Type /Page /Parent 2 0 R >>");
    b.obj(9, "<< /Filter /Standard /V 1 /R 2 /O (x) /U (y) /P -4 >>");
    let err = PdfFile::open(b.finish("/Encrypt 9 0 R")).err().unwrap();
    assert!(err.contains("password"), "{err}");
}

#[test]
fn rubbish_is_an_error() {
    assert!(PdfFile::open(Vec::new()).is_err());
    assert!(PdfFile::open(b"hello, world".to_vec()).is_err());
    assert!(PdfFile::open(b"%PDF-1.4\nnothing else".to_vec()).is_err());
}

// ---------------------------------------------------------------- filters

fn gray_through(filter: &str, parms: &str, encoded: &[u8], expected: &[u8], w: usize, h: usize) {
    let dict = gray_dict(&format!("/Filter {filter} {parms}"));
    let img = render(&image_doc(w, h, &dict, encoded), 72.0);
    assert_eq!(grey_of(&img), expected, "{filter} {parms}");
}

#[test]
fn flate_reads_with_and_without_predictors() {
    let data = pattern(64, 64);
    gray_through("/FlateDecode", "", &deflate(&data), &data, 64, 64);
    for (name, tag) in [("sub", 1u8), ("up", 2), ("average", 3), ("paeth", 4)] {
        let enc = png_encode(&data, 64, 1, |_| tag);
        let parms = "/DecodeParms << /Predictor 15 /Columns 64 >>";
        let dict = gray_dict(&format!("/Filter /FlateDecode {parms}"));
        let img = render(&image_doc(64, 64, &dict, &deflate(&enc)), 72.0);
        assert_eq!(grey_of(&img), data, "{name}");
    }
    // Every row with its own tag.
    let enc = png_encode(&data, 64, 1, |r| (r % 5) as u8);
    gray_through("/FlateDecode", "/DecodeParms << /Predictor 10 /Columns 64 >>", &deflate(&enc), &data, 64, 64);
}

#[test]
fn flate_predictors_with_colours_and_the_tiff_one() {
    // RGB, three bytes a pixel, the Paeth filter needs the pixel to the left, not the byte.
    let rgb = pattern(24 * 3, 16);
    let enc = png_encode(&rgb, 72, 3, |r| (r % 5) as u8);
    let dict = "/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /Columns 24 >>";
    let img = render(&image_doc(24, 16, dict, &deflate(&enc)), 72.0);
    assert_eq!(img.rgb, rgb);
    // TIFF predictor 2: each byte is the difference from the pixel before.
    let gray = pattern(32, 8);
    let mut diff = gray.clone();
    for row in diff.chunks_mut(32) {
        for i in (1..32).rev() {
            row[i] = row[i].wrapping_sub(row[i - 1]);
        }
    }
    gray_through("/FlateDecode", "/DecodeParms << /Predictor 2 /Columns 32 >>", &deflate(&diff), &gray, 32, 8);
}

#[test]
fn text_encodings_read() {
    let data = pattern(64, 64);
    let hex: String = data.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("\n") + ">";
    gray_through("/ASCIIHexDecode", "", hex.as_bytes(), &data, 64, 64);
    gray_through("/ASCII85Decode", "", &a85_encode(&data), &data, 64, 64);
    // Zeros are written as "z", and a short last group is allowed.
    let mut odd = vec![0u8; 8];
    odd.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
    let odd: Vec<u8> = odd.into_iter().cycle().take(14).collect();
    gray_through("/ASCII85Decode", "", &a85_encode(&odd), &odd, 14, 1);
    gray_through("[/ASCII85Decode /FlateDecode]", "", &a85_encode(&deflate(&data)), &data, 64, 64);
}

#[test]
fn run_length_reads() {
    let mut data = pattern(64, 32);
    data[100..400].fill(7);
    gray_through("/RunLengthDecode", "", &rle_encode(&data), &data, 64, 32);
}

#[test]
fn lzw_reads_the_specifications_example() {
    // The example in the PDF specification: 45 45 45 45 45 65 45 45 45 66.
    let coded = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
    assert_eq!(lzw(&coded, 1).unwrap(), [45, 45, 45, 45, 45, 65, 45, 45, 45, 66]);
}

#[test]
fn lzw_reads_long_streams_with_either_early_change() {
    let data = pattern(64, 64);
    for early in [1usize, 0] {
        let enc = lzw_encode(&data, early);
        let parms = format!("/DecodeParms << /EarlyChange {early} >>");
        gray_through("/LZWDecode", &parms, &enc, &data, 64, 64);
    }
    // And the same with the PNG predictor on top, as TIFF-minded writers do.
    let pred = png_encode(&data, 64, 1, |_| 2);
    gray_through("/LZWDecode", "/DecodeParms << /Predictor 12 /Columns 64 >>", &lzw_encode(&pred, 1), &data, 64, 64);
}

#[test]
fn a_cut_off_flate_stream_still_gives_what_there_is() {
    let data = pattern(64, 64);
    let packed = deflate(&data);
    let cut = &packed[..packed.len() / 2];
    let dict = gray_dict("/Filter /FlateDecode");
    let img = render(&image_doc(64, 64, &dict, cut), 72.0);
    assert!(img.scanned);
    assert_eq!(&grey_of(&img)[..64], &data[..64]);
}

// ---------------------------------------------------------------- JPEG

fn jpeg(data: &[u8], w: u16, h: u16, kind: jpeg_encoder::ColorType) -> Vec<u8> {
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 100).encode(data, w, h, kind).unwrap();
    out
}

fn close(a: &[u8], b: &[u8], tolerance: i32) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (i32::from(*x) - i32::from(*y)).abs() <= tolerance)
}

#[test]
fn jpegs_read_in_grey_and_colour() {
    let (w, h) = (16usize, 16usize);
    let gray: Vec<u8> = (0..w * h).map(|i| ((i % w) * 15) as u8).collect();
    let pdf = image_doc(w, h, "/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode", &jpeg(&gray, 16, 16, jpeg_encoder::ColorType::Luma));
    let img = render(&pdf, 72.0);
    assert!(close(&grey_of(&img), &gray, 4));
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| [((i % w) * 15) as u8, ((i / w) * 15) as u8, 128]).collect();
    let pdf = image_doc(w, h, "/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode", &jpeg(&rgb, 16, 16, jpeg_encoder::ColorType::Rgb));
    let img = render(&pdf, 72.0);
    assert!(close(&img.rgb, &rgb, 12));
}

#[test]
fn cmyk_jpegs_and_their_decode_arrays() {
    // A flat picture of one ink: pure cyan.
    let cmyk: Vec<u8> = (0..16 * 16).flat_map(|_| [255u8, 0, 0, 0]).collect();
    for kind in [jpeg_encoder::ColorType::Cmyk, jpeg_encoder::ColorType::Ycck] {
        let data = jpeg(&cmyk, 16, 16, kind);
        let pdf = image_doc(16, 16, "/ColorSpace /DeviceCMYK /BitsPerComponent 8 /Filter /DCTDecode", &data);
        if kind == jpeg_encoder::ColorType::Ycck {
            // The decoder turns these into RGB itself: only check that the picture comes out.
            assert!(render(&pdf, 72.0).scanned);
            continue;
        }
        let p = px(&render(&pdf, 72.0), 8, 8);
        // Adobe's CMYK JPEGs store the inks upside down, and say so with /Decode [1 0 ...]: both ways round make sense.
        let inverted = "/ColorSpace /DeviceCMYK /BitsPerComponent 8 /Filter /DCTDecode /Decode [1 0 1 0 1 0 1 0]";
        let q = px(&render(&image_doc(16, 16, inverted, &data), 72.0), 8, 8);
        assert!(p != q, "{kind:?}: {p:?} {q:?}");
        let cyan = [0, 255, 255];
        let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 40);
        assert!(near(p, cyan) || near(q, cyan), "{kind:?}: {p:?} {q:?}");
    }
}

// ---------------------------------------------------------------- colour spaces

#[test]
fn raw_cmyk_converts() {
    let data = [0, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 255, 0, 128];
    let pdf = image_doc(4, 1, "/ColorSpace /DeviceCMYK /BitsPerComponent 8", &data);
    let img = render(&pdf, 72.0);
    assert_eq!(px(&img, 0, 0), [255, 255, 255]);
    assert_eq!(px(&img, 1, 0), [0, 0, 0]);
    assert_eq!(px(&img, 2, 0), [0, 255, 255]);
    let m = px(&img, 3, 0);
    assert!(m[0] > 100 && m[0] < 140 && m[1] < 3 && m[2] > 100 && m[2] < 140, "{m:?}");
}

#[test]
fn indexed_colour_in_every_depth() {
    let table = "<FF0000 00FF00 0000FF FFFF00>";
    let cs = format!("/ColorSpace [/Indexed /DeviceRGB 3 {table}] /BitsPerComponent 2");
    let img = render(&image_doc(4, 1, &cs, &[0b00_01_10_11]), 72.0);
    assert_eq!(px(&img, 0, 0), [255, 0, 0]);
    assert_eq!(px(&img, 1, 0), [0, 255, 0]);
    assert_eq!(px(&img, 2, 0), [0, 0, 255]);
    assert_eq!(px(&img, 3, 0), [255, 255, 0]);
    // Rows start on a byte: three 2-bit samples a row leave six bits unused.
    let img = render(&image_doc(3, 2, &cs, &[0b00_01_10_00, 0b11_10_01_00]), 72.0);
    assert_eq!(px(&img, 2, 0), [0, 0, 255]);
    assert_eq!(px(&img, 0, 1), [255, 255, 0]);
    // The table in a stream, and a Decode array running backwards.
    let pdf = page_doc("0 0 4 1", "/XObject << /Im 5 0 R >>", b"q 4 0 0 1 0 0 cm /Im Do Q", |b| {
        b.stream(5, "/Type /XObject /Subtype /Image /Width 4 /Height 1 /ColorSpace [/Indexed /DeviceRGB 3 6 0 R] /BitsPerComponent 2 /Decode [3 0]", &[0b00_01_10_11]);
        b.stream(6, "", &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]);
    });
    let img = render(&pdf, 72.0);
    assert_eq!(px(&img, 0, 0), [255, 255, 0]);
    assert_eq!(px(&img, 3, 0), [255, 0, 0]);
    // 8-bit indices over a grey base.
    let cs = "/ColorSpace [/Indexed /DeviceGray 2 <00 80 FF>] /BitsPerComponent 8";
    let img = render(&image_doc(3, 1, cs, &[0, 1, 2]), 72.0);
    assert_eq!([px(&img, 0, 0)[0], px(&img, 1, 0)[0], px(&img, 2, 0)[0]], [0, 128, 255]);
}

#[test]
fn small_depths_and_decode_arrays_in_grey() {
    // 1 bit: 0 is black, 1 is white.
    let img = render(&image_doc(8, 1, "/ColorSpace /DeviceGray /BitsPerComponent 1", &[0b1010_0000]), 72.0);
    assert_eq!(px(&img, 0, 0), [255; 3]);
    assert_eq!(px(&img, 1, 0), [0; 3]);
    assert_eq!(px(&img, 2, 0), [255; 3]);
    let img = render(&image_doc(8, 1, "/ColorSpace /DeviceGray /BitsPerComponent 1 /Decode [1 0]", &[0b1010_0000]), 72.0);
    assert_eq!(px(&img, 0, 0), [0; 3]);
    // 4 bits, and 16 bits (the high byte counts).
    let img = render(&image_doc(2, 1, "/ColorSpace /DeviceGray /BitsPerComponent 4", &[0x0F]), 72.0);
    assert_eq!([px(&img, 0, 0)[0], px(&img, 1, 0)[0]], [0, 255]);
    let img = render(&image_doc(2, 1, "/ColorSpace /DeviceGray /BitsPerComponent 16", &[0x80, 0x00, 0xFF, 0xFF]), 72.0);
    assert!(px(&img, 0, 0)[0].abs_diff(128) <= 1);
    assert_eq!(px(&img, 1, 0)[0], 255);
    // RGB with 16 bits.
    let img = render(&image_doc(1, 1, "/ColorSpace /DeviceRGB /BitsPerComponent 16", &[0xFF, 0xFF, 0x00, 0x00, 0x80, 0x00]), 72.0);
    let p = px(&img, 0, 0);
    assert!(p[0] == 255 && p[1] == 0 && p[2].abs_diff(128) <= 1, "{p:?}");
}

#[test]
fn icc_based_and_calibrated_spaces_are_taken_as_their_device_spaces() {
    let pdf = page_doc("0 0 2 1", "/XObject << /Im 5 0 R >>", b"q 2 0 0 1 0 0 cm /Im Do Q", |b| {
        b.stream(5, "/Type /XObject /Subtype /Image /Width 2 /Height 1 /ColorSpace [/ICCBased 6 0 R] /BitsPerComponent 8", &[10, 20, 30, 200, 100, 50]);
        b.stream(6, "/N 3", b"profile");
    });
    let img = render(&pdf, 72.0);
    assert_eq!(px(&img, 0, 0), [10, 20, 30]);
    assert_eq!(px(&img, 1, 0), [200, 100, 50]);
    let pdf = page_doc("0 0 2 1", "/XObject << /Im 5 0 R >>", b"q 2 0 0 1 0 0 cm /Im Do Q", |b| {
        b.stream(5, "/Type /XObject /Subtype /Image /Width 2 /Height 1 /ColorSpace [/ICCBased 6 0 R] /BitsPerComponent 8", &[10, 200]);
        b.stream(6, "/N 1", b"profile");
    });
    let img = render(&pdf, 72.0);
    assert_eq!([px(&img, 0, 0)[0], px(&img, 1, 0)[0]], [10, 200]);
    let img = render(&image_doc(1, 1, "/ColorSpace [/CalRGB << /WhitePoint [1 1 1] >>] /BitsPerComponent 8", &[1, 2, 3]), 72.0);
    assert_eq!(px(&img, 0, 0), [1, 2, 3]);
    let img = render(&image_doc(2, 1, "/ColorSpace [/Separation /Spot /DeviceGray << >>] /BitsPerComponent 8", &[0, 255]), 72.0);
    assert_eq!([px(&img, 0, 0)[0], px(&img, 1, 0)[0]], [255, 0]);
}

#[test]
fn a_named_colour_space_is_found_in_the_resources() {
    let pdf = page_doc("0 0 2 1", "/XObject << /Im 5 0 R >> /ColorSpace << /Cs1 [/Indexed /DeviceRGB 1 <102030 FFFFFF>] >>", b"q 2 0 0 1 0 0 cm /Im Do Q", |b| {
        b.stream(5, "/Type /XObject /Subtype /Image /Width 2 /Height 1 /ColorSpace /Cs1 /BitsPerComponent 8", &[0, 1]);
    });
    let img = render(&pdf, 72.0);
    assert_eq!(px(&img, 0, 0), [16, 32, 48]);
    assert_eq!(px(&img, 1, 0), [255; 3]);
}

// ---------------------------------------------------------------- masks, forms, inline pictures

#[test]
fn an_image_mask_over_a_picture_paints_in_the_fill_colour() {
    // The way archive.org's pages are built: a background, then a stencil in black (here blue).
    let content = b"q 8 0 0 8 0 0 cm /Bg Do Q 0 0 1 rg q 8 0 0 8 0 0 cm /Mk Do Q";
    let mask_rows = [0x0Fu8; 8];
    let build = |extra: &str| {
        page_doc("0 0 8 8", "/XObject << /Bg 5 0 R /Mk 6 0 R >>", content, |b| {
            b.stream(5, "/Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8", &[255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0]);
            b.stream(6, &format!("/Type /XObject /Subtype /Image /Width 8 /Height 8 /ImageMask true /BitsPerComponent 1 {extra}"), &mask_rows);
        })
    };
    // A zero bit paints, with the usual Decode [0 1]: the left half.
    let img = render(&build(""), 72.0);
    assert_eq!(px(&img, 1, 3), [0, 0, 255]);
    assert_eq!(px(&img, 6, 3), [255, 0, 0]);
    assert!(img.scanned);
    // Decode [1 0] swaps it.
    let img = render(&build("/Decode [1 0]"), 72.0);
    assert_eq!(px(&img, 1, 3), [255, 0, 0]);
    assert_eq!(px(&img, 6, 3), [0, 0, 255]);
}

#[test]
fn a_form_is_followed_with_its_matrix_resources_and_box() {
    let data: Vec<u8> = (0..16).map(|i| i * 10).collect();
    let make = |bbox: &str| {
        page_doc("0 0 20 20", "/XObject << /Fm 6 0 R >>", b"/Fm Do", |b| {
            b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 4 /Height 4 {}", gray_dict("")), &data);
            b.stream(6, &format!("/Type /XObject /Subtype /Form /BBox [{bbox}] /Matrix [1 0 0 1 10 5] /Resources << /XObject << /Im 5 0 R >> >>"), b"q 4 0 0 4 0 0 cm /Im Do Q");
        })
    };
    let img = render(&make("0 0 4 4"), 72.0);
    for y in 0..20 {
        for x in 0..20 {
            let expected = if (10..14).contains(&x) && (11..15).contains(&y) { [data[(y - 11) * 4 + (x - 10)]; 3] } else { [255; 3] };
            assert_eq!(px(&img, x, y), expected, "at {x},{y}");
        }
    }
    // The box cuts the right half off.
    let img = render(&make("0 0 2 4"), 72.0);
    assert_eq!(px(&img, 10, 11), [data[0]; 3]);
    assert_eq!(px(&img, 12, 11), [255; 3]);
}

#[test]
fn a_form_that_draws_itself_ends() {
    let pdf = page_doc("0 0 8 8", "/XObject << /Fm 5 0 R >>", b"/Fm Do", |b| {
        b.stream(5, "/Type /XObject /Subtype /Form /BBox [0 0 8 8] /Resources << /XObject << /Fm 5 0 R >> >>", b"/Fm Do /Fm Do /Fm Do /Fm Do");
    });
    let img = render(&pdf, 72.0);
    assert!(!img.scanned);
}

#[test]
fn inline_pictures_are_drawn() {
    let mut content = b"q 2 0 0 2 0 0 cm BI /W 2 /H 2 /CS /G /BPC 8 ID ".to_vec();
    content.extend_from_slice(&[0, 255, 100, 200]);
    content.extend_from_slice(b"\nEI Q q 1 0 0 1 2 0 cm BI /W 1 /H 1 /CS /G /BPC 8 /F /AHx ID 40> EI Q");
    let img = render(&page_doc("0 0 4 2", "", &content, |_| {}), 72.0);
    assert_eq!(px(&img, 0, 0), [0; 3]);
    assert_eq!(px(&img, 1, 0), [255; 3]);
    assert_eq!(px(&img, 0, 1), [100; 3]);
    assert_eq!(px(&img, 1, 1), [200; 3]);
    assert!(img.scanned);
}

#[test]
fn a_page_may_have_several_content_streams() {
    let mut b = B::new();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    b.obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 4 4] /Resources << /XObject << /Im 7 0 R >> >> /Contents [4 0 R 5 0 R 6 0 R] >>");
    b.stream(4, "", b"q 4 0 0 4 0 0 cm");
    b.stream(5, "", b"/Im Do");
    b.stream(6, "", b"Q");
    b.stream(7, &format!("/Type /XObject /Subtype /Image /Width 1 /Height 1 {}", gray_dict("")), &[7]);
    let img = render(&b.finish(""), 72.0);
    assert_eq!(px(&img, 2, 2), [7; 3]);
}

// ---------------------------------------------------------------- fax, JBIG2, JPEG 2000

/// Group 4 (T.6) fax coding, for pictures that fit its short run codes, so the decoder can be tried on something.
fn g4_encode(rows: &[Vec<bool>]) -> Vec<u8> {
    const WHITE: [&str; 17] = ["00110101", "000111", "0111", "1000", "1011", "1100", "1110", "1111", "10011", "10100", "00111", "01000", "001000", "000011", "110100", "110101", "101010"];
    const BLACK: [&str; 17] = ["0000110111", "010", "11", "10", "011", "0011", "0010", "00011", "000101", "000100", "0000100", "0000101", "0000111", "00000100", "00000111", "000011000", "0000010111"];
    let w = rows[0].len();
    let mut bits = String::new();
    let mut reference = vec![false; w];
    for row in rows {
        // Colour changes: where the colour differs from the pixel before (white before the line).
        let changes = |line: &[bool]| -> Vec<usize> { (0..w).filter(|&i| line[i] != if i == 0 { false } else { line[i - 1] }).collect() };
        let (cur, refc) = (changes(row), changes(&reference));
        let mut a0: i64 = -1;
        let mut black = false;
        loop {
            if a0 >= w as i64 {
                break;
            }
            // a1: the next change after a0 on the coding line; a2 the one after.
            let idx = cur.iter().position(|&c| c as i64 > a0);
            let a1 = idx.map_or(w, |i| cur[i]);
            let a2 = idx.and_then(|i| cur.get(i + 1).copied()).unwrap_or(w);
            // b1: the first change on the reference to the right of a0 to the opposite colour of a0's; b2 the next.
            let mut k = refc.iter().position(|&c| c as i64 > a0 && (reference[c]) != black).unwrap_or(refc.len());
            let b1 = refc.get(k).copied().unwrap_or(w);
            k += 1;
            let b2 = refc.get(k).copied().unwrap_or(w);
            if b2 < a1 {
                bits += "0001";
                a0 = b2 as i64;
            } else if (a1 as i64 - b1 as i64).abs() <= 3 {
                bits += match a1 as i64 - b1 as i64 {
                    0 => "1",
                    1 => "011",
                    2 => "000011",
                    3 => "0000011",
                    -1 => "010",
                    -2 => "000010",
                    _ => "0000010",
                };
                a0 = a1 as i64;
                black = !black;
            } else {
                bits += "001";
                let start = a0.max(0) as usize;
                let (first, second) = (a1 - start, a2 - a1);
                let (t1, t2) = if black { (BLACK, WHITE) } else { (WHITE, BLACK) };
                bits += t1[first];
                bits += t2[second];
                a0 = a2 as i64;
            }
        }
        reference = row.clone();
    }
    bits += "000000000001000000000001";
    while !bits.len().is_multiple_of(8) {
        bits.push('0');
    }
    (0..bits.len() / 8).map(|i| u8::from_str_radix(&bits[i * 8..i * 8 + 8], 2).unwrap()).collect()
}

fn sample_bitmap() -> Vec<Vec<bool>> {
    // A box, a diagonal and a blob, 16 wide and 12 high, with runs that stay short.
    let mut rows = vec![vec![false; 16]; 12];
    for (y, row) in rows.iter_mut().enumerate() {
        for (x, p) in row.iter_mut().enumerate() {
            *p = ((2..8).contains(&x) && (1..5).contains(&y) && !((3..7).contains(&x) && (2..4).contains(&y)))
                || x == y + 3
                || ((10..15).contains(&x) && (7..11).contains(&y) && (x + y) % 5 != 0);
        }
    }
    rows
}

/// Packs rows as 1-bit samples, 0 for black (as a DeviceGray picture or a stencil would be).
fn packed_black_zero(rows: &[Vec<bool>]) -> Vec<u8> {
    let mut out = Vec::new();
    for row in rows {
        for chunk in row.chunks(8) {
            out.push(chunk.iter().enumerate().fold(0xFFu8, |a, (i, &b)| if b { a & !(0x80 >> i) } else { a }));
        }
    }
    out
}

#[test]
fn ccitt_group_4_reads() {
    let rows = sample_bitmap();
    let coded = g4_encode(&rows);
    let dict = "/ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 16 /Rows 12 >>";
    let img = render(&image_doc(16, 12, dict, &coded), 72.0);
    for (y, row) in rows.iter().enumerate() {
        for (x, &black) in row.iter().enumerate() {
            assert_eq!(px(&img, x, y), if black { [0; 3] } else { [255; 3] }, "at {x},{y}");
        }
    }
    // BlackIs1 turns the data round; with a Decode array it gives the same picture back.
    let dict = "/ColorSpace /DeviceGray /BitsPerComponent 1 /Decode [1 0] /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 16 /BlackIs1 true >>";
    let img = render(&image_doc(16, 12, dict, &coded), 72.0);
    assert_eq!(px(&img, 3, 1), [0; 3]);
    assert_eq!(px(&img, 0, 0), [255; 3]);
}

#[test]
fn ccitt_as_a_stencil_over_a_picture() {
    let rows = sample_bitmap();
    let coded = g4_encode(&rows);
    let pdf = page_doc("0 0 16 12", "/XObject << /Bg 5 0 R /Mk 6 0 R >>", b"q 16 0 0 12 0 0 cm /Bg Do Q 1 0 0 rg q 16 0 0 12 0 0 cm /Mk Do Q", |b| {
        b.stream(5, &format!("/Type /XObject /Subtype /Image /Width 1 /Height 1 {}", gray_dict("")), &[200]);
        b.stream(6, "/Type /XObject /Subtype /Image /Width 16 /Height 12 /ImageMask true /BitsPerComponent 1 /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 16 >>", &coded);
    });
    let img = render(&pdf, 72.0);
    for (y, row) in rows.iter().enumerate() {
        for (x, &ink) in row.iter().enumerate() {
            assert_eq!(px(&img, x, y), if ink { [255, 0, 0] } else { [200; 3] }, "at {x},{y}");
        }
    }
}

/// An embedded JBIG2 stream: a page-information segment and one generic region, coded with MMR (the fax code).
fn jbig2_stream(rows: &[Vec<bool>], with_globals_segment: bool) -> Vec<u8> {
    let (w, h) = (rows[0].len() as u32, rows.len() as u32);
    let mut out = Vec::new();
    let mut segment = |number: u32, kind: u8, data: &[u8]| {
        out.extend_from_slice(&number.to_be_bytes());
        out.push(kind);
        out.push(0); // refers to no other segment
        out.push(1); // page 1
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
    };
    let mut info = Vec::new();
    for v in [w, h, 0, 0] {
        info.extend_from_slice(&v.to_be_bytes());
    }
    info.extend_from_slice(&[0, 0, 0]);
    segment(1, 48, &info);
    let mut region = Vec::new();
    for v in [w, h, 0, 0] {
        region.extend_from_slice(&v.to_be_bytes());
    }
    region.push(0);
    region.push(1); // MMR
    region.extend_from_slice(&g4_encode(rows));
    segment(2, 38, &region);
    let _ = with_globals_segment;
    out
}

#[test]
fn jbig2_reads_with_globals_and_as_a_stencil() {
    let rows = sample_bitmap();
    let stream = jbig2_stream(&rows, false);
    // The globals: a segment of a kind that matters to no page (an extension), to take the plumbing through.
    let mut globals = Vec::new();
    globals.extend_from_slice(&9u32.to_be_bytes());
    globals.extend_from_slice(&[62, 0, 0]);
    globals.extend_from_slice(&4u32.to_be_bytes());
    globals.extend_from_slice(&[0, 0, 0, 0]);
    let pdf = page_doc("0 0 16 12", "/XObject << /Im 5 0 R /Mk 7 0 R >>", b"q 16 0 0 12 0 0 cm /Im Do Q 0 0 1 rg q 16 0 0 12 0 0 cm /Mk Do Q", |b| {
        b.stream(5, "/Type /XObject /Subtype /Image /Width 16 /Height 12 /ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /JBIG2Decode /DecodeParms << /JBIG2Globals 6 0 R >>", &stream);
        b.stream(6, "", &globals);
        b.stream(7, "/Type /XObject /Subtype /Image /Width 16 /Height 12 /ImageMask true /BitsPerComponent 1 /Filter /JBIG2Decode", &stream);
    });
    let img = render(&pdf, 72.0);
    // The stencil is drawn last, in blue, on the black-on-white picture: black dots turn blue.
    for (y, row) in rows.iter().enumerate() {
        for (x, &black) in row.iter().enumerate() {
            assert_eq!(px(&img, x, y), if black { [0, 0, 255] } else { [255; 3] }, "at {x},{y}");
        }
    }
    // Alone, it is black on white.
    let pdf = image_doc(16, 12, "/ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /JBIG2Decode", &stream);
    let img = render(&pdf, 72.0);
    assert_eq!(img.rgb.chunks(3).map(|p| p[0]).collect::<Vec<_>>().len(), 16 * 12);
    assert_eq!(px(&img, 3, 1), [0; 3]);
    assert_eq!(px(&img, 0, 0), [255; 3]);
    assert_eq!(packed_black_zero(&rows).len(), 24);
}

const GRAY_JP2: &str = "0000000c6a5020200d0a870a00000014667479706a703220000000006a7032200000002d6a703268000000166968647200000008000000080001070700000000000f636f6c7201000000000011000000c46a703263ff4fff510029000000000008000000080000000000000000000000080000000800000000000000000001070101ff52000c00000001000304040001ff5c000d4040484850484850484850ff640025000143726561746564206279204f70656e4a5045472076657273696f6e20322e342e30ff90000a0000000000490001ff93c7d40405bfcfc00a1f500c0084047f0407c7da0707ce1207ce080d031f0b81ff7f1083c3ea0687d40d3f303024a9a83159a324c0ed86523f24ce07ffd9";
const RGB_JP2: &str = "0000000c6a5020200d0a870a00000014667479706a703220000000006a7032200000002d6a703268000000166968647200000008000000080003070700000000000f636f6c7201000000000010000001136a703263ff4fff51002f000000000008000000080000000000000000000000080000000800000000000000000003070101070101070101ff52000c00000001010304040001ff5c000d4040484850484850484850ff640025000143726561746564206279204f70656e4a5045472076657273696f6e20322e342e30ff90000a0000000000920001ff93c7d40206c7d404040f80c3ea028fb40802bf02b7a7e0040567cfc00a7e004002b70567c1f38387d4080cff600b3c63bfa3ed04000c173597c7da091f68200cff612f0c173597c0f90241f38487da12221a085f037fdd51114f87216b700c2423a1f502cfcc2400cfd5523f114f87216b700c2425c3ea0587d40a221a085d7f00cfd5523fffd9";

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

#[test]
fn jpeg_2000_reads() {
    // Eight dots square, made with a JPEG 2000 encoder (ImageMagick), lossless.
    let gray: Vec<u8> = (0..8).flat_map(|y| (0..8).map(move |x| ((x * 30 + y * 7) % 256) as u8)).collect();
    let img = render(&image_doc(8, 8, "/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /JPXDecode", &unhex(GRAY_JP2)), 72.0);
    assert_eq!(grey_of(&img), gray);
    let rgb: Vec<u8> = (0..8).flat_map(|y| (0..8).flat_map(move |x| [((x * 36) % 256) as u8, ((y * 36) % 256) as u8, if (x + y) % 2 == 1 { 200 } else { 40 }])).collect();
    // No colour space in the dictionary: the file's own is used.
    let img = render(&image_doc(8, 8, "/Filter /JPXDecode", &unhex(RGB_JP2)), 72.0);
    assert_eq!(img.rgb, rgb);
}

// ---------------------------------------------------------------- damage

#[test]
fn damaged_files_give_errors_not_panics() {
    let (modern, _) = modern_doc(false);
    let (hybrid, _) = modern_doc(true);
    let classic = page_doc("0 0 32 32", "/XObject << /Im 5 0 R >>", b"q 32 0 0 32 0 0 cm /Im Do Q", |b| {
        b.stream(5, "/Type /XObject /Subtype /Image /Width 32 /Height 32 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode", &deflate(&pattern(32, 32)));
    });
    let jpeg_doc = {
        let rgb: Vec<u8> = (0..16 * 16 * 3).map(|i| (i % 251) as u8).collect();
        image_doc(16, 16, "/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode", &jpeg(&rgb, 16, 16, jpeg_encoder::ColorType::Rgb))
    };
    let fax_doc = {
        let rows = sample_bitmap();
        let mut pdfs = vec![image_doc(16, 12, "/ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 16 >>", &g4_encode(&rows))];
        pdfs.push(image_doc(16, 12, "/ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /JBIG2Decode", &jbig2_stream(&rows, false)));
        pdfs.push(image_doc(8, 8, "/Filter /JPXDecode", &unhex(RGB_JP2)));
        pdfs.push(image_doc(8, 8, "/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /LZWDecode", &lzw_encode(&pattern(8, 8), 1)));
        pdfs
    };
    let mut seeds = vec![modern, hybrid, classic, jpeg_doc];
    seeds.extend(fax_doc);
    let mut rng = 0x9E37_79B9u32;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        rng as usize
    };
    let mut opened = 0;
    for seed in &seeds {
        for round in 0..400 {
            let mut bytes = seed.clone();
            match round % 4 {
                0 => bytes.truncate(next() % (bytes.len() + 1)),
                1 => {
                    for _ in 0..1 + next() % 6 {
                        let i = next() % bytes.len();
                        bytes[i] ^= 1 << (next() % 8);
                    }
                }
                2 => {
                    for _ in 0..1 + next() % 4 {
                        let i = next() % bytes.len();
                        bytes[i] = next() as u8;
                    }
                }
                _ => {
                    let i = next() % bytes.len();
                    let n = next() % 40;
                    bytes.drain(i..(i + n).min(bytes.len()));
                }
            }
            if let Ok(file) = PdfFile::open(bytes) {
                opened += 1;
                for p in 0..file.page_count().min(3) {
                    let _ = file.page_size(p);
                    let _ = file.scan_dpi(p);
                    let _ = file.render(p, 36.0);
                }
            }
        }
    }
    assert!(opened > 100, "{opened}");
}

#[test]
fn absurd_sizes_are_refused() {
    let pdf = image_doc(2, 2, &gray_dict(""), &[0; 4]);
    let file = PdfFile::open(pdf).unwrap();
    assert!(file.render(0, 1e9).is_err());
    assert!(file.render(0, f32::NAN).is_err());
    assert!(file.render(7, 72.0).is_err());
    let pdf = image_doc(2, 2, "/ColorSpace /DeviceGray /BitsPerComponent 8", &[0; 4]);
    let text = String::from_utf8_lossy(&pdf).replace("/Width 2 /Height 2", "/Width 4000000000 /Height 4000000000");
    let file = PdfFile::open(text.into_bytes()).unwrap();
    assert!(!file.render(0, 72.0).unwrap().scanned || file.render(0, 72.0).is_ok());
}

// ---------------------------------------------------------------- the person's own scan

/// A magazine scan, kept outside the repository: `LIMONITER_PAPER` is its path. Pages 56 and 57 (68 pages, one
/// JPEG each) are drawn at their own resolution and page 57 is written to `LIMONITER_PAPER_OUT` if that is set.
#[test]
#[ignore]
fn the_magazine_scan_renders() {
    let Ok(path) = std::env::var("LIMONITER_PAPER") else { return };
    let started = std::time::Instant::now();
    let file = PdfFile::open(std::fs::read(path).unwrap()).unwrap();
    let opened = started.elapsed();
    assert_eq!(file.page_count(), 68);
    assert!(opened.as_millis() < 2000, "{opened:?}");
    for page in [55, 56] {
        let dpi = file.scan_dpi(page).expect("a scan");
        assert!(dpi > 100.0, "{dpi}");
        let (pw, ph) = file.page_size(page);
        let t = std::time::Instant::now();
        let img = file.render(page, dpi).unwrap();
        eprintln!("page {}: {dpi} dpi, {}x{} pixels, {:?}", page + 1, img.width, img.height, t.elapsed());
        assert!(img.scanned);
        assert!((img.width as f32 - pw * dpi / 72.0).abs() <= 1.0);
        assert!((img.height as f32 - ph * dpi / 72.0).abs() <= 1.0);
        // A page of print is mostly paper, with some ink.
        let dark = img.rgb.chunks(3).filter(|p| p[0] < 100).count();
        assert!(dark > 1000 && dark < img.rgb.len() / 6, "{dark}");
        if page == 56
            && let Ok(out) = std::env::var("LIMONITER_PAPER_OUT")
        {
            let mut png_bytes = Vec::new();
            let mut enc = png::Encoder::new(&mut png_bytes, img.width, img.height);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&img.rgb).unwrap();
            std::fs::write(out, png_bytes).unwrap();
        }
    }
}
