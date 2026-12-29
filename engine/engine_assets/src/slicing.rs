//! Divides images into sprites.

use crate::{Border, Pixels, SpriteData, SpriteRect, TextureSettings};

/// Cells of the same size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cell: [u32; 2],
    /// Pixels before the first cell.
    pub offset: [u32; 2],
    /// Pixels between cells.
    pub padding: [u32; 2],
}

impl Grid {
    /// The cells that fit completely, row by row from the top.
    pub fn cells(&self, size: [u32; 2]) -> Vec<SpriteRect> {
        let [width, height] = self.cell.map(|side| side.max(1));
        let starts = |axis: usize, side: u32| {
            let step = (side + self.padding[axis]) as usize;
            (self.offset[axis]..)
                .step_by(step)
                .take_while(move |start| start.saturating_add(side) <= size[axis])
        };
        starts(1, height)
            .flat_map(|y| starts(0, width).map(move |x| SpriteRect::new(x, y, width, height)))
            .collect()
    }

    /// Cells for this number of columns and rows.
    pub fn with_counts(
        size: [u32; 2],
        counts: [u32; 2],
        offset: [u32; 2],
        padding: [u32; 2],
    ) -> Self {
        let cell = std::array::from_fn(|axis| {
            let count = counts[axis].max(1);
            let free = size[axis]
                .saturating_sub(offset[axis])
                .saturating_sub(padding[axis].saturating_mul(count - 1));
            (free / count).max(1)
        });
        Self {
            cell,
            offset,
            padding,
        }
    }
}

/// Leaves out cells in which every pixel is transparent.
pub fn without_empty(cells: Vec<SpriteRect>, pixels: &Pixels) -> Vec<SpriteRect> {
    let is_used = |rect: &SpriteRect| {
        (rect.y..rect.bottom()).any(|y| (rect.x..rect.right()).any(|x| pixels.alpha(x, y) > 0))
    };
    cells.into_iter().filter(is_used).collect()
}

/// Finds parts of the image that transparent pixels separate from each other. Parts
/// with a smaller side than `min_side` are left out.
pub fn automatic(pixels: &Pixels, min_side: u32) -> Vec<SpriteRect> {
    let [width, height] = pixels.size;
    let mut visited = vec![false; width as usize * height as usize];
    let index = |x: u32, y: u32| y as usize * width as usize + x as usize;
    let mut parts = Vec::new();
    let mut open = Vec::new();
    for y in 0..height {
        for x in 0..width {
            if visited[index(x, y)] || pixels.alpha(x, y) == 0 {
                continue;
            }
            visited[index(x, y)] = true;
            open.push((x, y));
            let mut part = SpriteRect::new(x, y, 1, 1);
            while let Some((x, y)) = open.pop() {
                part = part.union(&SpriteRect::new(x, y, 1, 1));
                for next_y in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for next_x in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let next = index(next_x, next_y);
                        if !visited[next] && pixels.alpha(next_x, next_y) > 0 {
                            visited[next] = true;
                            open.push((next_x, next_y));
                        }
                    }
                }
            }
            parts.push(part);
        }
    }
    let mut parts = merge_touching(parts);
    parts.retain(|part| part.width >= min_side && part.height >= min_side);
    sort_in_rows(&mut parts);
    parts
}

/// Joins rectangles that overlap, such as a dot with the letter around it.
fn merge_touching(mut parts: Vec<SpriteRect>) -> Vec<SpriteRect> {
    let mut result: Vec<SpriteRect> = Vec::new();
    while let Some(mut part) = parts.pop() {
        // A larger rectangle can overlap those that were finished already.
        while let Some(index) = result.iter().position(|other| part.touches(other)) {
            part = part.union(&result.swap_remove(index));
        }
        result.push(part);
    }
    result
}

/// In reading order. Rectangles beside each other are in one row, even if they do not
/// start at the same height.
fn sort_in_rows(parts: &mut Vec<SpriteRect>) {
    parts.sort_by_key(|part| part.y);
    let mut sorted = Vec::with_capacity(parts.len());
    while let Some(first) = parts.first().copied() {
        let (mut row, rest): (Vec<_>, Vec<_>) = std::mem::take(parts)
            .into_iter()
            .partition(|part| part.y < first.y + first.height.div_ceil(2));
        row.sort_by_key(|part| part.x);
        sorted.extend(row);
        *parts = rest;
    }
    *parts = sorted;
}

/// Makes sprites out of rectangles. A rectangle that covers mostly the same pixels as an
/// existing sprite takes its place, so that scenes keep using it.
pub fn sprites(
    settings: &TextureSettings,
    name: &str,
    rects: &[SpriteRect],
    pivot: [f32; 2],
) -> Vec<SpriteData> {
    let mut old = settings.sprites.clone();
    let mut next_id = settings.unused_sprite_id();
    let mut result = Vec::with_capacity(rects.len());
    for rect in rects {
        let same = old.iter().position(|sprite| {
            sprite.rect.common_area(rect) * 2 > sprite.rect.area().max(rect.area())
        });
        result.push(match same {
            Some(index) => SpriteData {
                rect: *rect,
                ..old.swap_remove(index)
            },
            None => {
                next_id += 1;
                SpriteData {
                    id: next_id - 1,
                    name: String::new(),
                    rect: *rect,
                    pivot,
                    border: Border::default(),
                }
            }
        });
    }
    for index in 0..result.len() {
        if result[index].name.is_empty() {
            result[index].name = unused_name(&result, name, index);
        }
    }
    result
}

/// `name` with the first free number from `start` on.
pub fn unused_name(sprites: &[SpriteData], name: &str, start: usize) -> String {
    (start..)
        .map(|number| format!("{name}_{number}"))
        .find(|name| sprites.iter().all(|sprite| sprite.name != *name))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(rows: &[&str]) -> Pixels {
        Pixels {
            size: [rows[0].len() as u32, rows.len() as u32],
            rgba: rows
                .iter()
                .flat_map(|row| row.bytes())
                .flat_map(|byte| [0, 0, 0, if byte == b'#' { 255 } else { 0 }])
                .collect(),
        }
    }

    #[test]
    fn grids_contain_only_whole_cells() {
        let grid = Grid {
            cell: [16, 16],
            offset: [1, 0],
            padding: [2, 0],
        };
        let cells = grid.cells([37, 40]);
        assert_eq!(cells.len(), 4);
        assert_eq!(cells[1], SpriteRect::new(19, 0, 16, 16));
        assert_eq!(cells[2], SpriteRect::new(1, 16, 16, 16));
        let grid = Grid::with_counts([64, 32], [4, 2], [0, 0], [0, 0]);
        assert_eq!(grid.cell, [16, 16]);
        assert_eq!(grid.cells([64, 32]).len(), 8);
    }

    #[test]
    fn separate_parts_become_sprites() {
        let image = pixels(&[
            "...........",
            "......####.",
            ".##...#..#.",
            ".##...#..#.",
            ".##...####.",
            "...........",
            "#.......##.",
            "........##.",
        ]);
        let parts = automatic(&image, 2);
        assert_eq!(
            parts,
            [
                SpriteRect::new(1, 2, 2, 3),
                SpriteRect::new(6, 1, 4, 4),
                SpriteRect::new(8, 6, 2, 2),
            ]
        );
        // With a dot inside of the ring.
        let image = pixels(&["#####", "#...#", "#.#.#", "#...#", "#####"]);
        assert_eq!(automatic(&image, 1), [SpriteRect::new(0, 0, 5, 5)]);

        let grid = Grid {
            cell: [2, 1],
            offset: [0, 0],
            padding: [0, 0],
        };
        let image = pixels(&["#...", "..##"]);
        let cells = without_empty(grid.cells(image.size), &image);
        assert_eq!(cells.len(), 2);
    }

    #[test]
    fn slicing_again_keeps_ids_and_names() {
        let mut settings = TextureSettings::default();
        let first = [
            SpriteRect::new(0, 0, 10, 10),
            SpriteRect::new(20, 0, 10, 10),
        ];
        settings.sprites = sprites(&settings, "Hero", &first, [0.5, 0.0]);
        let names: Vec<_> = settings.sprites.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Hero_0", "Hero_1"]);
        settings.sprites[1].name = "Jump".to_owned();

        let second = [
            SpriteRect::new(21, 0, 10, 10),
            SpriteRect::new(40, 0, 10, 10),
        ];
        let result = sprites(&settings, "Hero", &second, [0.5, 0.0]);
        assert_eq!((result[0].id, result[0].name.as_str()), (2, "Jump"));
        assert_eq!(result[0].rect, second[0]);
        assert_eq!((result[1].id, result[1].name.as_str()), (3, "Hero_1"));
    }
}
