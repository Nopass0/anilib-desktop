//! Integer range and explicit edit semantics for GPUI playback settings.

#[derive(Clone, Copy)]
pub(super) struct Range {
    min: u32,
    max: u32,
    legacy_min: u32,
    legacy_max: u32,
}

pub(super) const CONNECTIONS: Range = Range { min: 1, max: 12, legacy_min: 1, legacy_max: 16 };
pub(super) const CACHE_GIB: Range = Range { min: 2, max: 100, legacy_min: 1, legacy_max: 100 };
pub(super) const SEEK_SECONDS: Range = Range { min: 2, max: 60, legacy_min: 2, legacy_max: 60 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Lower,
    Raise,
    First,
    Last,
}

impl Step {
    /// Decode a focused stepper key without taking unrelated shortcuts.
    /// Direction and boundary keys may repeat; button activation is one-shot.
    pub(super) fn from_key(key: &str, held: bool, modified: bool, activation: Self) -> Option<Self> {
        if modified {
            return None;
        }
        match key {
            "left" | "down" => Some(Self::Lower),
            "right" | "up" => Some(Self::Raise),
            "home" => Some(Self::First),
            "end" => Some(Self::Last),
            "enter" | "space" if !held => Some(activation),
            _ => None,
        }
    }
}

impl Range {
    /// Keep formerly valid settings on load; an explicit edit is a separate operation.
    pub(super) fn restore(self, value: u32) -> u32 {
        value.clamp(self.legacy_min, self.legacy_max)
    }

    /// A direction away from the editable range is a no-op for a legacy value.
    pub(super) fn edit(self, value: u32, step: Step) -> Option<u32> {
        let next = match step {
            Step::Lower if value > self.min => value.saturating_sub(1).min(self.max),
            Step::Raise if value < self.max => value.saturating_add(1).max(self.min),
            Step::First => self.min,
            Step::Last => self.max,
            _ => return None,
        };
        (next != value).then_some(next)
    }

    pub(super) fn is_legacy(self, value: u32) -> bool {
        !(self.min..=self.max).contains(&value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_exactly_every_integer_in_the_tauri_ranges() {
        for (range, min, max) in [(CONNECTIONS, 1, 12), (CACHE_GIB, 2, 100), (SEEK_SECONDS, 2, 60)] {
            assert_eq!(range.edit(max, Step::First), Some(min));
            assert_eq!(range.edit(min, Step::Last), Some(max));
            let mut value = min;
            for expected in min + 1..=max {
                value = range.edit(value, Step::Raise).unwrap();
                assert_eq!(value, expected);
            }
            assert_eq!(range.edit(value, Step::Raise), None);
            for expected in (min..max).rev() {
                value = range.edit(value, Step::Lower).unwrap();
                assert_eq!(value, expected);
            }
            assert_eq!(range.edit(value, Step::Lower), None);
        }
    }

    #[test]
    fn keyboard_activation_is_one_shot_and_unrelated_keys_are_not_captured() {
        for activation in [Step::Lower, Step::Raise] {
            for (key, expected) in [("left", Step::Lower), ("down", Step::Lower),
                ("right", Step::Raise), ("up", Step::Raise), ("home", Step::First), ("end", Step::Last)] {
                assert_eq!(Step::from_key(key, false, false, activation), Some(expected));
                assert_eq!(Step::from_key(key, true, false, activation), Some(expected));
                assert_eq!(Step::from_key(key, false, true, activation), None);
            }
            for key in ["enter", "space"] {
                assert_eq!(Step::from_key(key, false, false, activation), Some(activation));
                assert_eq!(Step::from_key(key, true, false, activation), None);
                assert_eq!(Step::from_key(key, false, true, activation), None);
            }
            for key in ["tab", "escape", "backspace", "x", ""] {
                assert_eq!(Step::from_key(key, false, false, activation), None);
            }
        }
    }

    #[test]
    fn restores_low_and_legacy_values_until_an_explicit_relevant_edit() {
        assert_eq!(CONNECTIONS.restore(1), 1);
        assert_eq!(CONNECTIONS.restore(16), 16);
        assert_eq!(CONNECTIONS.restore(255), 16);
        assert!(CONNECTIONS.is_legacy(16));
        assert_eq!(CONNECTIONS.edit(16, Step::Raise), None);
        assert_eq!(CONNECTIONS.edit(16, Step::Lower), Some(12));
        assert_eq!(CACHE_GIB.restore(1), 1);
        assert!(CACHE_GIB.is_legacy(1));
        assert_eq!(CACHE_GIB.edit(1, Step::Lower), None);
        assert_eq!(CACHE_GIB.edit(1, Step::Raise), Some(2));
        assert!(!CACHE_GIB.is_legacy(11));
    }
}
