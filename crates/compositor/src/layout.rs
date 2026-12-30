//! Backend-independent, deterministic grid geometry.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// XDG size hints apply independently on each axis. Zero means unconstrained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SizeLimits {
    pub min: (i32, i32),
    pub max: (i32, i32),
}

impl SizeLimits {
    fn axis(min: i32, max: i32) -> (i32, i32) {
        let min = min.max(1);
        // Invalid or contradictory client hints must never panic. Prefer the
        // minimum in a contradictory pair; protocol validation is separate.
        let max = if max <= 0 { i32::MAX } else { max.max(min) };
        (min, max)
    }

    pub fn constrain(self, width: i32, height: i32) -> (i32, i32) {
        let (min_w, max_w) = Self::axis(self.min.0, self.max.0);
        let (min_h, max_h) = Self::axis(self.min.1, self.max.1);
        (width.clamp(min_w, max_w), height.clamp(min_h, max_h))
    }

    /// Fit a window within its own tile, centering a maximum-limited client.
    /// A minimum larger than the available cell requires a layout fallback.
    pub fn fit_tile(self, tile: Tile) -> Option<Tile> {
        let (width, height) = self.constrain(tile.width, tile.height);
        if width > tile.width || height > tile.height {
            return None;
        }
        Some(Tile {
            x: tile.x + (tile.width - width) / 2,
            y: tile.y + (tile.height - height) / 2,
            width,
            height,
        })
    }
}

/// Divide the output into rows of balanced tiles. Return None if one-pixel
/// tiles cannot fit, allowing the compositor to retain floating geometry.
#[cfg(test)]
pub fn grid(width: i32, height: i32, count: usize) -> Option<Vec<Tile>> {
    spaced_grid(
        width,
        height,
        count,
        atelier_config::WindowSpacing::default(),
    )
}
/// Reduce gaps uniformly as necessary to fit at least one logical pixel per tile.
/// Empty and impossible layouts have the same semantics as the original grid.
pub fn spaced_grid(
    width: i32,
    height: i32,
    count: usize,
    spacing: atelier_config::WindowSpacing,
) -> Option<Vec<Tile>> {
    if count == 0 {
        return Some(Vec::new());
    }
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut columns = 1usize;
    while columns < count.div_ceil(columns) {
        columns += 1;
    }
    columns = columns.min(width as usize);
    let rows = count.div_ceil(columns);
    if rows > height as usize {
        return None;
    }
    let columns_i = columns as i32;
    let rows_i = rows as i32;
    let outer = (spacing.outer_gap.min(64) as i32)
        .min((width - columns_i) / 2)
        .min((height - rows_i) / 2);
    let w = width - 2 * outer;
    let h = height - 2 * outer;
    let mut inner = spacing.inner_gap.min(48) as i32;
    if columns_i > 1 {
        inner = inner.min((w - columns_i) / (columns_i - 1));
    }
    if rows_i > 1 {
        inner = inner.min((h - rows_i) / (rows_i - 1));
    }
    let available_h = h - inner * (rows_i - 1);
    let mut result = Vec::with_capacity(count);
    for row in 0..rows {
        let items = columns.min(count - row * columns);
        let top = (i64::from(available_h) * row as i64 / rows as i64) as i32;
        let bottom = (i64::from(available_h) * (row + 1) as i64 / rows as i64) as i32;
        let available_w = w - inner * (items as i32 - 1);
        for column in 0..items {
            let left = (i64::from(available_w) * column as i64 / items as i64) as i32;
            let right = (i64::from(available_w) * (column + 1) as i64 / items as i64) as i32;
            result.push(Tile {
                x: outer + left + inner * column as i32,
                y: outer + top + inner * row as i32,
                width: right - left,
                height: bottom - top,
            });
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fills_odd_dimensions_without_overlap() {
        for count in 1..20 {
            let tiles = grid(101, 79, count).unwrap();
            assert_eq!(tiles.len(), count);
            assert_eq!(
                tiles.iter().map(|t| t.width * t.height).sum::<i32>(),
                101 * 79
            );
            for (i, a) in tiles.iter().enumerate() {
                assert!(
                    a.width > 0 && a.height > 0 && a.x + a.width <= 101 && a.y + a.height <= 79
                );
                for b in &tiles[i + 1..] {
                    assert!(
                        a.x + a.width <= b.x
                            || b.x + b.width <= a.x
                            || a.y + a.height <= b.y
                            || b.y + b.height <= a.y
                    );
                }
            }
        }
    }
    #[test]
    fn gaps_are_exact_on_large_outputs_and_reduce_on_tiny_ones() {
        let spacing = atelier_config::WindowSpacing {
            inner_gap: 10,
            outer_gap: 20,
        };
        assert_eq!(
            spaced_grid(100, 100, 2, spacing).unwrap(),
            vec![
                Tile {
                    x: 20,
                    y: 20,
                    width: 25,
                    height: 60
                },
                Tile {
                    x: 55,
                    y: 20,
                    width: 25,
                    height: 60
                }
            ]
        );
        for count in 1..=24 {
            let tiles = spaced_grid(7, 5, count, spacing).unwrap();
            for (i, a) in tiles.iter().enumerate() {
                assert!(
                    a.x >= 0
                        && a.y >= 0
                        && a.width > 0
                        && a.height > 0
                        && a.x + a.width <= 7
                        && a.y + a.height <= 5
                );
                for b in &tiles[i + 1..] {
                    assert!(
                        a.x + a.width <= b.x
                            || b.x + b.width <= a.x
                            || a.y + a.height <= b.y
                            || b.y + b.height <= a.y
                    );
                }
            }
        }
    }
    #[test]
    fn hints_are_independent_and_zero_is_unbounded() {
        let limits = SizeLimits {
            min: (80, 0),
            max: (0, 40),
        };
        assert_eq!(limits.constrain(20, 90), (80, 40));
        assert_eq!(limits.constrain(500, 0), (500, 1));
    }

    #[test]
    fn max_limited_tiles_are_centered_and_minimum_conflicts_fail() {
        let tile = Tile {
            x: 10,
            y: 20,
            width: 100,
            height: 80,
        };
        let limits = SizeLimits {
            min: (40, 20),
            max: (60, 50),
        };
        assert_eq!(
            limits.fit_tile(tile),
            Some(Tile {
                x: 30,
                y: 35,
                width: 60,
                height: 50
            })
        );
        assert_eq!(
            SizeLimits {
                min: (101, 0),
                max: (0, 0)
            }
            .fit_tile(tile),
            None
        );
    }

    #[test]
    fn contradictory_or_extreme_hints_do_not_panic() {
        let limits = SizeLimits {
            min: (i32::MAX, -1),
            max: (1, -10),
        };
        assert_eq!(limits.constrain(0, i32::MIN), (i32::MAX, 1));
        assert!(limits
            .fit_tile(Tile {
                x: 0,
                y: 0,
                width: 100,
                height: 100
            })
            .is_none());
    }

    #[test]
    fn handles_empty_and_tiny_outputs() {
        assert_eq!(grid(0, 0, 0), Some(vec![]));
        assert!(grid(1, 1, 2).is_none());
        assert!(grid(0, 10, 1).is_none());
    }
}
