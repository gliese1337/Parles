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
//! | `d`, `i`   | i64      | decimal                                  |
//! | `x`, `X`   | i64      | hexadecimal (two's complement, 64 bits)  |
//! | `o`        | i64      | octal (likewise)                         |
//! | `c`        | i64      | the character with that code point       |
//! | `s`        | str      | the string                               |
//! | `f`        | f64      | decimal, with a fraction                 |
//! | `e`        | f64      | decimal, with a fraction and an exponent |
//! | `g`        | f64      | whichever of the two is shorter          |
//!
//! (For `i64` read any integer type, and for `f64` either type of number
//! with a fraction.)
//!
//! and `%%` for a percent sign.  The flags are `-` (pad on the right), `0`
//! (pad numbers with zeros), `+` and space (sign of a positive `d`), and `#`
//! (`0x`, `0X` or `0` before `x`, `X` or `o`; a dot in `f`, `e` and `g`
//! even with no digits after it, and the zeros that `g` leaves out).  The
//! precision is the least number of digits of an integer, the greatest
//! number of characters of a string, the number of digits after the dot of
//! `f` and `e` (6 if it is not written), and the number of digits that
//! count of `g` (6 likewise).  `*` is not supported.
//!
//! `f`, `e` and `g` write what C's `printf` writes: the digits are those of
//! the number itself, rounded to the nearest at the last one (so `%.17g`
//! writes an `f64`, and `%.9g` an `f32`, so that it can be read back),
//! `inf` and `nan` for what is no number.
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
    Fixed,
    Exp,
    General,
}

/// The type of the argument a directive takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgType {
    /// an integer
    Num,
    /// a number with a fraction
    Float,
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
            Conv::Fixed | Conv::Exp | Conv::General => ArgType::Float,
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

    /// Formats an integer.
    pub fn num(&self, n: i64) -> Result<String, String> {
        self.whole(n as i128)
    }

    /// Formats a `u64`.
    pub fn nat(&self, n: u64) -> Result<String, String> {
        self.whole(n as i128)
    }

    /// Formats a number with a fraction.
    pub fn float(&self, x: f64) -> String {
        let sign = match () {
            // (what is no number has no sign of its own)
            _ if x.is_sign_negative() && !x.is_nan() => "-",
            _ if self.plus => "+",
            _ if self.space => " ",
            _ => "",
        };
        if !x.is_finite() {
            return self.pad(sign, if x.is_nan() { "nan" } else { "inf" }, false);
        }
        let x = x.abs();
        let precision = self.precision.unwrap_or(6);
        let mut body = match self.conv {
            Conv::Fixed => format!("{:.*}", precision, x),
            Conv::Exp => exponent(x, precision).0,
            _ => {
                // as many digits that count as the precision says: with an
                // exponent if that is less than -4 or not less than their
                // number, and without the zeros at the end
                let count = precision.max(1);
                let (with, power) = exponent(x, count - 1);
                let mut body = if power < -4 || power >= count as i64 {
                    with
                } else {
                    format!("{:.*}", (count as i64 - 1 - power) as usize, x)
                };
                if !self.alt && body.contains('.') {
                    let (digits, rest) = match body.find('e') {
                        Some(at) => body.split_at(at),
                        None => (body.as_str(), ""),
                    };
                    body = format!("{}{}", digits.trim_end_matches('0').trim_end_matches('.'), rest);
                }
                body
            }
        };
        if self.alt && !body.contains('.') {
            // (a dot even where no digit follows it)
            let at = body.find('e').unwrap_or(body.len());
            body.insert(at, '.');
        }
        self.pad(sign, &body, self.zero)
    }

    /// Formats an integer of 64 bits, with or without a sign.
    fn whole(&self, n: i128) -> Result<String, String> {
        let bits = n as u64;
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
            Conv::Hex => (if self.alt && n != 0 { "0x" } else { "" }, format!("{:x}", bits)),
            Conv::UpperHex => (if self.alt && n != 0 { "0X" } else { "" }, format!("{:X}", bits)),
            Conv::Oct => (if self.alt { "0" } else { "" }, format!("{:o}", bits)),
            Conv::Char => {
                let c = u32::try_from(n)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| format!("%c: {} is not a character", n))?;
                return Ok(self.pad("", &c.to_string(), false));
            }
            Conv::Str => return Err("%s: expected a string".to_string()),
            Conv::Fixed | Conv::Exp | Conv::General => {
                return Err("expected a number with a fraction to format".to_string())
            }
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

/// A number that is not negative with one digit before the dot,
/// `precision` digits after it and an exponent of at least two digits, as
/// `%e` writes it; and the exponent.
fn exponent(x: f64, precision: usize) -> (String, i64) {
    let text = format!("{:.*e}", precision, x);
    let (digits, power) = text.split_once('e').expect("an exponent");
    let power: i64 = power.parse().expect("a number");
    (format!("{}e{}{:02}", digits, if power < 0 { '-' } else { '+' }, power.abs()), power)
}

/// A number with a fraction as `%g` writes it: what is said of one when
/// the program is stopped.
pub fn general(x: f64) -> String {
    match &parse("%g").expect("a format")[..] {
        [Piece::Arg(spec)] => spec.float(x),
        _ => unreachable!("one directive"),
    }
}

/// A number with a fraction as `%.Ng` writes it, with so many digits that
/// count.
pub fn precise(x: f64, digits: usize) -> String {
    match &parse(&format!("%.{}g", digits)).expect("a format")[..] {
        [Piece::Arg(spec)] => spec.float(x),
        _ => unreachable!("one directive"),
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
            Some('f') => Conv::Fixed,
            Some('e') => Conv::Exp,
            Some('g') => Conv::General,
            Some(_) => {
                let directive: String = chars[start..i].iter().collect();
                return Err(format!(
                    "Unknown format directive '{}' (the conversions are d i x X o c s f e g; \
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
    fn numbers_with_a_fraction_as_c_prints_them() {
        let nan = f64::NAN;
        let inf = f64::INFINITY;
        for (format, x, want) in [
            ("%f", 1.5, "1.500000"),
            ("%.2f", 2.675, "2.67"),
            ("%.0f", 0.5, "0"),
            ("%.0f", 1.5, "2"),
            ("%.0f", 2.5, "2"),
            ("%#.0f", 2.0, "2."),
            ("%8.3f", -3.14159, "  -3.142"),
            ("%-8.3f", 3.14159, "3.142   "),
            ("%08.3f", -3.14159, "-003.142"),
            ("%+.1f", 2.0, "+2.0"),
            ("% .1f", 2.0, " 2.0"),
            ("%.3f", 1e22, "10000000000000000000000.000"),
            ("%.20f", 0.1, "0.10000000000000000555"),
            ("%f", -0.0, "-0.000000"),
            ("%e", 1234.5678, "1.234568e+03"),
            ("%.0e", 5e-324, "5e-324"),
            ("%#.0e", 5.0, "5.e+00"),
            ("%.2e", 9.995, "9.99e+00"),
            ("%.2e", 9.996, "1.00e+01"),
            ("%e", 0.0, "0.000000e+00"),
            ("%.3e", 1e100, "1.000e+100"),
            ("%g", 100000.0, "100000"),
            ("%g", 1000000.0, "1e+06"),
            ("%g", 0.0001, "0.0001"),
            ("%g", 0.00001, "1e-05"),
            ("%g", 0.1, "0.1"),
            ("%g", 0.0, "0"),
            ("%#g", 1.5, "1.50000"),
            ("%.3g", 1234.5, "1.23e+03"),
            ("%.0g", 2.5, "2"),
            ("%.17g", 0.1, "0.10000000000000001"),
            ("%.9g", 0.1f32 as f64, "0.100000001"),
            ("%10g", 1.5, "       1.5"),
            ("%g", inf, "inf"),
            ("%f", -inf, "-inf"),
            ("%+g", inf, "+inf"),
            ("%06g", inf, "   inf"),
            ("%e", nan, "nan"),
            ("%e", -nan, "nan"),
            ("%+5g", nan, " +nan"),
        ] {
            assert_eq!(one(format).float(x), want, "{} of {}", format, x);
        }
        assert_eq!(general(1e300), "1e+300");
        assert_eq!(precise(1.0 / 3.0, 3), "0.333");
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
        assert_eq!(args(&parse("%5.2f%e%g").unwrap()), vec![ArgType::Float; 3]);
        assert_eq!(p.len(), 4);
        for bad in ["%", "50% but", "%q", "%*d", "%5", "%99999d", "%.99999s"] {
            assert!(parse(bad).is_err(), "{}", bad);
        }
    }
}
