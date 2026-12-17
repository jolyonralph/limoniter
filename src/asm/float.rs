//! BeebAsm's expressions with real numbers in them: SIN, COS, TAN, ASN, ACS, ATN, SQR, ABS, INT, SGN, RAD, DEG, LN,
//! LOG, EXP and PI, as BBC BASIC has them. The assembler's own expressions are whole numbers, so a BeebAsm
//! expression that uses one of these is worked out here in floating point, and the whole number it makes is what's
//! used (BeebAsm cuts a value to a whole number the same way when it's put in a byte).

use super::expr::Scope;

const FUNCTIONS: [&str; 14] = ["sin", "cos", "tan", "asn", "acs", "atn", "sqr", "abs", "int", "sgn", "rad", "deg", "ln", "log"];

/// Whether an expression has a word only the real-number evaluator knows: one of the functions followed by a
/// bracket, or PI, or EXP.
pub fn wanted(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for word in FUNCTIONS.iter().chain(["exp", "pi"].iter()) {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let start = from + at;
            let end = start + word.len();
            let before = start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_' || bytes[start - 1] == b'.');
            let after = bytes.get(end).is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_'));
            let bracket = lower[end..].trim_start().starts_with('(');
            if before && after && (bracket || *word == "pi") {
                return true;
            }
            from = end;
        }
    }
    false
}

/// An expression's value, as a whole number cut towards zero; None while a label in it isn't known yet.
pub fn eval(text: &str, scope: &dyn Scope) -> Result<Option<i64>, String> {
    let mut parser = Parser { chars: text.chars().collect(), at: 0, scope, unknown: false };
    let value = parser.or()?;
    parser.space();
    if parser.at != parser.chars.len() {
        return Err(crate::i18n::tf!("\"{}\" wasn't understood", parser.chars[parser.at..].iter().collect::<String>().trim()));
    }
    Ok((!parser.unknown).then_some(value as i64))
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    scope: &'a dyn Scope,
    unknown: bool,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn operator(&mut self, ops: &[&str]) -> Option<String> {
        self.space();
        let rest: String = self.chars[self.at..].iter().take(3).collect();
        let lower = rest.to_ascii_lowercase();
        for op in ops {
            if let Some(after) = lower.strip_prefix(op) {
                // A word operator is a whole word.
                if op.chars().all(|c| c.is_ascii_alphabetic()) && after.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    continue;
                }
                self.at += op.len();
                return Some((*op).to_string());
            }
        }
        None
    }

    fn or(&mut self) -> Result<f64, String> {
        let mut value = self.and()?;
        while let Some(op) = self.operator(&["or", "eor"]) {
            let other = self.and()?;
            value = if op == "or" { (value as i64 | other as i64) as f64 } else { (value as i64 ^ other as i64) as f64 };
        }
        Ok(value)
    }

    fn and(&mut self) -> Result<f64, String> {
        let mut value = self.compare()?;
        while self.operator(&["and"]).is_some() {
            let other = self.compare()?;
            value = (value as i64 & other as i64) as f64;
        }
        Ok(value)
    }

    fn compare(&mut self) -> Result<f64, String> {
        let mut value = self.shift()?;
        while let Some(op) = self.operator(&["<=", ">=", "<>", "==", "=", "<", ">"]) {
            // << and >> are shifts, not comparisons.
            let other = self.shift()?;
            value = f64::from(u8::from(match op.as_str() {
                "<=" => value <= other,
                ">=" => value >= other,
                "<>" => value != other,
                "<" => value < other,
                ">" => value > other,
                _ => value == other,
            }));
        }
        Ok(value)
    }

    fn shift(&mut self) -> Result<f64, String> {
        let mut value = self.sum()?;
        while let Some(op) = self.operator(&["<<", ">>"]) {
            let other = self.sum()? as i64;
            value = if op == "<<" { ((value as i64).wrapping_shl(other as u32)) as f64 } else { ((value as i64).wrapping_shr(other as u32)) as f64 };
        }
        Ok(value)
    }

    fn sum(&mut self) -> Result<f64, String> {
        let mut value = self.product()?;
        while let Some(op) = self.operator(&["+", "-"]) {
            let other = self.product()?;
            value = if op == "+" { value + other } else { value - other };
        }
        Ok(value)
    }

    fn product(&mut self) -> Result<f64, String> {
        let mut value = self.power()?;
        while let Some(op) = self.operator(&["*", "/", "div", "mod"]) {
            let other = self.power()?;
            if op != "*" && other == 0.0 {
                return Err(crate::i18n::tr("division by zero").into());
            }
            value = match op.as_str() {
                "*" => value * other,
                "/" => value / other,
                "div" => (value / other).trunc(),
                _ => value % other,
            };
        }
        Ok(value)
    }

    fn power(&mut self) -> Result<f64, String> {
        let mut value = self.unary()?;
        while self.operator(&["^"]).is_some() {
            let other = self.unary()?;
            value = value.powf(other);
        }
        Ok(value)
    }

    fn unary(&mut self) -> Result<f64, String> {
        self.space();
        match self.peek() {
            Some('-') => {
                self.at += 1;
                Ok(-self.unary()?)
            }
            Some('+') => {
                self.at += 1;
                self.unary()
            }
            _ => self.primary(),
        }
    }

    fn primary(&mut self) -> Result<f64, String> {
        self.space();
        let Some(c) = self.peek() else {
            return Err(crate::i18n::tr("a value is missing").into());
        };
        if c == '(' {
            self.at += 1;
            let value = self.or()?;
            self.space();
            if self.peek() != Some(')') {
                return Err(crate::i18n::tr("a \")\" is missing").into());
            }
            self.at += 1;
            return Ok(value);
        }
        // Numbers: &FF, $FF, %101, 0xFF, 12 and 1.5.
        if matches!(c, '&' | '$' | '%') || c.is_ascii_digit() || (c == '.' && self.chars.get(self.at + 1).is_some_and(char::is_ascii_digit)) {
            return self.number();
        }
        if c == '\'' && self.chars.get(self.at + 2) == Some(&'\'') {
            let value = self.chars[self.at + 1] as u32;
            self.at += 3;
            return Ok(f64::from(value));
        }
        if c.is_ascii_alphabetic() || c == '_' || c == '.' {
            let start = self.at;
            while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
                self.at += 1;
            }
            let name: String = self.chars[start..self.at].iter().collect();
            let lower = name.to_ascii_lowercase();
            if lower == "pi" {
                return Ok(std::f64::consts::PI);
            }
            if lower == "not" {
                let value = self.unary()?;
                return Ok(!(value as i64) as f64);
            }
            if lower == "lo" || lower == "hi" || FUNCTIONS.contains(&lower.as_str()) || lower == "exp" {
                self.space();
                let value = self.primary()?;
                return Ok(match lower.as_str() {
                    "lo" => (value as i64 & 0xFF) as f64,
                    "hi" => ((value as i64 >> 8) & 0xFF) as f64,
                    "sin" => value.sin(),
                    "cos" => value.cos(),
                    "tan" => value.tan(),
                    "asn" => value.asin(),
                    "acs" => value.acos(),
                    "atn" => value.atan(),
                    "sqr" => value.sqrt(),
                    "abs" => value.abs(),
                    "int" => value.floor(),
                    "sgn" => value.signum() * f64::from(u8::from(value != 0.0)),
                    "rad" => value.to_radians(),
                    "deg" => value.to_degrees(),
                    "ln" => value.ln(),
                    "log" => value.log10(),
                    _ => value.exp(),
                });
            }
            let full = self.scope.full_name(&name);
            self.scope.used(&name, &full);
            return Ok(match self.scope.value(&full) {
                Some(value) => value as f64,
                None => {
                    self.unknown = true;
                    0.0
                }
            });
        }
        Err(crate::i18n::tf!("\"{}\" wasn't understood", self.chars[self.at..].iter().collect::<String>().trim()))
    }

    fn number(&mut self) -> Result<f64, String> {
        let start = self.at;
        let (radix, skip) = match (self.peek(), self.chars.get(self.at + 1)) {
            (Some('&' | '$'), _) => (16, 1),
            (Some('%'), _) => (2, 1),
            (Some('0'), Some('x' | 'X')) => (16, 2),
            _ => (10, 0),
        };
        self.at += skip;
        let digits_start = self.at;
        while self.peek().is_some_and(|c| c.is_digit(radix) || (radix == 10 && c == '.')) {
            self.at += 1;
        }
        let text: String = self.chars[digits_start..self.at].iter().collect();
        if radix == 10 {
            return text.parse().map_err(|_| crate::i18n::tf!("\"{}\" isn't a number", self.chars[start..self.at].iter().collect::<String>()));
        }
        i64::from_str_radix(&text, radix).map(|v| v as f64).map_err(|_| crate::i18n::tr("a number is missing its digits").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Labels;
    impl Scope for Labels {
        fn value(&self, name: &str) -> Option<i64> {
            match name {
                "i" => Some(64),
                "count" => Some(7),
                _ => None,
            }
        }
        fn here(&self) -> i64 {
            0x2000
        }
        fn full_name(&self, name: &str) -> String {
            name.to_string()
        }
    }

    fn value(text: &str) -> Option<i64> {
        eval(text, &Labels).unwrap()
    }

    #[test]
    fn real_number_functions_make_whole_numbers_as_beebasm_does() {
        assert_eq!(value("127 + 127 * SIN(i * PI / 128)"), Some(254));
        assert_eq!(value("INT(SQR(50))"), Some(7));
        assert_eq!(value("COS(0) * 10"), Some(10));
        assert_eq!(value("DEG(PI)"), Some(180));
        assert_eq!(value("ABS(-3) + SGN(-9) + count"), Some(9));
        assert_eq!(value("LN(1) + LOG(100) + EXP(0)"), Some(3));
        assert_eq!(value("&FF AND 7 + 1"), Some(8), "AND is looser than +");
        assert_eq!(value("1 << 4 OR 1"), Some(17));
        assert_eq!(value("17 DIV 5 + 17 MOD 5"), Some(5));
        assert_eq!(value("2 ^ 3"), Some(8));
        assert_eq!(value("HI(&1234) * 256 + LO(&1234)"), Some(0x1234));
        assert_eq!(value("unknown + SIN(0)"), None, "a label not known yet");
    }

    #[test]
    fn only_the_expressions_that_need_it_are_taken() {
        assert!(wanted("127 * SIN(i * PI / 128)"));
        assert!(wanted("pi"));
        assert!(!wanted("sin_table + 1"));
        assert!(!wanted("lines + spin"));
        assert!(!wanted("a.pi + 1"));
    }
}
