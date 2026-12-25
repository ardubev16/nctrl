//! Draws a [`Scene`] into a framebuffer laid out like the ones of the 3DS.

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};

use crate::scene::{Align, Color, HEIGHT, Scene, Shape};

/// Nunito Bold, reduced to ASCII.
const FONT: &[u8] = include_bytes!("../font/Nunito-Bold.ttf");
/// Height of capital letters relative to the font size.
const CAPITALS: f32 = 0.705;

pub struct Painter {
    font: Font,
    /// Outlines are slow to draw on the 3DS, so every glyph is drawn once.
    glyphs: HashMap<(char, u8), (Metrics, Vec<u8>)>,
}

impl Default for Painter {
    fn default() -> Self {
        let font = Font::from_bytes(FONT, FontSettings::default()).expect("the font is valid");
        Self {
            font,
            glyphs: HashMap::new(),
        }
    }
}

impl Painter {
    /// `frame` holds RGB565 pixels, column by column from the left, each from bottom to top.
    pub fn paint(&mut self, scene: &Scene, frame: &mut [u16]) {
        frame.fill(rgb565(scene.background));
        for shape in &scene.shapes {
            match shape {
                Shape::Fill {
                    area,
                    radius,
                    color,
                } => {
                    let radius = (*radius).min(area.w / 2).min(area.h / 2) as f32;
                    for column in 0..area.w {
                        let middle = column as f32 + 0.5;
                        let into_corner = (radius - middle)
                            .max(middle - (area.w as f32 - radius))
                            .max(0.0);
                        let inset = radius - (radius * radius - into_corner * into_corner).sqrt();
                        fill_column(frame, area.x + column, (area.y, area.h), inset, *color);
                    }
                }
                Shape::Text {
                    area,
                    size,
                    color,
                    align,
                    text,
                } => {
                    let text = self.shorten(text, *size, area.w);
                    let left = area.w as f32 - self.width(&text, *size);
                    let mut x = area.x as f32
                        + match align {
                            Align::Left => 0.0,
                            Align::Center => left / 2.0,
                            Align::Right => left,
                        };
                    let baseline =
                        area.y as f32 + (area.h as f32 + CAPITALS * f32::from(*size)).round() / 2.0;
                    for c in text.chars() {
                        let (metrics, coverage) = self.glyph(c, *size);
                        let (x0, y0) = (
                            x.round() as i32 + metrics.xmin,
                            baseline as i32 - metrics.ymin - metrics.height as i32,
                        );
                        for (i, alpha) in coverage.iter().enumerate().filter(|(_, a)| **a > 0) {
                            let (dx, dy) = (i % metrics.width, i / metrics.width);
                            blend(frame, x0 + dx as i32, y0 + dy as i32, *color, *alpha);
                        }
                        x += metrics.advance_width;
                    }
                }
            }
        }
    }

    fn glyph(&mut self, c: char, size: u8) -> &(Metrics, Vec<u8>) {
        self.glyphs
            .entry((c, size))
            .or_insert_with(|| self.font.rasterize(c, size.into()))
    }

    fn width(&mut self, text: &str, size: u8) -> f32 {
        text.chars()
            .map(|c| self.glyph(c, size).0.advance_width)
            .sum()
    }

    pub(crate) fn shorten(&mut self, text: &str, size: u8, width: usize) -> String {
        let mut out = text.to_owned();
        while self.width(&out, size) > width as f32 {
            let kept = out.trim_end_matches("...").chars();
            let count = kept.clone().count();
            if count == 0 {
                return String::new();
            }
            out = kept.take(count - 1).chain("...".chars()).collect();
        }
        out
    }
}

fn rgb565(Color(r, g, b): Color) -> u16 {
    u16::from(r >> 3) << 11 | u16::from(g >> 2) << 5 | u16::from(b >> 3)
}

/// Fills a column of a shape, softening the ends that `inset` leaves between two pixels.
fn fill_column(frame: &mut [u16], x: usize, (y, height): (usize, usize), inset: f32, color: Color) {
    let whole = inset.ceil() as usize;
    let (top, bottom) = (y + whole, (y + height).saturating_sub(whole).min(HEIGHT));
    if top < bottom
        && let Some(column) = frame.get_mut(x * HEIGHT..(x + 1) * HEIGHT)
    {
        column[HEIGHT - bottom..HEIGHT - top].fill(rgb565(color));
    }
    let edge = ((whole as f32 - inset) * 255.0) as u8;
    if edge > 0 {
        blend(frame, x as i32, top as i32 - 1, color, edge);
        blend(frame, x as i32, (y + height - whole) as i32, color, edge);
    }
}

fn blend(frame: &mut [u16], x: i32, y: i32, color: Color, alpha: u8) {
    if !(0..HEIGHT as i32).contains(&y) || x < 0 {
        return;
    }
    let Some(pixel) = frame.get_mut(x as usize * HEIGHT + HEIGHT - 1 - y as usize) else {
        return;
    };
    let mix = |old: u16, new: u16| {
        let (old, new, alpha) = (u32::from(old), u32::from(new), u32::from(alpha));
        ((old * (255 - alpha) + new * alpha) / 255) as u16
    };
    let (old, new) = (*pixel, rgb565(color));
    *pixel = mix(old >> 11, new >> 11) << 11
        | mix(old >> 5 & 0x3F, new >> 5 & 0x3F) << 5
        | mix(old & 0x1F, new & 0x1F);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Area, TOP_WIDTH};

    const WHITE: Color = Color(255, 255, 255);

    fn paint(scene: &Scene) -> Vec<u16> {
        let mut frame = vec![0; TOP_WIDTH * HEIGHT];
        Painter::default().paint(scene, &mut frame);
        frame
    }

    #[test]
    fn pixels_go_where_the_3ds_expects_them() {
        let mut scene = Scene::new(Color(0, 0, 0));
        scene.fill(Area::new(1, 0, 1, 2), 0, WHITE);
        let frame = paint(&scene);
        let lit: Vec<_> = (0..frame.len()).filter(|i| frame[*i] != 0).collect();
        assert_eq!(lit, [2 * HEIGHT - 2, 2 * HEIGHT - 1]);
    }

    #[test]
    fn nothing_is_drawn_outside_the_screen() {
        let mut scene = Scene::new(Color(0, 0, 0));
        scene.fill(Area::new(390, 230, 40, 40), 8, WHITE);
        scene.fill(Area::new(500, 300, 40, 40), 8, WHITE);
        scene.text(
            Area::new(380, 230, 90, 20),
            30,
            WHITE,
            Align::Left,
            "outside",
        );
        paint(&scene);
    }

    #[test]
    fn long_text_is_shortened() {
        let mut painter = Painter::default();
        assert_eq!(painter.shorten("short", 14, 100), "short");
        let cut = painter.shorten("a very long line of text", 14, 100);
        assert!(cut.starts_with("a very") && cut.ends_with("..."), "{cut}");
        assert!(painter.width(&cut, 14) <= 100.0);
        assert_eq!(painter.shorten("text", 14, 1), "");
    }
}
