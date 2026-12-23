//! Tests of the EGA and VGA: their registers, pictures drawn from memory images set up here, the timing programs
//! wait on, and Limoniter's own video BIOS run on the 8088.

use super::*;
use crate::pc::video_modes::{self, ModeSet};

/// Sets a card to a mode's registers as the BIOS would (without clearing memory or loading fonts).
fn program(ega: &mut Ega, set: ModeSet, mode: u8) {
    let m = video_modes::mode_registers(set, mode).expect("the mode exists");
    let d = ega.sys_dot;
    ega.io_write(0x3C2, m.misc, d);
    for (i, v) in m.seq.iter().enumerate() {
        ega.io_write(0x3C4, i as u8 + 1, d);
        ega.io_write(0x3C5, *v, d);
    }
    let crtc = if m.misc & 1 != 0 { 0x3D4 } else { 0x3B4 };
    ega.io_write(crtc, 0x11, d);
    ega.io_write(crtc + 1, 0, d);
    for (i, v) in m.crtc.iter().enumerate() {
        ega.io_write(crtc, i as u8, d);
        ega.io_write(crtc + 1, *v, d);
    }
    ega.io_read(crtc + 6, d);
    for (i, v) in m.ac.iter().enumerate() {
        ega.io_write(0x3C0, i as u8, d);
        ega.io_write(0x3C0, *v, d);
    }
    ega.io_write(0x3C0, 0x20, d);
    for (i, v) in m.gc.iter().enumerate() {
        ega.io_write(0x3CE, i as u8, d);
        ega.io_write(0x3CF, *v, d);
    }
    if ega.is_vga() {
        let dac = match mode {
            0x13 => video_modes::dac_256(),
            4..=6 | 0x0D | 0x0E => video_modes::dac_cga(),
            7 | 0x0F => video_modes::dac_mono(),
            _ => video_modes::dac_ega(),
        };
        ega.io_write(0x3C8, 0, d);
        for v in dac {
            ega.io_write(0x3C9, v, d);
        }
    }
}

fn vga(mode: u8) -> Ega {
    let mut ega = Ega::new(Model::Vga, Monitor::Enhanced);
    program(&mut ega, ModeSet::Vga, mode);
    ega
}

fn gc(ega: &mut Ega, index: u8, value: u8) {
    ega.io_write(0x3CE, index, ega.sys_dot);
    ega.io_write(0x3CF, value, ega.sys_dot);
}

fn seq(ega: &mut Ega, index: u8, value: u8) {
    ega.io_write(0x3C4, index, ega.sys_dot);
    ega.io_write(0x3C5, value, ega.sys_dot);
}

fn crtc(ega: &mut Ega, index: u8, value: u8) {
    let port = if ega.misc & 1 != 0 { 0x3D4 } else { 0x3B4 };
    ega.io_write(port, index, ega.sys_dot);
    ega.io_write(port + 1, value, ega.sys_dot);
}

fn ac(ega: &mut Ega, index: u8, value: u8) {
    let d = ega.sys_dot;
    ega.io_read(0x3DA, d);
    ega.io_write(0x3C0, index | 0x20, d);
    ega.io_write(0x3C0, value, d);
}

fn dac_rgb(ega: &Ega, index: u8) -> [u8; 3] {
    ega.dac[usize::from(index)].map(level8)
}

#[test]
fn mode_13h_shows_each_byte_as_a_pixel_two_dots_wide_and_two_lines_high() {
    let mut ega = vga(0x13);
    for y in 0..200u32 {
        for x in 0..320u32 {
            ega.write(0xA0000 + y * 320 + x, ((x + y * 3) & 0xFF) as u8);
        }
    }
    ega.run_frames(2);
    let (w, h, _) = ega.picture();
    assert_eq!((w, h), (640, 400));
    for (x, y) in [(0usize, 0usize), (1, 0), (319, 0), (17, 33), (200, 150), (319, 199)] {
        let want = dac_rgb(&ega, ((x + y * 3) & 0xFF) as u8);
        for (dx, dy) in [(0, 0), (1, 1)] {
            assert_eq!(ega.pixel(x * 2 + dx, y * 2 + dy), want, "pixel {x},{y}");
        }
    }
    // Chain 4 puts byte n in plane n & 3, at n with its low bits clear.
    assert_eq!(ega.planes[1][4], 5);
}

#[test]
fn mode_x_unchained_shows_four_planes_side_by_side() {
    let mut ega = vga(0x13);
    seq(&mut ega, 4, 0x06);
    crtc(&mut ega, 0x14, 0x00);
    crtc(&mut ega, 0x17, 0xE3);
    // A pixel at (x, y) is in plane x & 3 at y * 80 + x / 4.
    let colour = |x: u32, y: u32| ((x * 7 + y) % 255 + 1) as u8;
    for y in 0..200u32 {
        for x in 0..320u32 {
            seq(&mut ega, 2, 1 << (x & 3));
            ega.write(0xA0000 + y * 80 + x / 4, colour(x, y));
        }
    }
    assert_eq!(ega.planes[2][80 + 1], colour(6, 1));
    ega.run_frames(2);
    for (x, y) in [(0u32, 0u32), (1, 0), (2, 0), (3, 0), (4, 0), (123, 77), (319, 199)] {
        assert_eq!(ega.pixel(x as usize * 2, y as usize * 2), dac_rgb(&ega, colour(x, y)), "pixel {x},{y}");
    }
    // Write mode 1 copies all four planes through the latches: four pixels with one byte.
    seq(&mut ega, 2, 0x0F);
    gc(&mut ega, 5, 0x41);
    ega.read(0xA0000);
    ega.write(0xA0000 + 100 * 80 + 10, 0);
    for plane in &ega.planes {
        assert_eq!(plane[100 * 80 + 10], plane[0]);
    }
}

#[test]
fn the_write_modes_latches_set_reset_rotate_and_bit_mask_work_on_the_planes() {
    let mut ega = Ega::new(Model::Ega { kilobytes: 256 }, Monitor::Enhanced);
    program(&mut ega, ModeSet::Ega350, 0x10);
    // Write mode 0, set/reset on all planes with colour 5, bit mask F0h: planes 0 and 2 get F0h.
    gc(&mut ega, 1, 0x0F);
    gc(&mut ega, 0, 0x05);
    gc(&mut ega, 8, 0xF0);
    ega.read(0xA0000);
    ega.write(0xA0000, 0x00);
    assert_eq!([ega.planes[0][0], ega.planes[1][0], ega.planes[2][0], ega.planes[3][0]], [0xF0, 0, 0xF0, 0]);
    // The other bits keep the latches': fill the bottom half with colour 2 over what's there.
    gc(&mut ega, 0, 0x02);
    gc(&mut ega, 8, 0x0F);
    ega.read(0xA0000);
    ega.write(0xA0000, 0x00);
    assert_eq!([ega.planes[0][0], ega.planes[1][0], ega.planes[2][0], ega.planes[3][0]], [0xF0, 0x0F, 0xF0, 0]);
    // Set/reset only on plane 0: the others take the CPU's data, rotated right by 4 and exclusive-ored.
    gc(&mut ega, 1, 0x01);
    gc(&mut ega, 0, 0x00);
    gc(&mut ega, 8, 0xFF);
    gc(&mut ega, 3, 0x18 | 4);
    ega.read(0xA0000);
    ega.write(0xA0000, 0x3C);
    assert_eq!([ega.planes[0][0], ega.planes[1][0], ega.planes[2][0], ega.planes[3][0]], [0xF0, 0x0F ^ 0xC3, 0xF0 ^ 0xC3, 0xC3]);
    gc(&mut ega, 3, 0);
    gc(&mut ega, 1, 0);
    // Write mode 1: the latches from one address to another.
    gc(&mut ega, 5, 0x01);
    ega.read(0xA0000);
    ega.write(0xA0000 + 1000, 0x55);
    for plane in &ega.planes {
        assert_eq!(plane[1000], plane[0]);
    }
    // Write mode 2: the CPU's low four bits as a colour, under the bit mask.
    gc(&mut ega, 5, 0x02);
    gc(&mut ega, 8, 0x81);
    ega.read(0xA0000 + 2);
    ega.write(0xA0000 + 2, 0x0A);
    assert_eq!([ega.planes[0][2], ega.planes[1][2], ega.planes[2][2], ega.planes[3][2]], [0, 0x81, 0, 0x81]);
    // Read mode 1: where the planes match colour 10 (planes 1 and 3).
    gc(&mut ega, 5, 0x08);
    gc(&mut ega, 2, 0x0A);
    gc(&mut ega, 7, 0x0F);
    assert_eq!(ega.read(0xA0000 + 2), Some(0x81));
    // With plane 3 not cared about, colour 2 matches too.
    gc(&mut ega, 2, 0x02);
    gc(&mut ega, 7, 0x07);
    assert_eq!(ega.read(0xA0000 + 2), Some(0x81));
    // Read mode 0 reads the plane the read map selects.
    gc(&mut ega, 5, 0x00);
    gc(&mut ega, 4, 1);
    assert_eq!(ega.read(0xA0000), Some(ega.planes[1][0]));
    // The map mask keeps planes from being written.
    seq(&mut ega, 2, 0x04);
    gc(&mut ega, 8, 0xFF);
    ega.write(0xA0000 + 3, 0x77);
    assert_eq!([ega.planes[0][3], ega.planes[1][3], ega.planes[2][3], ega.planes[3][3]], [0, 0, 0x77, 0]);
}

#[test]
fn the_vga_s_write_mode_3_uses_the_rotated_data_as_a_bit_mask_for_set_reset() {
    let mut ega = vga(0x12);
    gc(&mut ega, 5, 0x03);
    gc(&mut ega, 0, 0x0C);
    gc(&mut ega, 8, 0x3F);
    ega.read(0xA0000);
    ega.write(0xA0000, 0xF0);
    // Mask = F0h & 3Fh = 30h: colour 12 (planes 2 and 3) in those bits.
    assert_eq!([ega.planes[0][0], ega.planes[1][0], ega.planes[2][0], ega.planes[3][0]], [0, 0, 0x30, 0x30]);
    // The EGA has no write mode 3: nothing is written.
    let mut e = Ega::new(Model::Ega { kilobytes: 256 }, Monitor::Enhanced);
    program(&mut e, ModeSet::Ega350, 0x10);
    gc(&mut e, 5, 0x03);
    gc(&mut e, 0, 0x0C);
    e.write(0xA0000, 0xF0);
    assert_eq!(e.planes[2][0], 0);
}

#[test]
fn planar_pictures_and_the_attribute_palette() {
    let mut ega = vga(0x12);
    // A byte of colour 9 at (8..15, 10) and one of colour 4 at (16..23, 479).
    seq(&mut ega, 2, 0x09);
    ega.write(0xA0000 + 10 * 80 + 1, 0xFF);
    seq(&mut ega, 2, 0x04);
    ega.write(0xA0000 + 479 * 80 + 2, 0xFF);
    ega.run_frames(2);
    let (w, h, _) = ega.picture();
    assert_eq!((w, h), (640, 480));
    // Palette 9 is 39h in the EGA's 64 (bright blue), and 4 is red.
    assert_eq!(ega.pixel(8, 10), [0x55, 0x55, 0xFF]);
    assert_eq!(ega.pixel(15, 10), [0x55, 0x55, 0xFF]);
    assert_eq!(ega.pixel(7, 10), [0, 0, 0]);
    assert_eq!(ega.pixel(16, 479), [0xAA, 0, 0]);
    // Changing a palette register changes the colour, not the memory.
    ac(&mut ega, 4, 0x3F);
    ega.run_frames(1);
    assert_eq!(ega.pixel(16, 479), [0xFF, 0xFF, 0xFF]);
    // The colour plane enable hides plane 3: colour 9 becomes 1.
    ac(&mut ega, 0x12, 0x07);
    ega.run_frames(1);
    assert_eq!(ega.pixel(8, 10), [0, 0, 0xAA]);
}

#[test]
fn cga_modes_on_the_vga_lay_out_memory_as_the_cga_did() {
    let mut ega = vga(0x04);
    // In mode 4 the CPU sees the CGA's memory: even lines at B8000h, odd at BA000h, four pixels a byte.
    let set = |ega: &mut Ega, x: u32, y: u32, c: u8| {
        let at = 0xB8000 + (y & 1) * 0x2000 + (y / 2) * 80 + x / 4;
        let shift = 6 - 2 * (x % 4);
        let old = ega.read(at).unwrap();
        ega.write(at, (old & !(3 << shift)) | (c << shift));
    };
    set(&mut ega, 0, 0, 1);
    set(&mut ega, 1, 0, 2);
    set(&mut ega, 5, 1, 3);
    set(&mut ega, 319, 199, 1);
    ega.run_frames(2);
    let (w, h, _) = ega.picture();
    assert_eq!((w, h), (640, 400));
    // Palette 1 bright: cyan, magenta, white.
    assert_eq!(ega.pixel(0, 0), [0x55, 0xFF, 0xFF]);
    assert_eq!(ega.pixel(2, 0), [0xFF, 0x55, 0xFF]);
    assert_eq!(ega.pixel(10, 2), [0xFF, 0xFF, 0xFF]);
    assert_eq!(ega.pixel(10, 0), [0, 0, 0]);
    assert_eq!(ega.pixel(638, 398), [0x55, 0xFF, 0xFF]);
}

#[test]
fn text_mode_draws_characters_from_the_font_in_plane_2() {
    let mut ega = vga(0x03);
    let font = crate::pc::font::own_vga();
    for c in 0..256 {
        for r in 0..16 {
            ega.planes[2][c * 32 + r] = font.rows[c * 16 + r];
        }
    }
    // 'A' bright white on blue, at the top left; a box line at the second cell.
    ega.write(0xB8000, b'A');
    ega.write(0xB8001, 0x1F);
    ega.write(0xB8002, 0xC4);
    ega.write(0xB8003, 0x07);
    ega.run_frames(2);
    let (w, h, _) = ega.picture();
    assert_eq!((w, h), (720, 400));
    let glyph = font.glyph(b'A');
    for (row, bits) in glyph.iter().enumerate() {
        for x in 0..8 {
            let want = if bits & (0x80 >> x) != 0 { [0xFF, 0xFF, 0xFF] } else { [0, 0, 0xAA] };
            assert_eq!(ega.pixel(x, row), want, "dot {x},{row}");
        }
        // The ninth dot is the background for letters.
        assert_eq!(ega.pixel(8, row), [0, 0, 0xAA]);
    }
    // Box drawing characters fill their ninth dot from the eighth, so lines join.
    let line_row = (0..16).find(|r| font.glyph(0xC4)[*r] == 0xFF).unwrap();
    assert_eq!(ega.pixel(9 + 8, line_row), [0xAA, 0xAA, 0xAA]);
}

#[test]
fn the_cursor_blinks_where_the_crtc_puts_it() {
    let mut ega = vga(0x03);
    ega.write(0xB8000 + 2 * 81, 0);
    ega.write(0xB8001 + 2 * 81, 0x07);
    crtc(&mut ega, 0x0E, 0);
    crtc(&mut ega, 0x0F, 81);
    let mut seen = [false, false];
    for _ in 0..40 {
        ega.run_frames(1);
        let on = ega.pixel(9 + 3, 16 + 14) != [0, 0, 0];
        seen[usize::from(on)] = true;
        assert_eq!(ega.pixel(9 + 3, 16 + 10), [0, 0, 0], "only lines 13 to 14 hold the cursor");
    }
    assert_eq!(seen, [true, true], "the cursor blinks");
}

#[test]
fn the_split_screen_shows_memory_from_address_0_below_the_line_compare() {
    let mut ega = vga(0x13);
    for a in 0..0x10000u32 {
        ega.write(0xA0000 + a, if a < 0x8000 { 1 } else { 2 });
    }
    // Start at 2000h (chain 4 counts in fours: byte 8000h), split after line 199 of the 400.
    crtc(&mut ega, 0x0C, 0x20);
    crtc(&mut ega, 0x0D, 0x00);
    // Its ninth and tenth bits (the overflow's bit 4 and register 9's bit 6), set by the mode, cleared.
    crtc(&mut ega, 0x07, 0x0F);
    crtc(&mut ega, 0x09, 0x01);
    crtc(&mut ega, 0x18, 199);
    ega.run_frames(3);
    assert_eq!(ega.pixel(100, 0), dac_rgb(&ega, 2));
    assert_eq!(ega.pixel(100, 199), dac_rgb(&ega, 2));
    assert_eq!(ega.pixel(100, 200), dac_rgb(&ega, 1));
    assert_eq!(ega.pixel(100, 399), dac_rgb(&ega, 1));
    // The line compare's ninth bit is in the overflow, its tenth in register 9: 3FFh never matches.
    crtc(&mut ega, 0x18, 0xFF);
    crtc(&mut ega, 0x07, 0x1F);
    crtc(&mut ega, 0x09, 0x41);
    ega.run_frames(2);
    assert_eq!(ega.pixel(100, 200), dac_rgb(&ega, 2), "no split");
    assert_eq!(ega.pixel(100, 150), dac_rgb(&ega, 2));
}

#[test]
fn smooth_scrolling_pans_by_dots_and_the_start_address_waits_for_the_retrace() {
    let mut ega = vga(0x12);
    // A one-dot line at x = 8 down the screen.
    seq(&mut ega, 2, 0x0F);
    for y in 0..480 {
        ega.write(0xA0000 + y * 80 + 1, 0x80);
    }
    ega.run_frames(2);
    assert_ne!(ega.pixel(8, 5), [0, 0, 0]);
    for pan in 1..8u8 {
        ac(&mut ega, 0x13, pan);
        ega.run_frames(1);
        let x = 8 - usize::from(pan);
        assert_ne!(ega.pixel(x, 5), [0, 0, 0], "pan {pan}");
        assert_eq!(ega.pixel(x + 1, 5), [0, 0, 0], "pan {pan}");
    }
    ac(&mut ega, 0x13, 0);
    // Moving the start address a byte (8 dots) in the middle of a frame shows only from the next frame.
    ega.run_frames(1);
    while ega.line != 100 {
        let d = ega.sys_dot + 10;
        ega.run_to(d);
    }
    crtc(&mut ega, 0x0D, 1);
    let frame = ega.frames;
    while ega.frames == frame {
        let d = ega.sys_dot + 10;
        ega.run_to(d);
    }
    assert_ne!(ega.pixel(8, 300), [0, 0, 0], "the frame in progress kept its start");
    ega.run_frames(1);
    assert_ne!(ega.pixel(0, 300), [0, 0, 0]);
    assert_eq!(ega.pixel(8, 300), [0, 0, 0]);
}

#[test]
fn the_split_screen_can_stop_the_panning_below_it() {
    let mut ega = vga(0x12);
    seq(&mut ega, 2, 0x0F);
    for y in 0..480 {
        ega.write(0xA0000 + y * 80 + 1, 0x80);
    }
    crtc(&mut ega, 0x07, 0x2E);
    crtc(&mut ega, 0x09, 0x00);
    crtc(&mut ega, 0x18, 240);
    ac(&mut ega, 0x13, 3);
    ac(&mut ega, 0x10, 0x21);
    ega.run_frames(2);
    assert_ne!(ega.pixel(5, 100), [0, 0, 0]);
    assert_ne!(ega.pixel(8, 300), [0, 0, 0]);
}

/// Frames in a second of the PC's time.
fn frames_a_second(ega: &mut Ega) -> u64 {
    ega.run_frames(1);
    let start = ega.frames;
    let d = ega.sys_dot + SYSTEM_HZ;
    ega.run_to(d);
    ega.frames - start
}

#[test]
fn frame_rates_are_the_monitors_own() {
    assert_eq!(frames_a_second(&mut vga(0x13)), 70);
    assert_eq!(frames_a_second(&mut vga(0x03)), 70);
    assert!((59..=60).contains(&frames_a_second(&mut vga(0x12))));
    let mut e = Ega::new(Model::Ega { kilobytes: 256 }, Monitor::Enhanced);
    program(&mut e, ModeSet::Ega350, 0x10);
    assert!((59..=61).contains(&frames_a_second(&mut e)));
    program(&mut e, ModeSet::Ega350, 0x0D);
    assert!((59..=60).contains(&frames_a_second(&mut e)));
    // Line rates: 31.5 kHz, 21.8 kHz and 15.7 kHz.
    let v = vga(0x13);
    assert_eq!(v.dot_hz() / v.line_length(), 31_468);
    program(&mut e, ModeSet::Ega350, 0x10);
    assert_eq!(e.dot_hz() / e.line_length(), 21_850);
    program(&mut e, ModeSet::Ega350, 0x0E);
    assert_eq!(e.dot_hz() / e.line_length(), 15_699);
}

#[test]
fn the_status_register_shows_the_retrace_and_the_display_as_demos_wait_on_them() {
    let mut ega = vga(0x13);
    ega.run_frames(1);
    let (mut retrace_lines, mut display_lines) = (0, 0);
    let frame = ega.frames;
    let mut last_line = u32::MAX;
    let mut in_display = false;
    while ega.frames == frame {
        let d = ega.sys_dot + 3;
        ega.run_to(d);
        let s = ega.io_read(0x3DA, d).unwrap();
        if ega.line != last_line {
            last_line = ega.line;
            if s & 8 != 0 {
                retrace_lines += 1;
            }
            in_display = false;
        }
        if s & 1 == 0 && !in_display {
            in_display = true;
            display_lines += 1;
        }
    }
    assert_eq!(retrace_lines, 2);
    assert_eq!(display_lines, 400);
    // Reading the status resets the attribute controller's flip-flop to the index.
    ega.io_write(0x3C0, 0x31, ega.sys_dot);
    ega.io_read(0x3DA, ega.sys_dot);
    ega.io_write(0x3C0, 0x31, ega.sys_dot);
    ega.io_write(0x3C0, 0x05, ega.sys_dot);
    assert_eq!(ega.ac[0x11], 0x05);
}

#[test]
fn the_dac_is_written_and_read_three_parts_a_colour() {
    let mut ega = vga(0x13);
    ega.io_write(0x3C8, 5, 0);
    for v in [10, 20, 30, 40, 50, 60] {
        ega.io_write(0x3C9, v, 0);
    }
    assert_eq!(ega.dac[5], [10, 20, 30]);
    assert_eq!(ega.dac[6], [40, 50, 60]);
    ega.io_write(0x3C7, 6, 0);
    assert_eq!(ega.io_read(0x3C7, 0), Some(3));
    let read: Vec<u8> = (0..3).map(|_| ega.io_read(0x3C9, 0).unwrap()).collect();
    assert_eq!(read, [40, 50, 60]);
    // The pel mask picks which bits of the index reach the DAC.
    ega.write(0xA0000, 0x07);
    ega.io_write(0x3C6, 0x05, 0);
    ega.run_frames(2);
    assert_eq!(ega.pixel(0, 0), dac_rgb(&ega, 5));
}

#[test]
fn the_vga_s_protect_bit_keeps_the_timing_but_lets_the_line_compare_through() {
    let mut ega = vga(0x13);
    crtc(&mut ega, 0x11, 0x8E);
    crtc(&mut ega, 0x00, 0x10);
    assert_eq!(ega.crtc[0], 0x5F);
    crtc(&mut ega, 0x07, 0x00);
    assert_eq!(ega.crtc[7], 0x0F);
    crtc(&mut ega, 0x11, 0x0E);
    crtc(&mut ega, 0x00, 0x10);
    assert_eq!(ega.crtc[0], 0x10);
}

#[test]
fn an_ega_s_colours_follow_its_monitor() {
    let mut e = Ega::new(Model::Ega { kilobytes: 128 }, Monitor::Enhanced);
    // 200 lines: the palette's bits are RGBI, and 6 is brown.
    program(&mut e, ModeSet::Ega350, 0x0E);
    assert_eq!(e.output_rgb(0x06, false), [0xAA, 0x55, 0x00]);
    assert_eq!(e.output_rgb(0x14, false), [0xFF, 0x55, 0x55]);
    // 350 lines: rgbRGB, and 14h is brown.
    program(&mut e, ModeSet::Ega350, 0x10);
    assert_eq!(e.output_rgb(0x14, false), [0xAA, 0x55, 0x00]);
    assert_eq!(e.output_rgb(0x06, false), [0xAA, 0xAA, 0x00]);
    let mono = Ega::new(Model::Ega { kilobytes: 64 }, Monitor::Mono);
    assert_eq!(mono.output_rgb(0x18, false), [0xFF, 0xFF, 0xFF]);
    assert_eq!(mono.output_rgb(0x08, false), [0xAA, 0xAA, 0xAA]);
    // A 64K card has 16K planes: addresses wrap there.
    let mut small = Ega::new(Model::Ega { kilobytes: 64 }, Monitor::Enhanced);
    program(&mut small, ModeSet::Ega350, 0x0D);
    small.write(0xA0000 + 0x4001, 0x5A);
    assert_eq!(small.planes[0][1], 0x5A);
}

#[test]
fn the_vertical_retrace_interrupt_comes_when_enabled_and_is_cleared_by_the_crtc() {
    let mut e = Ega::new(Model::Ega { kilobytes: 256 }, Monitor::Enhanced);
    program(&mut e, ModeSet::Ega350, 0x10);
    // Bit 5 clear enables it, bit 4 set lets it latch.
    crtc(&mut e, 0x11, 0x1B);
    e.run_frames(1);
    assert!(e.irq());
    assert_eq!(e.io_read(0x3C2, e.sys_dot).unwrap() & 0x80, 0x80);
    crtc(&mut e, 0x11, 0x0B);
    assert!(!e.irq());
    crtc(&mut e, 0x11, 0x3B);
    e.run_frames(1);
    assert!(!e.irq(), "disabled");
}

#[test]
fn a_saved_card_comes_back_the_same() {
    let mut ega = vga(0x13);
    ega.write(0xA0000 + 123, 45);
    ega.io_write(0x3C8, 9, 0);
    for v in [1, 2, 3] {
        ega.io_write(0x3C9, v, 0);
    }
    ega.run_frames(1);
    let state = ega.save();
    let mut other = Ega::new(Model::Vga, Monitor::Enhanced);
    assert!(other.load(&state));
    assert_eq!(other.read(0xA0000 + 123), Some(45));
    assert_eq!(other.dac[9], [1, 2, 3]);
    assert_eq!(other.crtc, ega.crtc);
    // From where the beam was: the next whole frame is the same.
    other.run_frames(2);
    ega.run_frames(2);
    assert_eq!(other.picture().2, ega.picture().2);
    let mut small = Ega::new(Model::Ega { kilobytes: 64 }, Monitor::Enhanced);
    assert!(!small.load(&state), "a 64K EGA can't take a VGA's state");
}

mod bios;
