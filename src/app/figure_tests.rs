use super::figure::figure_size;

#[test]
fn figure_fits_in_pixel_space_before_rounding_to_cells() {
    for (source, cell, column, viewport, expected) in [
        ((400, 1600), (8, 16), 100, 50, (10, 20)),
        ((400, 1600), (8, 16), 100, 100, (12, 24)),
        ((1760, 160), (8, 16), 120, 50, (88, 4)),
        ((700, 520), (7, 13), 54, 60, (50, 20)),
        ((1, 1), (7, 13), 80, 40, (1, 1)),
    ] {
        assert_eq!(figure_size(source, cell, column, viewport), expected);
    }
}

#[test]
fn figure_respects_source_and_layout_bounds_even_in_small_windows() {
    for (w, h) in [(1u32, 5000u32), (5000, 1), (15, 27), (1200, 900)] {
        for (cw, ch) in [(7u16, 13u16), (16, 9)] {
            for (column, viewport) in [(0u16, 0u16), (4, 2), (45, 19), (120, 90)] {
                let size = figure_size((w, h), (cw, ch), column, viewport);
                let cols = column.saturating_sub(4).clamp(1, 88);
                let rows = (viewport * 2 / 5).clamp(1, 24);
                assert!((1..=cols).contains(&size.0));
                assert!((1..=rows).contains(&size.1));
                assert!(u32::from(size.0) <= w.div_ceil(cw.into()));
                assert!(u32::from(size.1) <= h.div_ceil(ch.into()));
            }
        }
    }
}
