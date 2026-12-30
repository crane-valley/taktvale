/// A signed quantity in ordinary notation. Trailing zeros are significant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    negative: bool,
    whole: u64,
    fraction: u64,
    places: u8,
}

impl Decimal {
    /// Convert fixed-point units without floating-point rounding.
    pub const fn from_scaled(units: i64, places: u8) -> Option<Self> {
        if places > 18 {
            return None;
        }
        let scale = 10_u64.pow(places as u32);
        Some(Self {
            negative: units < 0,
            whole: units.unsigned_abs() / scale,
            fraction: units.unsigned_abs() % scale,
            places,
        })
    }

    fn parts(self) -> (bool, u64, u64, u8) {
        (self.negative, self.whole, self.fraction, self.places)
    }

    // CLDR 49 cardinals use the absolute value and visible fraction digits.
    fn category(self, tag: &str) -> &'static str {
        match self.parts() {
            (_, n, _, 0) => cardinal(tag, n),
            (_, 0 | 1, _, _) if matches!(tag, "fr" | "pt-BR") => "one",
            (_, 1, 0, _) if tag == "es-ES" => "one",
            _ => "other",
        }
    }

    /// Append ordinary digits with the same separator as a message's # marker.
    pub fn write_to(self, out: &mut String, tag: &str) {
        use std::fmt::Write;
        if self.negative {
            out.push('-');
        }
        write!(out, "{}", self.whole).unwrap();
        if self.places > 0 {
            out.push(decimal_separator(tag));
            write!(
                out,
                "{:0width$}",
                self.fraction,
                width = usize::from(self.places)
            )
            .unwrap();
        }
    }
}

/// Decimal point for a catalog tag. Unknown tags use the English fallback.
pub fn decimal_separator(tag: &str) -> char {
    if ["de", "fr", "es-ES", "pt-BR", "ru"]
        .iter()
        .any(|t| t.eq_ignore_ascii_case(tag))
    {
        ','
    } else {
        '.'
    }
}

impl std::str::FromStr for Decimal {
    type Err = &'static str;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let magnitude = input.strip_prefix('-').unwrap_or(input);
        let (whole, fraction) = match magnitude.split_once('.') {
            Some((whole, part))
                if (1..=18).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()) =>
            {
                (whole, part)
            }
            Some(_) => return Err("expected 1 to 18 digits after the decimal point"),
            None => (magnitude, ""),
        };
        if whole.is_empty()
            || (whole.len() > 1 && whole.starts_with('0'))
            || !whole.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(
                "expected decimal digits without leading zeros or grouping and an optional minus sign",
            );
        }
        Ok(Self {
            negative: input.starts_with('-'),
            whole: whole.parse().map_err(|_| "integer part exceeds u64")?,
            fraction: if fraction.is_empty() {
                0
            } else {
                fraction.parse().map_err(|_| "invalid fraction")?
            },
            places: fraction.len() as u8,
        })
    }
}
