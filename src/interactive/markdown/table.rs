//! Terminal table layout. Each cell wraps independently at its assigned width.
use crate::display_rows::{display_controls, display_rows};
use crate::width::{grapheme_width, visible_width};
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Table {
    raw: String,
    pub rows: Vec<Vec<String>>,
}

// Allocate a bounded number of cells in proportion to each column's need.
fn grow(widths: &mut [usize], targets: &[usize], budget: usize) {
    let available = budget.saturating_sub(widths.iter().sum());
    let need: usize = targets
        .iter()
        .zip(widths.iter())
        .map(|(target, width)| target.saturating_sub(*width))
        .sum();
    if need == 0 {
        return;
    }
    for (width, target) in widths.iter_mut().zip(targets) {
        *width += target.saturating_sub(*width) * available.min(need) / need;
    }
    let mut remaining = budget.saturating_sub(widths.iter().sum());
    for (width, target) in widths.iter_mut().zip(targets) {
        if remaining > 0 && *width < *target {
            *width += 1;
            remaining -= 1;
        }
    }
}

impl Table {
    pub fn new(raw: &str) -> Self {
        Self {
            raw: raw.to_owned(),
            rows: Vec::new(),
        }
    }

    pub fn render(&self, width: usize, styled: bool, header_style: &str, border_style: &str) -> String {
        let columns = self.rows.first().map_or(0, Vec::len);
        let budget = width.saturating_sub(3 * columns + 1);
        if columns == 0 || budget < columns {
            return self.raw.trim_end().to_owned();
        }
        // No column can be narrower than the widest character it has to hold.
        let mut floors = vec![1; columns];
        let mut natural = vec![1; columns];
        let mut words = vec![1; columns];
        for row in &self.rows {
            for (i, cell) in row.iter().enumerate().take(columns) {
                let text = display_controls().replace_all(cell, "");
                // A cell holding a matrix spans several lines.
                natural[i] = text.lines().map(visible_width).fold(natural[i], usize::max);
                let longest = text
                    .split_whitespace()
                    .map(visible_width)
                    .max()
                    .unwrap_or(1);
                words[i] = words[i].max(longest.min(30));
                floors[i] = text.graphemes(true).map(grapheme_width).fold(floors[i], usize::max);
            }
        }
        if floors.iter().sum::<usize>() > budget {
            return self.raw.trim_end().to_owned();
        }
        let mut widths = floors;
        grow(&mut widths, &words, budget);
        grow(&mut widths, &natural, budget);
        // Quiet borders: painted in the theme's border color so the text stands out.
        let paint = |text: &str| {
            if styled && !border_style.is_empty() {
                format!("{border_style}{text}\x1b[0m")
            } else {
                text.to_owned()
            }
        };
        let border = |left: char, joint: &str, right: char| {
            let segments: Vec<_> = widths.iter().map(|width| "─".repeat(width + 2)).collect();
            paint(&format!("{left}{}{right}", segments.join(joint)))
        };
        let mut lines = vec![border('┌', "┬", '┐')];
        for (index, row) in self.rows.iter().enumerate() {
            if index > 0 {
                lines.push(border('├', "┼", '┤'));
            }
            let cells: Vec<_> = row
                .iter()
                .zip(&widths)
                .map(|(cell, width)| display_rows(cell, *width))
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(1);
            for line in 0..height {
                let mut rendered = Vec::with_capacity(columns);
                for (col, width) in widths.iter().enumerate() {
                    let text = cells
                        .get(col)
                        .and_then(|cell| cell.get(line))
                        .map_or("", |part| part.text(&row[col]));
                    let padding = " ".repeat(width.saturating_sub(visible_width(text)));
                    rendered.push(if styled && index == 0 {
                        format!("{header_style}{text}{padding}\x1b[0m")
                    } else {
                        format!("{text}{padding}")
                    });
                }
                let bar = paint("│");
                lines.push(format!("{bar} {} {bar}", rendered.join(&format!(" {bar} "))));
            }
        }
        lines.push(border('└', "┴", '┘'));
        lines.join("\n")
    }
}
