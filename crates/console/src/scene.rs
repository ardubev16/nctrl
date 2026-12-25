//! What is on a screen, as a list of shapes. [`crate::Painter`] turns it into pixels.

pub const HEIGHT: usize = 240;
pub const TOP_WIDTH: usize = 400;
pub const BOTTOM_WIDTH: usize = 320;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

/// A rectangle of pixels.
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

    pub fn contains(&self, (x, y): (u16, u16)) -> bool {
        (self.x..self.x + self.w).contains(&x.into())
            && (self.y..self.y + self.h).contains(&y.into())
    }

    /// The same area with a margin inside its left and right edges.
    pub fn padded(self, margin: usize) -> Self {
        Self::new(self.x + margin, self.y, self.w - 2 * margin, self.h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Fill {
        area: Area,
        radius: usize,
        color: Color,
    },
    /// One line, centred vertically and shortened if it is too wide.
    Text {
        area: Area,
        size: u8,
        color: Color,
        align: Align,
        text: String,
    },
}

/// Shapes in drawing order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    pub background: Color,
    pub shapes: Vec<Shape>,
}

impl Scene {
    pub fn new(background: Color) -> Self {
        Self {
            background,
            shapes: Vec::new(),
        }
    }

    pub fn fill(&mut self, area: Area, radius: usize, color: Color) {
        self.shapes.push(Shape::Fill {
            area,
            radius,
            color,
        });
    }

    pub fn text(
        &mut self,
        area: Area,
        size: u8,
        color: Color,
        align: Align,
        text: impl Into<String>,
    ) {
        self.shapes.push(Shape::Text {
            area,
            size,
            color,
            align,
            text: text.into(),
        });
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.shapes.iter().filter_map(|shape| match shape {
            Shape::Text { text, .. } => Some(text.as_str()),
            Shape::Fill { .. } => None,
        })
    }
}
