//! Fixed-row-height list virtualisation: only rows in (or near) the viewport
//! are rendered, so a 10,000-row library costs the same as a 20-row one.

/// The slice of rows to render for one scroll position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub first: usize,
    pub last: usize,
    pub total_height: f64,
}

impl Window {
    /// `overscan` extra rows above and below keep fast flings from showing gaps.
    pub fn compute(
        scroll_top: f64,
        viewport: f64,
        row_h: f64,
        len: usize,
        overscan: usize,
    ) -> Self {
        let total_height = row_h * len as f64;
        if len == 0 || row_h <= 0.0 {
            return Self {
                first: 0,
                last: 0,
                total_height,
            };
        }
        let top = scroll_top.clamp(0.0, total_height);
        let first_visible = (top / row_h).floor() as usize;
        let visible = (viewport.max(0.0) / row_h).ceil() as usize + 1;
        let first = first_visible.saturating_sub(overscan).min(len);
        let last = (first_visible + visible + overscan).min(len);
        Self {
            first,
            last,
            total_height,
        }
    }

    pub fn range(&self) -> std::ops::Range<usize> {
        self.first..self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_of_list() {
        let w = Window::compute(0.0, 640.0, 64.0, 5000, 6);
        assert_eq!((w.first, w.last), (0, 17));
        assert_eq!(w.total_height, 320_000.0);
    }

    #[test]
    fn middle_of_list_has_overscan_both_sides() {
        let w = Window::compute(64.0 * 1000.0 + 10.0, 640.0, 64.0, 5000, 6);
        assert_eq!((w.first, w.last), (994, 1017));
    }

    #[test]
    fn clamps_at_the_end_and_for_bad_input() {
        let w = Window::compute(1e12, 640.0, 64.0, 5000, 6);
        assert_eq!(w.last, 5000);
        assert!(w.first <= w.last);
        assert_eq!(Window::compute(-50.0, 640.0, 64.0, 10, 6).first, 0);
        assert_eq!(Window::compute(0.0, 640.0, 64.0, 0, 6).range().len(), 0);
    }

    #[test]
    fn renders_a_bounded_number_of_rows() {
        for top in [0.0, 1234.5, 99_999.0, 319_000.0] {
            assert!(Window::compute(top, 900.0, 64.0, 10_000, 6).range().len() <= 29);
        }
    }
}
