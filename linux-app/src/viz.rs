#[cfg(test)]
mod tests {
    use crate::layout::*;

    #[test]
    fn zero_byte_layouts_have_no_nan() {
        assert!(sunburst_arcs(&[], 0).is_empty());
        assert!(squarify(&[], 0.0, 0.0, 100.0, 80.0).is_empty());
        assert!(icicle_row(&[], 0, 100.0).is_empty());
        assert!(pack_circles(&[]).is_empty());
        assert!(bubble_physics_layout(&[], 640.0, 480.0).is_empty());
        let bubbles = bubble_physics_layout(&[500, 200, 50, 0], 640.0, 480.0);
        assert_eq!(bubbles.len(), 4);
        for (x, y, r) in bubbles {
            assert!(x.is_finite() && y.is_finite() && r.is_finite() && r > 0.0);
        }
        let tiles = squarify(&[10.0, 20.0, 5.0], 0.0, 0.0, 200.0, 100.0);
        for t in tiles {
            assert!(t.x.is_finite() && t.y.is_finite() && t.w.is_finite() && t.h.is_finite());
            assert!(t.w >= 0.0 && t.h >= 0.0);
        }
    }

    #[test]
    fn footer_uses_progress_counts() {
        let text = footer_scanning(1_500_000, 4096, |b| format!("{b} B"));
        assert!(text.contains("1500000"));
        assert!(!text.contains("12"));
        assert_eq!(footer_folder(8, 100, |b| format!("{b}")), "8 items · 100");
    }
}
