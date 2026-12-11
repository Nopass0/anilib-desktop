//! Position selection for an in-episode source swap and for a fresh player.

/// Prefer the full-precision position of the replaced source over history.
/// A shorter/new source can make it invalid; never jump to unrelated history
/// in that case. Historical positions are still persisted in whole seconds.
pub(crate) fn for_ready_source(
    previous_source_seconds: Option<f64>,
    history_seconds: Option<u32>,
    duration_seconds: f64,
) -> Option<f64> {
    if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return None;
    }
    previous_source_seconds
        .or_else(|| history_seconds.map(f64::from))
        .filter(|&position| position.is_finite() && (0.0..duration_seconds).contains(&position))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_source_switch_keeps_subseconds_instead_of_using_old_history() {
        assert_eq!(for_ready_source(Some(4.375), Some(21), 38.0), Some(4.375));
        assert_eq!(for_ready_source(Some(0.625), Some(9), 10.0), Some(0.625));
        assert_eq!(for_ready_source(None, Some(21), 38.0), Some(21.0));
    }

    #[test]
    fn invalid_new_duration_or_source_position_does_not_seek() {
        for bad in [f64::NAN, f64::INFINITY, -0.2, 8.0, 9.0] {
            assert_eq!(for_ready_source(Some(bad), Some(3), 8.0), None);
        }
        assert_eq!(for_ready_source(Some(5.0), Some(3), 0.0), None);
        assert_eq!(for_ready_source(Some(5.0), Some(3), f64::INFINITY), None);
        assert_eq!(for_ready_source(None, None, 8.0), None);
    }
}
