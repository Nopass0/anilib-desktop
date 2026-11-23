//! Laravel-style query string builder (`key[]=a&key[]=b`, booleans as `1`/`0`).

use url::form_urlencoded::byte_serialize;

/// Ordered list of query pairs. Order is preserved so cache keys are deterministic.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pairs: Vec<(String, String)>,
}

impl Query {
    /// Creates an empty query.
    ///
    /// # Returns
    /// A query without parameters.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a scalar parameter.
    ///
    /// # Arguments
    /// * `key` – parameter name (without `[]`).
    /// * `value` – any displayable value; it is percent-encoded by [`Query::encode`].
    ///
    /// # Returns
    /// `self` for chaining.
    pub fn push(mut self, key: &str, value: impl ToString) -> Self {
        self.pairs.push((key.to_owned(), value.to_string()));
        self
    }

    /// Appends a parameter only when `value` is `Some`.
    ///
    /// # Arguments
    /// * `key` – parameter name.
    /// * `value` – optional value; `None` is skipped.
    pub fn push_opt<T: ToString>(self, key: &str, value: Option<T>) -> Self {
        match value {
            Some(v) => self.push(key, v),
            None => self,
        }
    }

    /// Appends a boolean as `1`/`0` when `Some`.
    ///
    /// # Arguments
    /// * `key` – parameter name.
    /// * `value` – optional flag.
    pub fn push_flag(self, key: &str, value: Option<bool>) -> Self {
        self.push_opt(key, value.map(|b| if b { "1" } else { "0" }))
    }

    /// Appends an array parameter as repeated `key[]=v` pairs. Empty slices add nothing.
    ///
    /// # Arguments
    /// * `key` – parameter name without brackets.
    /// * `values` – items to append in order.
    pub fn push_all<T: ToString>(mut self, key: &str, values: &[T]) -> Self {
        let k = format!("{key}[]");
        for v in values {
            self.pairs.push((k.clone(), v.to_string()));
        }
        self
    }

    /// `true` when no parameters were added.
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Serialises to `a=1&b%5B%5D=2` (no leading `?`).
    ///
    /// # Returns
    /// Percent-encoded query string; empty string for an empty query.
    pub fn encode(&self) -> String {
        self.pairs
            .iter()
            .map(|(k, v)| {
                let ek: String = byte_serialize(k.as_bytes()).collect();
                let ev: String = byte_serialize(v.as_bytes()).collect();
                format!("{ek}={ev}")
            })
            .collect::<Vec<_>>()
            .join("&")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_scalars_arrays_flags_and_skips_none() {
        let q = Query::new()
            .push("q", "маг и меч")
            .push_opt::<u32>("page", None)
            .push_all("genres", &[1, 2])
            .push_flag("soft", Some(true));
        assert_eq!(
            q.encode(),
            "q=%D0%BC%D0%B0%D0%B3+%D0%B8+%D0%BC%D0%B5%D1%87&genres%5B%5D=1&genres%5B%5D=2&soft=1"
        );
    }

    #[test]
    fn empty_query_encodes_to_empty_string() {
        assert!(Query::new().is_empty());
        assert_eq!(Query::new().push_all::<u8>("x", &[]).encode(), "");
    }
}
