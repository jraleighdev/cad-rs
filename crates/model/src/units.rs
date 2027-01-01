//! The unit vocabulary: per-part default unit, suffix-aware value
//! parsing, and display formatting. Storage is millimeters everywhere;
//! only entry and display scale.

use serde::{Deserialize, Serialize};

/// A length unit a part can default to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Mm,
    In,
}

pub const IN_TO_MM: f64 = 25.4;

impl Unit {
    /// The lowercase suffix shown after every label and accepted on entry.
    pub fn suffix(&self) -> &'static str {
        match self {
            Unit::Mm => "mm",
            Unit::In => "in",
        }
    }
}

/// A parsed value: a length in mm, or a unitless count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measure {
    Length(f64),
    Unitless(f64),
}

/// Parse a typed value against the part's default unit. A bare number
/// means the default; an explicit suffix (`mm`, `cm`, `in`, `ul`)
/// overrides it. Case- and whitespace-tolerant; refuses non-finite
/// values and unknown suffixes, naming the input.
pub fn parse_measure(text: &str, default: Unit) -> Result<Measure, String> {
    let text = text.trim();
    let err = |what: &str| format!("can't read value '{what}'");
    // Split the numeric prefix from the suffix.
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(text.len());
    let (num, suffix) = text.split_at(split);
    let num: f64 = num.trim().parse().map_err(|_| err(text))?;
    if !num.is_finite() {
        return Err(err(text));
    }
    match suffix.trim().to_ascii_lowercase().as_str() {
        "" => Ok(match default {
            Unit::Mm => Measure::Length(num),
            Unit::In => Measure::Length(num * IN_TO_MM),
        }),
        "mm" => Ok(Measure::Length(num)),
        "cm" => Ok(Measure::Length(num * 10.0)),
        "in" => Ok(Measure::Length(num * IN_TO_MM)),
        "ul" => Ok(Measure::Unitless(num)),
        _ => Err(err(text)),
    }
}

/// Format an mm value for display in `unit` ("{:.1}" scaled).
pub fn format_value(mm: f64, unit: Unit) -> String {
    match unit {
        Unit::Mm => format!("{mm:.1}"),
        Unit::In => format!("{:.1}", mm / IN_TO_MM),
    }
}
