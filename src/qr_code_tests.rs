use super::*;

/// A reader written for the tests, working the other way round from the encoder: format information, unmask,
/// read the zigzag, undo the interleaving, check every block's Reed-Solomon, read the bytes.
fn read(qr: &Qr) -> Result<Vec<u8>, String> {
    let n = qr.size();
    let g = Grid::new(qr.version);
    // The format information from its first copy.
    let bit = |x: usize, y: usize| u32::from(qr.dark(x, y));
    let mut bits = 0u32;
    for i in 0..=5 {
        bits |= bit(8, i) << i;
    }
    bits |= bit(8, 7) << 6 | bit(8, 8) << 7 | bit(7, 8) << 8;
    for i in 9..15 {
        bits |= bit(14 - i, 8) << i;
    }
    let data = (bits ^ 0x5412) >> 10;
    let ecc = Ecc::ALL.into_iter().find(|e| e.format_bits() == data >> 3).ok_or("no level")?;
    let mask = (data & 7) as u8;
    assert_eq!((ecc, mask), (qr.ecc, qr.mask));
    // The second copy says the same.
    let mut second = 0u32;
    for i in 0..8 {
        second |= bit(n - 1 - i, 8) << i;
    }
    for i in 8..15 {
        second |= bit(8, n - 15 + i) << i;
    }
    assert_eq!(second, bits);
    let mut unmasked = Grid { size: n, version: qr.version, dark: qr.dark.clone(), function: g.function.clone() };
    unmasked.apply_mask(mask);
    // Read the zigzag.
    let total = raw_modules(qr.version) / 8;
    let mut words = vec![0u8; total];
    let mut i = 0usize;
    let mut right = n as i32 - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for vert in 0..n {
            for j in 0..2 {
                let x = (right - j) as usize;
                let y = if ((right + 1) & 2) == 0 { n - 1 - vert } else { vert };
                if !g.function[y * n + x] && i < total * 8 {
                    if unmasked.dark[y * n + x] {
                        words[i >> 3] |= 0x80 >> (i & 7);
                    }
                    i += 1;
                }
            }
        }
        right -= 2;
    }
    // Back into blocks.
    let blocks = usize::from(BLOCKS[ecc.index()][qr.version - 1]);
    let ecc_len = usize::from(ECC_PER_BLOCK[ecc.index()][qr.version - 1]);
    let short = blocks - total % blocks;
    let short_len = total / blocks;
    let mut parts: Vec<Vec<u8>> = vec![Vec::new(); blocks];
    let mut at = 0;
    for k in 0..=(short_len - ecc_len) {
        for (b, part) in parts.iter_mut().enumerate() {
            if k != short_len - ecc_len || b >= short {
                part.push(words[at]);
                at += 1;
            }
        }
    }
    let mut checks: Vec<Vec<u8>> = vec![Vec::new(); blocks];
    for _ in 0..ecc_len {
        for c in checks.iter_mut() {
            c.push(words[at]);
            at += 1;
        }
    }
    let mut stream = Vec::new();
    for (p, c) in parts.iter().zip(&checks) {
        assert_eq!(&rs_codewords(p, ecc_len), c, "a block's error correction");
        stream.extend_from_slice(p);
    }
    // The bytes.
    assert_eq!(stream[0] >> 4, 0b0100, "byte mode");
    let (len, from) = if qr.version >= 10 { ((usize::from(stream[0] & 15) << 12) | usize::from(stream[1]) << 4 | usize::from(stream[2] >> 4), 2) } else { ((usize::from(stream[0] & 15) << 4) | usize::from(stream[1] >> 4), 1) };
    Ok((0..len).map(|k| (stream[from + k] << 4) | (stream[from + k + 1] >> 4)).collect())
}

#[test]
fn reed_solomon_gives_the_known_codewords() {
    // The usual worked example: "HELLO WORLD" at 1-M.
    let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
    assert_eq!(rs_codewords(&data, 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
}

#[test]
fn what_each_version_holds_matches_the_standard() {
    // Data codewords: 1-L 19, 1-M 16, 1-Q 13, 1-H 9; 5-Q 62; 10-M 216; 40 at each level.
    assert_eq!([Ecc::L, Ecc::M, Ecc::Q, Ecc::H].map(|e| data_codewords(1, e)), [19, 16, 13, 9]);
    assert_eq!(data_codewords(5, Ecc::Q), 62);
    assert_eq!(data_codewords(10, Ecc::M), 216);
    assert_eq!([Ecc::L, Ecc::M, Ecc::Q, Ecc::H].map(|e| data_codewords(40, e)), [2956, 2334, 1666, 1276]);
    // Bytes in byte mode: 17, 14, 11, 7 at version 1; 2953 at 40-L.
    assert_eq!([Ecc::L, Ecc::M, Ecc::Q, Ecc::H].map(|e| capacity(1, e)), [17, 14, 11, 7]);
    assert_eq!([Ecc::L, Ecc::M, Ecc::Q, Ecc::H].map(|e| capacity(40, e)), [2953, 2331, 1663, 1273]);
    // Total codewords, from the module counts: 26 at version 1, 3706 at 40.
    assert_eq!(raw_modules(1) / 8, 26);
    assert_eq!(raw_modules(40) / 8, 3706);
    assert_eq!(raw_modules(7) / 8, 196);
    // Every version's blocks fill its codewords with a whole number of error correction codewords.
    for v in 1..=40 {
        for e in Ecc::ALL {
            assert!(data_codewords(v, e) > 0 && raw_modules(v) / 8 > data_codewords(v, e), "{v}{e:?}");
        }
    }
}

#[test]
fn the_format_information_has_the_known_bits() {
    // L with mask 0 is 111011111000100 in the standard's table; M with mask 0 is 101010000010010.
    let mut g = Grid::new(1);
    g.draw_format(Ecc::L, 0);
    let read = |g: &Grid| (0..15).rev().map(|i| {
        let (x, y) = if i < 6 { (8, i) } else if i == 6 { (8, 7) } else if i == 7 { (8, 8) } else if i == 8 { (7, 8) } else { (14 - i, 8) };
        char::from(b'0' + u8::from(g.dark[y * g.size + x]))
    }).collect::<String>();
    assert_eq!(read(&g), "111011111000100");
    g.draw_format(Ecc::M, 0);
    assert_eq!(read(&g), "101010000010010");
}

#[test]
fn a_version_1_code_has_the_right_patterns() {
    let qr = encode(b"HELLO WORLD", Ecc::M, 1, Some(0)).unwrap();
    assert_eq!((qr.version, qr.size()), (1, 21));
    let text = qr.as_text();
    let lines: Vec<&str> = text.lines().collect();
    // The top left finder: seven dark, then 1:1:3:1:1 rows, and its separator.
    assert!(lines[0].starts_with("#######."));
    assert!(lines[1].starts_with("#.....#."));
    assert!(lines[2].starts_with("#.###.#."));
    assert!(lines[7].starts_with("........"));
    // The timing pattern alternates between the finders, and the dark module is where it should be.
    assert_eq!(&lines[6][8..13], "#.#.#");
    assert!(qr.dark(8, 21 - 8));
}

#[test]
fn every_version_and_level_reads_back_what_went_in() {
    for v in 1..=40usize {
        for e in Ecc::ALL {
            let full = capacity(v, e);
            let data: Vec<u8> = (0..full).map(|i| (i * 31 + v) as u8).collect();
            let qr = encode(&data, e, v, None).unwrap();
            assert_eq!(qr.version, v, "{v}{e:?}");
            assert_eq!(read(&qr).unwrap(), data, "{v}{e:?}");
        }
    }
}

#[test]
fn text_picks_the_smallest_version_and_every_mask_reads() {
    let text = "https://example.com/limoniter?x=1\u{e9}\u{4e2d}".as_bytes();
    let first = encode(text, Ecc::Q, 1, None).unwrap();
    assert_eq!(version_for(text.len(), Ecc::Q, 1), Some(first.version));
    assert_eq!(read(&first).unwrap(), text);
    for m in 0..8 {
        let qr = encode(text, Ecc::Q, 1, Some(m)).unwrap();
        assert_eq!(qr.mask, m);
        assert_eq!(read(&qr).unwrap(), text);
    }
    assert_eq!(read(&encode(b"", Ecc::H, 1, None).unwrap()).unwrap(), b"");
}

#[test]
fn too_much_is_refused_and_the_least_version_is_kept() {
    assert!(encode(&vec![b'a'; 2954], Ecc::L, 1, None).is_err());
    assert!(encode(&vec![b'a'; 2953], Ecc::L, 1, None).is_ok());
    assert_eq!(encode(b"a", Ecc::L, 7, None).unwrap().version, 7);
}

#[test]
fn the_picture_and_the_svg_say_the_same_modules() {
    let qr = encode(b"hi", Ecc::L, 1, None).unwrap();
    let (w, h, rgba) = qr.rgba(3, 2, [0, 0, 0], [255, 255, 255]);
    assert_eq!((w, h), ((21 + 4) * 3, (21 + 4) * 3));
    assert_eq!(&rgba[..4], &[255, 255, 255, 255], "the margin is light");
    // The first finder's corner module, 2 margin modules in.
    let i = ((2 * 3) * w + 2 * 3) * 4;
    assert_eq!(&rgba[i..i + 3], &[0, 0, 0]);
    let svg = qr.svg(4, 4, [0, 0, 0], [255, 255, 255]);
    assert!(svg.contains("viewBox=\"0 0 29 29\"") && svg.contains("width=\"116\"") && svg.contains("M4,4h7v1h-7z"), "{svg}");
    let png = qr.png(2, 4, [0, 0, 0], [255, 255, 255]).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
}
