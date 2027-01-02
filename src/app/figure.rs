//! Shared inline figure geometry. Fit before rounding so tall images reserve
//! only their actual rows and a small bitmap never fills a wide terminal.
pub(super) fn figure_size(
    source: (u32, u32),
    cell: (u16, u16),
    column: u16,
    viewport: u16,
) -> (u16, u16) {
    let (w, h) = (u64::from(source.0.max(1)), u64::from(source.1.max(1)));
    let (cw, ch) = (u64::from(cell.0.max(1)), u64::from(cell.1.max(1)));
    let max_cols = u64::from(column.saturating_sub(4).clamp(1, 88));
    let max_rows = (u64::from(viewport) * 2 / 5).clamp(1, 24);
    let width = (max_cols * cw).min(w);
    let height = (max_rows * ch).min(h);
    let (cols, rows) = if width * h <= height * w {
        (width.div_ceil(cw), (width * h).div_ceil(w * ch))
    } else {
        ((height * w).div_ceil(h * cw), height.div_ceil(ch))
    };
    (
        u16::try_from(cols).unwrap_or(1),
        u16::try_from(rows).unwrap_or(1),
    )
}
