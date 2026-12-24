//! A character grid with a few colours, drawn as ANSI text on the 3DS or on a terminal.

use std::fmt::Write;

pub const TOP: (usize, usize) = (50, 30);
pub const BOTTOM: (usize, usize) = (40, 30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Normal,
    Dim,
    Title,
    Good,
    Warning,
    Bad,
    Button,
    Selected,
}

impl Style {
    /// Sticks to codes that libctru's console understands.
    fn ansi(self) -> &'static str {
        match self {
            Self::Normal => "\x1b[0m",
            Self::Dim => "\x1b[0;2m",
            Self::Title => "\x1b[0;36m",
            Self::Good => "\x1b[0;32m",
            Self::Warning => "\x1b[0;33m",
            Self::Bad => "\x1b[0;31m",
            Self::Button => "\x1b[0;44;37m",
            Self::Selected => "\x1b[0;42;30m",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    width: usize,
    cells: Vec<(u8, Style)>,
}

impl Grid {
    pub fn new((width, height): (usize, usize)) -> Self {
        Self {
            width,
            cells: vec![(b' ', Style::Normal); width * height],
        }
    }

    /// Writes text at a cell. Whatever does not fit is cut, and non-ASCII becomes `?`.
    pub fn text(&mut self, x: usize, y: usize, style: Style, text: &str) {
        let Some(row) = self.cells.chunks_mut(self.width).nth(y) else {
            return;
        };
        for (cell, c) in row.iter_mut().skip(x).zip(text.chars()) {
            let c = if c.is_ascii_graphic() || c == ' ' {
                c as u8
            } else {
                b'?'
            };
            *cell = (c, style);
        }
    }

    pub fn centered(&mut self, y: usize, style: Style, text: &str) {
        self.text(self.width.saturating_sub(text.len()) / 2, y, style, text);
    }

    /// A filled box with a centred label.
    pub fn button(&mut self, area: Area, style: Style, label: &str) {
        let blank = " ".repeat(area.w);
        for y in area.y..area.y + area.h {
            self.text(area.x, y, style, &blank);
        }
        let label: String = label.chars().take(area.w).collect();
        self.text(
            area.x + (area.w - label.len()) / 2,
            area.y + area.h / 2,
            style,
            &label,
        );
    }

    pub fn lines(&self) -> impl Iterator<Item = String> {
        self.cells
            .chunks(self.width)
            .map(|row| row.iter().map(|(c, _)| char::from(*c)).collect())
    }

    /// The text that turns a screen showing `previous` into this one.
    pub fn ansi_since(&self, previous: Option<&Self>) -> String {
        let mut out = String::new();
        let old_rows = previous.map(|p| p.cells.chunks(p.width));
        let mut old_rows = old_rows.into_iter().flatten();
        for (y, row) in self.cells.chunks(self.width).enumerate() {
            if old_rows.next() == Some(row) {
                continue;
            }
            // Writing the very last cell would scroll the screen.
            let last_row = (y + 1) * self.width == self.cells.len();
            let row = &row[..row.len() - usize::from(last_row)];
            let _ = write!(out, "\x1b[{};1H", y + 1);
            for run in row.chunk_by(|a, b| a.1 == b.1) {
                out.push_str(run[0].1.ansi());
                out.extend(run.iter().map(|(c, _)| char::from(*c)));
            }
        }
        if !out.is_empty() {
            out.push_str("\x1b[0m");
        }
        out
    }
}

/// A rectangle of cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Area {
    pub const fn new(x: usize, y: usize, w: usize, h: usize) -> Self {
        Self { x, y, w, h }
    }

    /// Whether a touched pixel falls inside. Cells are 8 by 8 pixels.
    pub fn contains_pixel(&self, (px, py): (u16, u16)) -> bool {
        let (x, y) = (usize::from(px) / 8, usize::from(py) / 8);
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_rows_are_sent() {
        let old = Grid::new((10, 3));
        let mut new = old.clone();
        assert_eq!(new.ansi_since(Some(&old)), "");
        new.text(1, 1, Style::Good, "hi\u{1b}");
        assert_eq!(
            new.ansi_since(Some(&old)),
            "\x1b[2;1H\x1b[0m \x1b[0;32mhi?\x1b[0m      \x1b[0m"
        );
    }

    #[test]
    fn text_never_leaves_the_grid() {
        let mut grid = Grid::new((4, 2));
        grid.text(2, 1, Style::Normal, "long text");
        grid.text(9, 9, Style::Normal, "x");
        grid.button(Area::new(0, 0, 4, 1), Style::Button, "too long");
        assert_eq!(grid.lines().collect::<Vec<_>>(), ["too ", "  lo"]);
    }
}
