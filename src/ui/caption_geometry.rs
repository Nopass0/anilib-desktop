//! Pure geometry for the Windows caption bridge, in logical client pixels.

#[derive(Clone, Copy, Debug)]
pub(super) struct DragRect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl DragRect {
    /// Build a non-empty finite rectangle from a GPUI paint area.
    pub(super) fn new(left: f32, top: f32, width: f32, height: f32) -> Option<Self> {
        let right = left + width;
        let bottom = top + height;
        ([left, top, right, bottom].into_iter().all(f32::is_finite) && right > left && bottom > top)
            .then_some(Self {
                left,
                top,
                right,
                bottom,
            })
    }

    /// Test a physical client point. Right and bottom edges remain client-side.
    pub(super) fn contains(self, x: i32, y: i32, dpi: u32) -> bool {
        if dpi == 0 {
            return false;
        }
        let scale = 96.0_f64 / f64::from(dpi);
        let x = f64::from(x) * scale;
        let y = f64::from(y) * scale;
        f64::from(self.left) <= x
            && x < f64::from(self.right)
            && f64::from(self.top) <= y
            && y < f64::from(self.bottom)
    }
}

/// Decode the signed screen point packed by WM_NCHITTEST; multi-monitor
/// coordinates may be negative.
pub(super) fn screen_point(value: isize) -> (i32, i32) {
    (i32::from(value as i16), i32::from((value >> 16) as i16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_at_logical_boundary_and_fractional_scaling() {
        let rect = DragRect::new(12.0, 6.0, 63.0, 34.0).unwrap();
        assert!(rect.contains(12, 6, 96));
        assert!(rect.contains(34, 20, 96));
        assert!(!rect.contains(75, 20, 96));
        assert!(!rect.contains(12, 40, 96));
        assert!(!rect.contains(14, 12, 120));
        assert!(rect.contains(15, 12, 120));
        assert!(rect.contains(93, 49, 120));
        assert!(!rect.contains(94, 50, 120));
        assert!(!rect.contains(34, 20, 0));
    }

    #[test]
    fn signed_packed_points_keep_secondary_monitor_offsets() {
        let packed = ((u32::from((-129_i16) as u16) << 16) | u32::from((-720_i16) as u16)) as isize;
        assert_eq!(screen_point(packed), (-720, -129));
        assert_eq!(screen_point((129 << 16) | 73), (73, 129));
    }

    #[test]
    fn invalid_drag_bounds_never_become_active() {
        assert!(DragRect::new(0.0, 0.0, 0.0, 12.0).is_none());
        assert!(DragRect::new(0.0, 0.0, 12.0, -1.0).is_none());
        assert!(DragRect::new(f32::NAN, 0.0, 12.0, 12.0).is_none());
    }
}
