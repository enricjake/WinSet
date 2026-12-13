//! Canonical text codec for typed registry values.
//!
//! The Manual tab, the preset wizard, and the History revert path all
//! exchange registry values as plain text. This module is the single
//! definition of that format so the three paths cannot drift apart:
//!
//! - `REG_SZ` / `REG_EXPAND_SZ`: raw text, preserved exactly.
//! - `REG_DWORD` / `REG_QWORD`: trimmed decimal digits.
//! - `REG_MULTI_SZ`: entries separated by `"; "`, surrounding
//!   whitespace trimmed, empty entries dropped.
//! - `REG_BINARY`: hex bytes, formatted lower-case, whitespace ignored
//!   on input. Invalid hex is an error; it is never silently
//!   reinterpreted as ASCII.

use crate::settings::{RegistryValue, RegistryValueType};
use crate::{CoreError, CoreResult};

/// The one `REG_MULTI_SZ` separator used when formatting and parsing.
pub const MULTI_SZ_SEPARATOR: &str = "; ";

/// Render a value as canonical text.
pub fn format_value(value: &RegistryValue) -> String {
    match value {
        RegistryValue::Sz(s) | RegistryValue::ExpandSz(s) => s.clone(),
        RegistryValue::DWord(n) => n.to_string(),
        RegistryValue::QWord(n) => n.to_string(),
        RegistryValue::Binary(bytes) => bytes.iter().map(|b| format!("{b:02x}")).collect(),
        RegistryValue::MultiSz(items) => items.join(MULTI_SZ_SEPARATOR),
    }
}

/// Render an optional value; `None` (value absent) stays `None` so
/// callers can distinguish "absent" from any literal text.
pub fn format_optional(value: &Option<RegistryValue>) -> Option<String> {
    value.as_ref().map(format_value)
}

/// Parse text back into a typed value, rejecting anything ambiguous.
pub fn parse_value_text(ty: RegistryValueType, text: &str) -> CoreResult<RegistryValue> {
    Ok(match ty {
        RegistryValueType::Sz => RegistryValue::Sz(text.to_string()),
        RegistryValueType::ExpandSz => RegistryValue::ExpandSz(text.to_string()),
        RegistryValueType::DWord => RegistryValue::DWord(parse_number(text, "REG_DWORD")?),
        RegistryValueType::QWord => RegistryValue::QWord(parse_number(text, "REG_QWORD")?),
        RegistryValueType::MultiSz => RegistryValue::MultiSz(split_multi_sz(text)),
        RegistryValueType::Binary => RegistryValue::Binary(parse_hex(text)?),
    })
}

fn parse_number<T>(text: &str, label: &str) -> CoreResult<T>
where
    T: std::str::FromStr,
{
    text.trim()
        .parse::<T>()
        .map_err(|_| CoreError::Parse(format!("not a valid {label}: {text:?}")))
}

fn split_multi_sz(text: &str) -> Vec<String> {
    text.split(';')
        .map(|entry| entry.trim().to_string())
        .filter(|entry| !entry.is_empty())
        .collect()
}

fn parse_hex(text: &str) -> CoreResult<Vec<u8>> {
    let hex: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if hex.is_empty() {
        return Ok(Vec::new());
    }
    if !hex.len().is_multiple_of(2) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(CoreError::Parse(format!(
            "not valid REG_BINARY hex (expected pairs of 0-9a-f): {text:?}"
        )));
    }
    let bytes = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair)
                .map_err(|e| CoreError::Parse(format!("not valid REG_BINARY hex: {e}")))?;
            u8::from_str_radix(pair, 16)
                .map_err(|_| CoreError::Parse(format!("not valid REG_BINARY hex byte: {pair:?}")))
        })
        .collect::<CoreResult<Vec<u8>>>()?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(ty: RegistryValueType, value: RegistryValue) {
        let text = format_value(&value);
        let parsed = parse_value_text(ty, &text).expect("formatted text must parse");
        assert_eq!(parsed, value, "round trip failed for {ty:?} ({text:?})");
    }

    #[test]
    fn every_type_round_trips_through_text() {
        round_trip(RegistryValueType::Sz, RegistryValue::Sz("hello".into()));
        round_trip(RegistryValueType::Sz, RegistryValue::Sz(String::new()));
        round_trip(
            RegistryValueType::ExpandSz,
            RegistryValue::ExpandSz("%USERPROFILE%\\Desktop".into()),
        );
        round_trip(RegistryValueType::DWord, RegistryValue::DWord(u32::MAX));
        round_trip(RegistryValueType::QWord, RegistryValue::QWord(u64::MAX));
        round_trip(
            RegistryValueType::MultiSz,
            RegistryValue::MultiSz(vec!["one".into(), "two words".into()]),
        );
        round_trip(
            RegistryValueType::Binary,
            RegistryValue::Binary(vec![0x00, 0x1f, 0xff]),
        );
        round_trip(RegistryValueType::Binary, RegistryValue::Binary(Vec::new()));
    }

    #[test]
    fn multi_sz_uses_one_separator_and_tolerates_old_rows() {
        assert_eq!(
            format_value(&RegistryValue::MultiSz(vec!["a".into(), "b".into()])),
            "a; b"
        );
        assert_eq!(
            parse_value_text(RegistryValueType::MultiSz, "a;b ;  c").unwrap(),
            RegistryValue::MultiSz(vec!["a".into(), "b".into(), "c".into()])
        );
        assert_eq!(
            parse_value_text(RegistryValueType::MultiSz, "").unwrap(),
            RegistryValue::MultiSz(Vec::new())
        );
    }

    #[test]
    fn binary_rejects_invalid_hex_instead_of_ascii_fallback() {
        for bad in ["abc", "zz", "0x12", "hello"] {
            assert!(
                parse_value_text(RegistryValueType::Binary, bad).is_err(),
                "{bad:?} must not parse as binary"
            );
        }
        assert_eq!(
            parse_value_text(RegistryValueType::Binary, " AB cd ").unwrap(),
            RegistryValue::Binary(vec![0xab, 0xcd])
        );
    }

    #[test]
    fn numbers_reject_out_of_range_and_garbage() {
        assert!(parse_value_text(RegistryValueType::DWord, "4294967296").is_err());
        assert!(parse_value_text(RegistryValueType::DWord, "-1").is_err());
        assert!(parse_value_text(RegistryValueType::QWord, "abc").is_err());
        assert_eq!(
            parse_value_text(RegistryValueType::DWord, " 42 ").unwrap(),
            RegistryValue::DWord(42)
        );
    }

    #[test]
    fn absent_values_are_not_text() {
        assert_eq!(format_optional(&None), None);
        assert_eq!(
            format_optional(&Some(RegistryValue::Sz("N/A".into()))),
            Some("N/A".to_string())
        );
    }
}
