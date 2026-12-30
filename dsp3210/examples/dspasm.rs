//! `dspasm SOURCE ORIGIN OUTPUT` assembles a DSP3210 program, and `dspasm -d PROGRAM ORIGIN` takes one apart.

use limoniter_dsp3210::{asm, disasm};
use std::path::Path;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let number = |text: &str| u32::from_str_radix(text.trim_start_matches("0x").trim_start_matches('$'), 16).expect("an address in hex");
    match &arguments[..] {
        [d, program, origin] if d == "-d" => print!("{}", disasm::program(&std::fs::read(program).expect("the program"), number(origin))),
        [source, origin, output] => {
            let text = std::fs::read_to_string(source).expect("the source");
            let listing = asm::assemble_files(Path::new(source), &text, number(origin), &|path| std::fs::read(path).map_err(|e| e.to_string()));
            for (faults, what) in [(&listing.warnings, "warning: "), (&listing.problems, "")] {
                for fault in faults {
                    eprintln!("{}:{}: {what}{}", listing.files[fault.file].display(), fault.line + 1, fault.message);
                }
            }
            if !listing.problems.is_empty() {
                std::process::exit(1);
            }
            std::fs::write(output, &listing.bytes).expect("the output");
        }
        _ => {
            eprintln!("dspasm SOURCE ORIGIN OUTPUT\ndspasm -d PROGRAM ORIGIN");
            std::process::exit(2);
        }
    }
}
