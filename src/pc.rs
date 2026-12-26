//! Limoniter's own IBM PC and its relations: the 8088 and 8086, the board's chips, the video and sound cards, and
//! the machines made of them. The machine around the processor comes later in 0.26, so much here isn't used yet.
#![allow(dead_code)]

pub mod bus;
pub mod cpu;
pub mod cpu_view;
// The board and its first cards (pcboard26).
pub mod cga;
pub mod crtc;
pub mod dma;
pub mod dos_floppy;
pub mod mouse_driver;
pub mod fdc;
pub mod font;
pub mod hdc;
pub mod keyboard;
pub mod mda;
pub mod pic;
pub mod pit;
pub mod ppi;
pub mod speaker;
// The machine and the slots its cards go in (pcmachine26).
pub mod amstrad;
pub mod bios;
pub mod card;
pub mod loader;
pub mod machine;
// The sound cards (pcsound26).
pub mod adlib;
pub mod blaster;
pub mod mpu401;
pub mod opl;
pub mod sound_out;
pub mod tandy_sound;
// EGA, VGA, the PC1640's Paradise EGA, and the PCjr's and Tandy 1000's video (pcvideo26).
pub mod ega;
pub mod video_modes;
pub mod video_rom;
pub mod video_card;
pub mod pega;
pub mod jr;
