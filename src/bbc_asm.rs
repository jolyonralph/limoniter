//! BBC BASIC's inline assembler: the lines between `[` and `]` in a BBC BASIC program, checked the way Limoniter's
//! own assembler checks 6502 source (an instruction that isn't one, an operand written in a way the instruction
//! doesn't take), with the problem marked at its line. BASIC's own expressions in the operands (variables,
//! functions, `P%`, `FNaddress`) aren't worked out: they're taken for values.
//!
//! What the assembler takes, as BBC BASIC II and IV have it: `.label` (a BASIC variable's name, so it may end in %),
//! `\` and `;` comments, `:` between statements, `OPT` and its flags, EQUB, EQUW, EQUD and EQUS, and the
//! instructions. BBC BASIC V's assembler, on the Archimedes, is the ARM's: a program with any instruction only the ARM
//! has is left unchecked. A line in an assembler part that starts with anything else is a mistake.

use crate::asm::m6502::{self, Form};

/// What was found in a program: the problems with the line each is on (from 0), and how many lines were
/// assembler.
pub fn check<S: AsRef<str>>(lines: &[S]) -> Vec<(usize, String)> {
    let mut problems = Vec::new();
    let mut arm = false;
    let mut assembling = false;
    for (n, line) in lines.iter().enumerate() {
        let mut text = line.as_ref();
        // A BASIC line number leads a line, and isn't part of what's assembled.
        let trimmed = text.trim_start();
        let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
        text = &trimmed[digits..];
        let mut rest = text;
        loop {
            if assembling {
                let (part, after) = split_at_bracket(rest, ']');
                for statement in statements(part) {
                    arm |= is_arm(&statement);
                    if let Some(problem) = statement_problem(&statement) {
                        problems.push((n, problem));
                    }
                }
                match after {
                    Some(after) => {
                        assembling = false;
                        rest = after;
                    }
                    None => break,
                }
            } else {
                let (_, after) = split_at_bracket(rest, '[');
                match after {
                    Some(after) => {
                        assembling = true;
                        rest = after;
                    }
                    None => break,
                }
            }
        }
    }
    if arm { Vec::new() } else { problems }
}

/// Whether an assembler statement is an instruction the ARM has and the 6502 doesn't: MOV, LDR, SWI...
fn is_arm(statement: &str) -> bool {
    use crate::asm::Isa;
    let mut words = statement.split_whitespace().skip_while(|word| word.starts_with('.'));
    words.next().is_some_and(|word| crate::asm::arm::Arm.is_instruction(word) && m6502::takes(&word.to_ascii_lowercase(), Form::Implied).is_none())
}

/// A line split at the first of a bracket outside a string (and, in BASIC, a REM or a comment): what's before it,
/// and what's after it if it was found.
fn split_at_bracket(text: &str, bracket: char) -> (&str, Option<&str>) {
    let mut quote = false;
    // The ARM's addresses have brackets of their own: LDR R0,[R1],#4.
    let mut inside = 0;
    let upper = text.to_ascii_uppercase();
    for (i, c) in text.char_indices() {
        match c {
            '"' => quote = !quote,
            _ if quote => {}
            // A comment in the assembler, or BASIC's REM, runs to the end of the line.
            '\\' | ';' if bracket == ']' => return (text, None),
            '[' if bracket == ']' => inside += 1,
            ']' if inside > 0 => inside -= 1,
            c if c == bracket => return (&text[..i], Some(&text[i + c.len_utf8()..])),
            'R' | 'r' if bracket == '[' && upper[i..].starts_with("REM") && !text[..i].ends_with(|p: char| p.is_ascii_alphanumeric() || p == '_') => return (text, None),
            _ => {}
        }
    }
    (text, None)
}

/// The statements of some assembler text: separated by colons outside quotes.
fn statements(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote = false;
    for c in text.chars() {
        match c {
            '"' => {
                quote = !quote;
                current.push(c);
            }
            ':' if !quote => out.push(std::mem::take(&mut current)),
            '\\' | ';' if !quote => break,
            _ => current.push(c),
        }
    }
    out.push(current);
    out.into_iter().filter(|s| !s.trim().is_empty()).collect()
}

/// What's wrong with an assembler statement, if anything.
fn statement_problem(statement: &str) -> Option<String> {
    let mut text = statement.trim();
    // Labels in front: .name, .name%
    while let Some(rest) = text.strip_prefix('.') {
        let name_end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '%' || c == '$')).unwrap_or(rest.len());
        if name_end == 0 {
            return Some(crate::i18n::tr("A . label needs a name").to_string());
        }
        text = rest[name_end..].trim_start();
    }
    if text.is_empty() {
        return None;
    }
    let word_end = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (word, operand) = (&text[..word_end], text[word_end..].trim());
    let lower = word.to_ascii_lowercase();
    if matches!(lower.as_str(), "opt" | "equb" | "equw" | "equd" | "equs") {
        if operand.is_empty() {
            return Some(crate::i18n::tf!("{} needs a value", word.to_ascii_uppercase()));
        }
        return None;
    }
    let Some(form) = form_of(operand) else {
        return Some(crate::i18n::tf!("The operand \"{operand}\" isn't written in any way an instruction takes"));
    };
    match m6502::takes(&lower, form) {
        None => Some(crate::i18n::tf!("{} isn't a 6502 instruction", word.to_ascii_uppercase())),
        Some(false) => Some(crate::i18n::tf!("{} doesn't take {}", word.to_ascii_uppercase(), form_name(form))),
        Some(true) => None,
    }
}

/// How an operand is written: nothing or A, #value, value, value,X, value,Y, (value), (value,X) or (value),Y.
fn form_of(operand: &str) -> Option<Form> {
    let operand = operand.trim();
    if operand.is_empty() || operand.eq_ignore_ascii_case("a") {
        return Some(Form::Implied);
    }
    if operand.starts_with('#') {
        return (operand.len() > 1 && split_last_comma(operand).1.is_none()).then_some(Form::Immediate);
    }
    if operand.starts_with('(') {
        // The close bracket that matches the first.
        let mut depth = 0;
        let mut quote = false;
        let mut close = None;
        for (i, c) in operand.char_indices() {
            match c {
                '"' => quote = !quote,
                '(' if !quote => depth += 1,
                ')' if !quote => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close?;
        let (inside, after) = (&operand[1..close], operand[close + 1..].trim());
        if after.is_empty() {
            // (value,X) has its X inside.
            let (_, last) = split_last_comma(inside);
            return Some(if last.is_some_and(|l| l.eq_ignore_ascii_case("x")) { Form::IndirectX } else { Form::Indirect });
        }
        let index = after.strip_prefix(',')?.trim();
        return index.eq_ignore_ascii_case("y").then_some(Form::IndirectY);
    }
    let (value, index) = split_last_comma(operand);
    match index {
        None => (!value.trim().is_empty()).then_some(Form::Address),
        Some(i) if i.eq_ignore_ascii_case("x") => Some(Form::AddressX),
        Some(i) if i.eq_ignore_ascii_case("y") => Some(Form::AddressY),
        Some(_) => None,
    }
}

/// An operand split at its last comma outside brackets and quotes: the value, and what follows the comma.
fn split_last_comma(text: &str) -> (&str, Option<&str>) {
    let mut depth = 0;
    let mut quote = false;
    let mut last = None;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quote = !quote,
            '(' if !quote => depth += 1,
            ')' if !quote => depth -= 1,
            ',' if !quote && depth == 0 => last = Some(i),
            _ => {}
        }
    }
    match last {
        Some(i) => (&text[..i], Some(text[i + 1..].trim())),
        None => (text, None),
    }
}

fn form_name(form: Form) -> String {
    match form {
        Form::Implied => crate::i18n::tr("no operand").to_string(),
        Form::Immediate => crate::i18n::tr("an immediate value (#value)").to_string(),
        Form::Address => crate::i18n::tr("an address (value)").to_string(),
        Form::AddressX => crate::i18n::tr("an address indexed by X (value,X)").to_string(),
        Form::AddressY => crate::i18n::tr("an address indexed by Y (value,Y)").to_string(),
        Form::Indirect => crate::i18n::tr("an indirect address ((value))").to_string(),
        Form::IndirectX => crate::i18n::tr("an indirect address indexed by X ((value,X))").to_string(),
        Form::IndirectY => crate::i18n::tr("an indirect address indexed by Y ((value),Y)").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_with_two_passes_has_no_problems_until_a_line_is_wrong() {
        let program = [
            "10 oswrch=&FFEE",
            "20 DIM code% 100",
            "30 FOR pass=0 TO 3 STEP 3",
            "40 P%=code%",
            "50 [OPT pass",
            "60 .start LDA #65 : JSR oswrch \\ print an A",
            "70 LDX #0",
            "80 .loop LDA text,X : BEQ done : JSR oswrch : INX : BNE loop",
            "90 .done RTS",
            "100 .text EQUS \"Hello\" : EQUB 13 : EQUW start : EQUD &12345678",
            "110 ]",
            "120 NEXT",
            "130 CALL start",
        ];
        assert_eq!(check(&program), vec![]);
        let mut wrong = program.to_vec();
        wrong[6] = "70 LDQ #0";
        wrong[7] = "80 .loop LDA #text,X : STA (&70),X";
        let found = check(&wrong);
        assert_eq!(found.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [6, 7, 7], "{found:?}");
        assert!(found[0].1.contains("LDQ isn't a 6502 instruction"), "{found:?}");
        assert!(found[1].1.contains("isn't written in any way"), "{found:?}");
        assert!(found[2].1.contains("isn't written in any way"), "{found:?}");
    }

    #[test]
    fn only_what_is_between_the_brackets_is_assembled() {
        // The words outside are BASIC's, a string with a bracket in it and a REM don't open one.
        let program = ["10 PRINT \"[ LDQ ]\"", "20 REM [ nonsense", "30 FOR I=1 TO 3: PRINT I: NEXT", "40 [ NOP : ] : PRINT 1", "50 [", "60 ASL A : ASL : ROL &70,X", "70 JMP (&FFFC) : JMP (vec%)", "80 LDA (&70),Y : LDA (&70,X)", "90 ]"];
        assert_eq!(check(&program), vec![]);
        // A line from the start of the assembler part, in a line that holds a bracket both ways.
        assert_eq!(check(&["10 [ FOO : ]"]).len(), 1);
    }

    #[test]
    fn modes_instructions_do_not_have_are_found() {
        let found = check(&["10 [", "20 STA #1", "30 JSR (&70)", "40 BNE loop,X", "50 LDA &70,Y : STX &70,Y : STY &70,Y", "60 INC A", "70 OPT", "80 ]"]);
        let lines: Vec<usize> = found.iter().map(|(l, _)| *l).collect();
        assert_eq!(lines, [1, 2, 3, 4, 6], "{found:?}");
        assert!(found[3].1.contains("STY"), "{found:?}");
    }
}
