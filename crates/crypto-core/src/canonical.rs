use std::fmt::Write as _;

use serde_json::{Number, Value};

use crate::error::CryptoCoreError;

const MAX_SAFE_INT: i64 = (1_i64 << 53) - 1;

/// Serializes any JSON value into exact RFC 8785 (JCS) canonical UTF-8 text.
///
/// Key ordering uses UTF-16 code units as required by RFC 8785 Section 3.2.3.
/// Object keys and strings are escaped per RFC 8785 Section 3.2.2.2, and numbers
/// follow ECMAScript Number::toString formatting per Section 3.2.2.3.
pub fn to_jcs_string(value: &Value) -> Result<String, CryptoCoreError> {
    let mut out = String::new();
    write_jcs_value(&mut out, value)?;
    Ok(out)
}

/// Serializes any JSON value into exact RFC 8785 (JCS) canonical UTF-8 bytes.
pub fn to_jcs_bytes(value: &Value) -> Result<Vec<u8>, CryptoCoreError> {
    Ok(to_jcs_string(value)?.into_bytes())
}

/// Strips `signature.jws_detached` (if present) and canonicalizes the attestation
/// payload using RFC 8785 (JCS).
///
/// Both signing and verification invoke this function so `canonical_payload_text`
/// matches byte-for-byte with PostgreSQL storage and external auditors.
pub fn canonicalize_attestation_payload(value: &Value) -> Result<String, CryptoCoreError> {
    let mut stripped = value.clone();
    if let Some(root) = stripped.as_object_mut() {
        if let Some(sig) = root.get_mut("signature").and_then(Value::as_object_mut) {
            sig.remove("jws_detached");
        }
    } else {
        return Err(CryptoCoreError::Canonicalization(
            "attestation payload must be a JSON object".to_string(),
        ));
    }
    to_jcs_string(&stripped)
}

fn write_jcs_value(out: &mut String, value: &Value) -> Result<(), CryptoCoreError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(num) => write_jcs_number(out, num)?,
        Value::String(s) => write_jcs_string(out, s),
        Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_jcs_value(out, item)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&str, &Value)> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            // RFC 8785 Section 3.2.3: sort lexicographically by UTF-16 code units.
            entries.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));

            out.push('{');
            for (idx, (key, val)) in entries.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_jcs_string(out, key);
                out.push(':');
                write_jcs_value(out, val)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn write_jcs_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r#"\\"#),
            '\u{0008}' => out.push_str(r#"\b"#),
            '\u{0009}' => out.push_str(r#"\t"#),
            '\u{000A}' => out.push_str(r#"\n"#),
            '\u{000C}' => out.push_str(r#"\f"#),
            '\u{000D}' => out.push_str(r#"\r"#),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_jcs_number(out: &mut String, num: &Number) -> Result<(), CryptoCoreError> {
    if let Some(u) = num.as_u64() {
        if u > MAX_SAFE_INT as u64 {
            return Err(CryptoCoreError::Canonicalization(format!(
                "unsigned integer {u} exceeds IEEE-754 safe integer range (2^53 - 1)"
            )));
        }
        let _ = write!(out, "{u}");
        return Ok(());
    }

    if let Some(i) = num.as_i64() {
        if !(-MAX_SAFE_INT..=MAX_SAFE_INT).contains(&i) {
            return Err(CryptoCoreError::Canonicalization(format!(
                "signed integer {i} exceeds IEEE-754 safe integer range (+/-(2^53 - 1))"
            )));
        }
        let _ = write!(out, "{i}");
        return Ok(());
    }

    let f = num.as_f64().ok_or_else(|| {
        CryptoCoreError::Canonicalization(
            "number cannot be represented as IEEE-754 f64".to_string(),
        )
    })?;

    if !f.is_finite() {
        return Err(CryptoCoreError::Canonicalization(
            "non-finite numbers (NaN/Infinity) are forbidden in RFC 8785".to_string(),
        ));
    }

    format_ecma_number(f, out)
}

/// Formats a finite `f64` per ECMAScript ECMA-262 Number::toString (RFC 8785 Section 3.2.2.3).
fn format_ecma_number(value: f64, out: &mut String) -> Result<(), CryptoCoreError> {
    if value == 0.0 {
        // Covers both +0.0 and -0.0.
        out.push('0');
        return Ok(());
    }

    if value < 0.0 {
        out.push('-');
    }

    let abs = value.abs();
    let sci = format!("{abs:e}");
    let (mantissa, exp_str) = sci.split_once('e').ok_or_else(|| {
        CryptoCoreError::Canonicalization(format!("unexpected float format: {sci}"))
    })?;

    let exp: i32 = exp_str.parse().map_err(|_| {
        CryptoCoreError::Canonicalization(format!("invalid float exponent: {exp_str}"))
    })?;

    let mut digits = String::with_capacity(mantissa.len());
    for ch in mantissa.chars() {
        if ch != '.' {
            digits.push(ch);
        }
    }
    while digits.ends_with('0') {
        digits.pop();
    }

    let k = digits.len() as i32;
    let n = exp + 1;

    if k <= n && n <= 21 {
        out.push_str(&digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        let split = n as usize;
        out.push_str(&digits[..split]);
        out.push('.');
        out.push_str(&digits[split..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else if k == 1 {
        out.push_str(&digits);
        out.push('e');
        if n - 1 >= 0 {
            out.push('+');
        }
        let _ = write!(out, "{}", n - 1);
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        out.push_str(&digits[1..]);
        out.push('e');
        if n - 1 >= 0 {
            out.push('+');
        }
        let _ = write!(out, "{}", n - 1);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rfc8785_section_3_2_3_utf16_key_order() {
        // RFC 8785 Section 3.2.3 canonical ordering vector:
        // \r (0x000d), "1" (0x0031), \u0080, \u00f6, \u20ac, \u{1f600} (D83D DE00), \ufb33
        let input: Value = serde_json::from_str(
            r#"{
                "\u20ac": "Euro Sign",
                "\r": "Carriage Return",
                "\ufb33": "Hebrew Letter Dalet With Dagesh",
                "1": "One",
                "\ud83d\ude00": "Emoji: Grinning Face",
                "\u0080": "Control",
                "\u00f6": "Latin Small Letter O With Diaeresis"
            }"#,
        )
        .unwrap();

        let expected = concat!(
            r#"{"\r":"Carriage Return","#,
            r#""1":"One","#,
            "\"\u{0080}\":\"Control\",",
            "\"\u{00f6}\":\"Latin Small Letter O With Diaeresis\",",
            "\"\u{20ac}\":\"Euro Sign\",",
            "\"\u{1f600}\":\"Emoji: Grinning Face\",",
            "\"\u{fb33}\":\"Hebrew Letter Dalet With Dagesh\"}"
        );
        assert_eq!(to_jcs_string(&input).unwrap(), expected);
    }

    #[test]
    fn rfc8785_number_formatting() {
        let input = json!({
            "negZero": -0.0,
            "onePointZero": 1.0,
            "smallDec": 0.000001,
            "smallExp": 1e-7,
            "largeInt": 1e20,
            "largeExp": 1e21,
            "frac": 12.30
        });
        let got = to_jcs_string(&input).unwrap();
        assert_eq!(
            got,
            r#"{"frac":12.3,"largeExp":1e+21,"largeInt":100000000000000000000,"negZero":0,"onePointZero":1,"smallDec":0.000001,"smallExp":1e-7}"#
        );
    }

    #[test]
    fn rfc8785_escapes_control_chars_only() {
        let input = json!({
            "slash": "a/b",
            "ctrl": "\u{0000}\u{0008}\t\n\u{000c}\r\u{001f}\"\\"
        });
        assert_eq!(
            to_jcs_string(&input).unwrap(),
            r#"{"ctrl":"\u0000\b\t\n\f\r\u001f\"\\","slash":"a/b"}"#
        );
    }

    #[test]
    fn strips_jws_detached_only_from_signature() {
        let input = json!({
            "b": 2,
            "a": 1,
            "signature": {
                "key_id": "chamber-sg-001-ed25519-2026",
                "alg": "Ed25519",
                "jws_detached": "should-be-stripped"
            }
        });
        let got = canonicalize_attestation_payload(&input).unwrap();
        assert_eq!(
            got,
            r#"{"a":1,"b":2,"signature":{"alg":"Ed25519","key_id":"chamber-sg-001-ed25519-2026"}}"#
        );
    }
}
