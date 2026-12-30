use crate::disk;
use std::cmp::Reverse;

pub(super) const TILE_INSET: f32 = 1.;
const MIN_TILE_WIDTH: f32 = 64.;
const MIN_TILE_HEIGHT: f32 = 44.;
const MAX_INDIVIDUAL_TILES: usize = 24;

#[derive(Default)]
pub(super) struct TileLayout {
    pub(super) rectangles: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) individual: usize,
    pub(super) other_bytes: u64,
}

fn tile_fits(width: f32, height: f32) -> bool {
    width - 2. * TILE_INSET >= MIN_TILE_WIDTH && height - 2. * TILE_INSET >= MIN_TILE_HEIGHT
}

pub(super) fn tile_layout<'a>(
    items: impl IntoIterator<Item = &'a disk::Item>,
    total: u64,
    width: f32,
    height: f32,
) -> TileLayout {
    if total == 0 || !tile_fits(width, height) {
        return TileLayout::default();
    }

    // Scan order is largest first. Keep the omitted weight in the layout even if its tile won't fit.
    let mut weights = [0; MAX_INDIVIDUAL_TILES + 1];
    let mut individual = 0;
    let mut other_bytes = total;
    for item in items
        .into_iter()
        .take(MAX_INDIVIDUAL_TILES)
        .take_while(|item| item.bytes != 0)
    {
        weights[individual] = item.bytes;
        individual += 1;
        other_bytes -= item.bytes;
    }
    loop {
        weights[individual] = other_bytes;
        let mut rectangles = layout(&weights[..=individual], width, height);
        if rectangles
            .iter()
            .all(|&(ix, _, _, w, h)| ix == individual || tile_fits(w, h))
        {
            rectangles.retain(|&(_, _, _, w, h)| tile_fits(w, h));
            return TileLayout {
                rectangles,
                individual,
                other_bytes,
            };
        }
        individual -= 1;
        other_bytes += weights[individual];
    }
}

/// Squarified treemap. Zero weights have no rectangle.
fn layout(weights: &[u64], width: f32, height: f32) -> Vec<(usize, f32, f32, f32, f32)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let mut cells: Vec<_> = weights
        .iter()
        .enumerate()
        .filter(|&(_, &bytes)| bytes != 0)
        .map(|(i, &bytes)| (i, bytes))
        .collect();
    if cells.is_empty() {
        return Vec::new();
    }
    cells.sort_unstable_by_key(|&(i, bytes)| (Reverse(bytes), i));
    let (mut w, mut h) = (f64::from(width), f64::from(height));
    let (mut x, mut y) = (0.0, 0.0);
    let scale = w * h / cells.iter().map(|&(_, bytes)| bytes as f64).sum::<f64>();
    let mut rectangles = Vec::with_capacity(cells.len());
    let mut start = 0;
    while start < cells.len() {
        let across_width = w <= h;
        let (short, long) = if across_width { (w, h) } else { (h, w) };
        if short <= 0.0 {
            rectangles.extend(
                cells[start..]
                    .iter()
                    .map(|&(i, _)| (i, x as f32, y as f32, 0.0, 0.0)),
            );
            break;
        }
        let largest = cells[start].1 as f64 * scale;
        let mut area = largest;
        let mut worst = worst_ratio(short, area, largest, largest);
        let mut end = start + 1;
        while end < cells.len() {
            let next = cells[end].1 as f64 * scale;
            let ratio = worst_ratio(short, area + next, largest, next);
            if ratio > worst {
                break;
            }
            area += next;
            worst = ratio;
            end += 1;
        }

        let thickness = if end == cells.len() {
            long
        } else {
            (area / short).min(long)
        };
        let mut offset = 0.0;
        for (i, &(index, bytes)) in cells[start..end].iter().enumerate() {
            let next = if start + i + 1 == end {
                short
            } else {
                (offset + short * (bytes as f64 * scale / area)).min(short)
            };
            let (left, top, right, bottom) = if across_width {
                (x + offset, y, x + next, y + thickness)
            } else {
                (x, y + offset, x + thickness, y + next)
            };
            let (left, top, right, bottom) = (left as f32, top as f32, right as f32, bottom as f32);
            rectangles.push((index, left, top, right - left, bottom - top));
            offset = next;
        }
        if across_width {
            y += thickness;
            h -= thickness;
        } else {
            x += thickness;
            w -= thickness;
        }
        start = end;
    }
    rectangles
}

fn worst_ratio(side: f64, area: f64, largest: f64, smallest: f64) -> f64 {
    let factor = (side / area).powi(2);
    (factor * largest).max(1.0 / (factor * smallest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_weighted_and_tiles_the_canvas() {
        let weights = [2, 0, 7, 3, 5];
        for (width, height) in [(150.0, 100.0), (100.0, 150.0)] {
            let rectangles = layout(&weights, width, height);
            assert_eq!(rectangles.len(), 4);
            let mut seen = [false; 5];
            for (p, &(index, x, y, w, h)) in rectangles.iter().enumerate() {
                assert!(!seen[index]);
                seen[index] = true;
                assert!(x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0);
                assert!(x + w <= width + 0.0001 && y + h <= height + 0.0001);
                let fraction = w * h / (width * height);
                assert!((fraction - weights[index] as f32 / 17.0).abs() < 0.00001);
                for &(_, ox, oy, ow, oh) in &rectangles[..p] {
                    let overlap_x = (x + w).min(ox + ow) - x.max(ox);
                    let overlap_y = (y + h).min(oy + oh) - y.max(oy);
                    assert!(overlap_x <= 0.0001 || overlap_y <= 0.0001);
                }
            }
            assert_eq!(seen, [true, false, true, true, true]);
        }
        assert!(layout(&weights, f32::NAN, 1.0).is_empty());
        assert!(layout(&weights[1..2], 1.0, 1.0).is_empty());
    }

    #[test]
    fn equal_weights_make_square_cells_on_a_square_canvas() {
        let rectangles = layout(&[1; 4], 100.0, 100.0);
        assert_eq!(rectangles.len(), 4);
        for (_, _, _, w, h) in rectangles {
            assert_eq!((w, h), (50.0, 50.0));
        }
    }
}
