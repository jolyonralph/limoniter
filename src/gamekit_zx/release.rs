//! The release: a tape (.tap) that loads on a 48K Spectrum as a game does. A BASIC loader sets the colours to black,
//! loads the loading screen (SCREEN$), loads the code, and starts it; the screen shows while the code loads.

use crate::asm::Assembly;

/// The Spectrum's address for the code, where the tables start.
pub const CODE_START: i64 = 0x8000;

fn set_pixel(bitmap: &mut [u8], x: usize, y: usize) {
    if x < 256 && y < 192 {
        bitmap[crate::zx_screen::row_offset(y) + x / 8] |= 0x80 >> (x % 8);
    }
}

/// A line of text in the ROM's letters, each blown up `scale` times, from a pixel position.
fn big_text(bitmap: &mut [u8], text: &str, x: usize, y: usize, scale: usize) {
    for (i, c) in text.chars().enumerate() {
        let glyph = crate::zx_screen::glyph(c);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..8 {
                if bits & (0x80 >> col) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            set_pixel(bitmap, x + (i * 8 + col) * scale + dx, y + row * scale + dy);
                        }
                    }
                }
            }
        }
    }
}

fn set_colour(attrs: &mut [u8], row: usize, col: usize, attr: u8) {
    if row < 24 && col < 32 {
        attrs[row * 32 + col] = attr;
    }
}

/// The loading screen: a lemon, the title and a line of small print, in the Spectrum's own screen layout (6144
/// bytes of bitmap, 768 of colour). `title` and `subtitle` are drawn as they are (capitals look best).
pub fn loading_screen(title: &str, subtitle: &str) -> Vec<u8> {
    let mut bitmap = vec![0u8; 6144];
    let mut attrs = vec![0u8; 768];
    // A frame of dots round the screen, in blue.
    for x in (0..256).step_by(4) {
        for y in [4, 5, 186, 187] {
            set_pixel(&mut bitmap, x, y);
        }
    }
    for y in (4..188).step_by(4) {
        for x in [4, 5, 250, 251] {
            set_pixel(&mut bitmap, x, y);
        }
    }
    for row in 0..24 {
        for col in 0..32 {
            if row == 0 || row == 23 || col == 0 || col == 31 {
                set_colour(&mut attrs, row, col, 0x41);
            }
        }
    }
    // The lemon: an ellipse with a point at each end, filled in yellow, with a leaf.
    for y in 24..96usize {
        for x in 64..192usize {
            let dx = (x as f64 - 128.0) / 62.0;
            let dy = (y as f64 - 60.0) / 33.0;
            let pointed = dx.abs().powf(1.6) + dy.abs().powf(2.0);
            if (pointed <= 1.0 && (x + y) % 2 == 0) || pointed <= 0.8 {
                set_pixel(&mut bitmap, x, y);
            }
        }
    }
    for row in 3..12 {
        for col in 8..24 {
            set_colour(&mut attrs, row, col, 0x46);
        }
    }
    for y in 16..30usize {
        for x in 132..150usize {
            let (dx, dy) = ((x as f64 - 141.0) / 9.0, (y as f64 - 23.0) / 7.0);
            if dx * dx + dy * dy <= 1.0 {
                set_pixel(&mut bitmap, x, y);
            }
        }
    }
    for row in 2..4 {
        for col in 16..19 {
            set_colour(&mut attrs, row, col, 0x44);
        }
    }
    let centre = |text: &str, scale: usize| 128usize.saturating_sub(text.chars().count() * 4 * scale);
    big_text(&mut bitmap, title, centre(title, 2), 112, 2);
    for row in 14..16 {
        for col in 0..32 {
            set_colour(&mut attrs, row, col, 0x45);
        }
    }
    big_text(&mut bitmap, subtitle, centre(subtitle, 1), 140, 1);
    for col in 0..32 {
        set_colour(&mut attrs, 17, col, 0x43);
    }
    big_text(&mut bitmap, "LOADING", centre("LOADING", 1), 160, 1);
    for col in 0..32 {
        set_colour(&mut attrs, 20, col, 0x42);
    }
    bitmap.extend(attrs);
    bitmap
}

/// The tape for an assembled program: the BASIC loader, the screen, and the code from `CODE_START` to the end of
/// what was assembled, started where the source says.
pub fn release_tap(assembly: &Assembly, name: &str, screen: &[u8]) -> Result<Vec<u8>, String> {
    if !assembly.ok() {
        return Err(crate::i18n::tr("The program doesn't assemble.").into());
    }
    let (Some(low), Some(high)) = (assembly.lowest(), assembly.highest()) else {
        return Err(crate::i18n::tr("Nothing was assembled.").into());
    };
    if low != CODE_START {
        return Err(crate::i18n::tf!("The code starts at ${low:04X}, not at ${CODE_START:04X}."));
    }
    if high > 0xFC00 {
        return Err(crate::i18n::tf!("The code reaches ${high:04X}, into the stack and the interrupt table."));
    }
    if screen.len() != 6912 {
        return Err(crate::i18n::tf!("A loading screen is 6912 bytes, not {}.", screen.len()));
    }
    let start = assembly.start().unwrap_or(low);
    let short: String = name.chars().filter(|c| (' '..='~').contains(c)).take(10).collect();
    let lines = [
        format!("10 CLEAR VAL \"{}\"", CODE_START - 1),
        "20 BORDER 0: PAPER 0: INK 0: CLS".to_string(),
        "30 LOAD \"\" SCREEN$".to_string(),
        "40 LOAD \"\" CODE".to_string(),
        format!("50 RANDOMIZE USR VAL \"{start}\""),
    ];
    let program = crate::basic::tokenise_spectrum(&lines, crate::basic::ZxDialect::Spectrum)?;
    let mut tape = crate::basic::spectrum_tape(&program, &short, Some(10));
    let header = |title: &[u8], length: usize, at: u16| {
        let mut h = vec![3u8];
        let mut field: Vec<u8> = title.iter().copied().take(10).collect();
        field.resize(10, b' ');
        h.extend(field);
        h.extend((length as u16).to_le_bytes());
        h.extend(at.to_le_bytes());
        h.extend(32768u16.to_le_bytes());
        crate::basic::tap_block(0, &h)
    };
    tape.extend(header(b"screen", screen.len(), 0x4000));
    tape.extend(crate::basic::tap_block(0xFF, screen));
    let code = assembly.image(low, high);
    tape.extend(header(short.as_bytes(), code.len(), low as u16));
    tape.extend(crate::basic::tap_block(0xFF, &code));
    Ok(tape)
}
