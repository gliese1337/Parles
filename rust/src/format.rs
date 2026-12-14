//! printf-style format strings.
//!
//! A string literal is a format: text with directives in it,
//!
//! ```text
//! %[flags][width][.precision]conversion
//! ```
//!
//! | conversion | argument | result                                   |
//! |------------|----------|------------------------------------------|
//! | `d`, `i`   | num      | decimal                                  |
//! | `x`, `X`   | num      | hexadecimal (two's complement, 64 bits)  |
//! | `o`        | num      | octal (likewise)                         |
//! | `c`        | num      | the character with that code point       |
//! | `s`        | str      | the string                               |
//!
//! and `%%` for a percent sign.  The flags are `-` (pad on the right), `0`
//! (pad numbers with zeros), `+` and space (sign of a positive `d`), and `#`
//! (`0x`, `0X` or `0` before `x`, `X` or `o`).  The precision is the least
//! number of digits of a number or the greatest number of characters of a
//! string.  `*` is not supported.
//!
//! The compiler reads a format to find the type of the literal; the virtual
//! machine reads it to do the formatting.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conv {
    Dec,
    Hex,
    UpperHex,
    Oct,
    Char,
    Str,
}

/// The type of the argument a directive takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgType {
    Num,
    Str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub left: bool,
    pub zero: bool,
    pub plus: bool,
    pub space: bool,
    pub alt: bool,
    pub width: usize,
    pub precision: Option<usize>,
    pub conv: Conv,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Arg(Spec),
}

/// No field may be wider than this.
const MAX_WIDTH: usize = 9999;

impl Spec {
    pub fn arg(&self) -> ArgType {
        match self.conv {
            Conv::Str => ArgType::Str,
            _ => ArgType::Num,
        }
    }

    fn pad(&self, sign: &str, body: &str, zeros: bool) -> String {
        let len = sign.chars().count() + body.chars().count();
        let fill = self.width.saturating_sub(len);
        if self.left {
            format!("{}{}{}", sign, body, " ".repeat(fill))
        } else if zeros {
            format!("{}{}{}", sign, "0".repeat(fill), body)
        } else {
            format!("{}{}{}", " ".repeat(fill), sign, body)
        }
    }

    /// Formats a number.
    pub fn num(&self, n: i64) -> Result<String, String> {
        let (sign, mut digits) = match self.conv {
            Conv::Dec => {
                let sign = match () {
                    _ if n < 0 => "-",
                    _ if self.plus => "+",
                    _ if self.space => " ",
                    _ => "",
                };
                (sign, n.unsigned_abs().to_string())
            }
            Conv::Hex => (if self.alt && n != 0 { "0x" } else { "" }, format!("{:x}", n)),
            Conv::UpperHex => (if self.alt && n != 0 { "0X" } else { "" }, format!("{:X}", n)),
            Conv::Oct => (if self.alt { "0" } else { "" }, format!("{:o}", n)),
            Conv::Char => {
                let c = u32::try_from(n)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| format!("%c: {} is not a character", n))?;
                return Ok(self.pad("", &c.to_string(), false));
            }
            Conv::Str => return Err("%s: expected a string".to_string()),
        };
        if let Some(precision) = self.precision {
            if precision == 0 && n == 0 {
                digits.clear();
            }
            let missing = precision.saturating_sub(digits.len());
            digits.insert_str(0, &"0".repeat(missing));
        }
        if sign == "0" && digits.starts_with('0') {
            // the octal prefix is only added where there is no leading zero
            return Ok(self.pad("", &digits, self.zero && self.precision.is_none()));
        }
        Ok(self.pad(sign, &digits, self.zero && self.precision.is_none()))
    }

    /// Formats a string.
    pub fn text(&self, s: &str) -> String {
        match self.precision {
            Some(precision) => {
                let cut: String = s.chars().take(precision).collect();
                self.pad("", &cut, false)
            }
            None => self.pad("", s, false),
        }
    }
}

/// Reads a decimal number at `chars[*i]`, if there is one.
fn number(chars: &[char], i: &mut usize, what: &str) -> Result<Option<usize>, String> {
    let mut n: Option<usize> = None;
    while let Some(d) = chars.get(*i).and_then(|c| c.to_digit(10)) {
        *i += 1;
        let v = n.unwrap_or(0) * 10 + d as usize;
        if v > MAX_WIDTH {
            return Err(format!("Format {} too large (the limit is {})", what, MAX_WIDTH));
        }
        n = Some(v);
    }
    Ok(n)
}

/// Splits a format into text and directives.
pub fn parse(format: &str) -> Result<Vec<Piece>, String> {
    let chars: Vec<char> = format.chars().collect();
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c != '%' {
            text.push(c);
            continue;
        }
        if chars.get(i) == Some(&'%') {
            i += 1;
            text.push('%');
            continue;
        }
        let start = i - 1;
        let mut spec = Spec {
            left: false,
            zero: false,
            plus: false,
            space: false,
            alt: false,
            width: 0,
            precision: None,
            conv: Conv::Dec,
        };
        while let Some(&f) = chars.get(i) {
            match f {
                '-' => spec.left = true,
                '0' => spec.zero = true,
                '+' => spec.plus = true,
                ' ' => spec.space = true,
                '#' => spec.alt = true,
                _ => break,
            }
            i += 1;
        }
        spec.width = number(&chars, &mut i, "width")?.unwrap_or(0);
        if chars.get(i) == Some(&'.') {
            i += 1;
            spec.precision = Some(number(&chars, &mut i, "precision")?.unwrap_or(0));
        }
        let conv = chars.get(i).copied();
        i += 1;
        spec.conv = match conv {
            Some('d') | Some('i') => Conv::Dec,
            Some('x') => Conv::Hex,
            Some('X') => Conv::UpperHex,
            Some('o') => Conv::Oct,
            Some('c') => Conv::Char,
            Some('s') => Conv::Str,
            Some(_) => {
                let directive: String = chars[start..i].iter().collect();
                return Err(format!(
                    "Unknown format directive '{}' (the conversions are d i x X o c s; \
                     write %% for a percent sign)",
                    directive
                ));
            }
            None => {
                let directive: String = chars[start..].iter().collect();
                return Err(format!(
                    "Unfinished format directive '{}' at the end of a string \
                     (write %% for a percent sign)",
                    directive
                ));
            }
        };
        if !text.is_empty() {
            pieces.push(Piece::Text(std::mem::take(&mut text)));
        }
        pieces.push(Piece::Arg(spec));
    }
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    Ok(pieces)
}

/// The types of the arguments of a parsed format, first directive first.
pub fn args(pieces: &[Piece]) -> Vec<ArgType> {
    pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Arg(spec) => Some(spec.arg()),
            Piece::Text(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(format: &str) -> Spec {
        match &parse(format).unwrap()[..] {
            [Piece::Arg(spec)] => spec.clone(),
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn numbers_as_c_prints_them() {
        for (format, n, want) in [
            ("%d", 42, "42"),
            ("%d", -42, "-42"),
            ("%i", 7, "7"),
            ("%5d", 42, "   42"),
            ("%-5d", 42, "42   "),
            ("%05d", 42, "00042"),
            ("%05d", -42, "-0042"),
            ("%+d", 42, "+42"),
            ("% d", 42, " 42"),
            ("%.3d", 7, "007"),
            ("%5.3d", 7, "  007"),
            ("%05.3d", 7, "  007"),
            ("%.0d", 0, ""),
            ("%x", 255, "ff"),
            ("%X", 255, "FF"),
            ("%#x", 255, "0xff"),
            ("%#x", 0, "0"),
            ("%#06x", 255, "0x00ff"),
            ("%o", 8, "10"),
            ("%#o", 8, "010"),
            ("%#o", 0, "0"),
            ("%x", -1, "ffffffffffffffff"),
            ("%d", i64::MIN, "-9223372036854775808"),
            ("%c", 65, "A"),
            ("%3c", 65, "  A"),
            ("%c", 955, "\u{3bb}"),
        ] {
            assert_eq!(one(format).num(n).unwrap(), want, "{} of {}", format, n);
        }
        assert!(one("%c").num(-1).is_err());
        assert!(one("%c").num(0xD800).is_err());
    }

    #[test]
    fn strings_as_c_prints_them() {
        for (format, s, want) in [
            ("%s", "abc", "abc"),
            ("%5s", "abc", "  abc"),
            ("%-5s", "abc", "abc  "),
            ("%.2s", "abc", "ab"),
            ("%5.1s", "abc", "    a"),
            ("%2s", "abc", "abc"),
            ("%3s", "\u{3bb}", "  \u{3bb}"),
        ] {
            assert_eq!(one(format).text(s), want, "{} of {}", format, s);
        }
    }

    #[test]
    fn pieces() {
        assert_eq!(parse("plain").unwrap(), vec![Piece::Text("plain".to_string())]);
        assert_eq!(parse("100%%").unwrap(), vec![Piece::Text("100%".to_string())]);
        assert_eq!(parse("").unwrap(), vec![]);
        let p = parse("%s is %d%%").unwrap();
        assert_eq!(args(&p), vec![ArgType::Str, ArgType::Num]);
        assert_eq!(p.len(), 4);
        for bad in ["%", "50% but", "%q", "%*d", "%5", "%99999d", "%.99999s"] {
            assert!(parse(bad).is_err(), "{}", bad);
        }
    }
}
