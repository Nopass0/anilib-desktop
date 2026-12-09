//! Lenient serde helpers.
//!
//! The API is not perfectly consistent (numbers as strings, `null` instead of `[]`, optional blocks
//! changing shape). These helpers keep one odd field from breaking a whole page.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// Deserialises a string, number, bool or null into a `String` (`null` → `""`).
///
/// # Errors
/// Never fails for scalars; arrays/objects are stringified as JSON.
pub fn string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Null => String::new(),
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    })
}

/// Deserialises an optional string that may come as a number; empty strings become `None`.
pub fn opt_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let s = string(d)?;
    Ok(if s.is_empty() { None } else { Some(s) })
}

/// Deserialises an integer that may be encoded as a string; anything unparsable becomes `0`.
pub fn int<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Value::String(s) => s.trim().parse::<f64>().map(|f| f as i64).unwrap_or(0),
        Value::Bool(b) => i64::from(b),
        _ => 0,
    })
}

/// Deserialises an optional float that may be encoded as a string.
pub fn opt_float<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    })
}

/// Deserialises a float that may be encoded as a string (`0.0` on failure).
pub fn float<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(opt_float(d)?.unwrap_or(0.0))
}

/// Deserialises a list; `null`, a non-array or invalid items are tolerated (bad items are dropped).
pub fn list<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(items) => items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect(),
        _ => Vec::new(),
    })
}

/// Deserialises an optional value; shape mismatches become `None` instead of an error.
pub fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    let v = Value::deserialize(d)?;
    if v.is_null() {
        return Ok(None);
    }
    Ok(serde_json::from_value(v).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize, Debug)]
    struct T {
        #[serde(deserialize_with = "string", default)]
        s: String,
        #[serde(deserialize_with = "int", default)]
        i: i64,
        #[serde(deserialize_with = "opt_float", default)]
        f: Option<f64>,
        #[serde(deserialize_with = "list", default)]
        l: Vec<u8>,
        #[serde(deserialize_with = "lenient", default)]
        o: Option<Vec<u8>>,
    }

    #[test]
    fn tolerates_odd_shapes() {
        let t: T = serde_json::from_str(r#"{"s":5,"i":"12","f":"9.35","l":[1,"x",3],"o":{"a":1}}"#).expect("parse");
        assert_eq!(t.s, "5");
        assert_eq!(t.i, 12);
        assert_eq!(t.f, Some(9.35));
        assert_eq!(t.l, vec![1, 3]);
        assert!(t.o.is_none());
        let t: T = serde_json::from_str(r#"{"s":null,"l":null}"#).expect("parse");
        assert_eq!(t.s, "");
        assert!(t.l.is_empty());
    }
}
