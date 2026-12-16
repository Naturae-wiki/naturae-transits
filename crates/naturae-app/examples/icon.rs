//! Draws the app icon and the menu-bar template images from the brand mark.
//!
//!   cargo run --release -p naturae-app --example icon -- OUT_DIR
//!
//! The circles are the ones the window draws (`mark::at_rest`, read from
//! assets/mark.svg), filled here by a small rasteriser of its own, so no
//! SVG renderer has to be installed. It writes, into OUT_DIR:
//!
//! - `icon.iconset/`: the ten PNGs `iconutil` packs into an `.icns`, each
//!   drawn at its own size (not scaled down from the largest);
//! - `tray-template.png` and `tray-template@2x.png`: the mark in black
//!   with transparency, 18 and 36 pixels, for the menu bar;
//! - `preview.png`: the icon at 1024, 128 and 32 pixels on one sheet.
//!
//! tools/package/icon.sh runs it and copies the results to assets/icon/.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use naturae_app::mark::{self, Disc};
use naturae_app::style::NIGHT;

/// Apple's icon grid on a 1024 canvas: a rounded square of 824 with a
/// corner radius of 185.4, centred.
const GRID: f32 = 1024.0;
const PLATE: f32 = 824.0;
const PLATE_RADIUS: f32 = 185.4;
/// Side of the mark's 64-unit box on that canvas.
const MARK: f32 = 660.0;
/// A dot is never drawn smaller than this radius, in pixels, so the small
/// sizes keep a cloud around the core instead of losing the dots.
const SMALLEST_DOT: f32 = 0.5;

type Rgb = [f32; 3];

/// A picture with premultiplied colour.
struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Canvas {
            width,
            height,
            pixels: vec![[0.0; 4]; width * height],
        }
    }

    fn blend(&mut self, x: usize, y: usize, rgb: Rgb, alpha: f32) {
        let p = &mut self.pixels[y * self.width + x];
        for (c, value) in rgb.iter().enumerate() {
            p[c] = value * alpha + p[c] * (1.0 - alpha);
        }
        p[3] = alpha + p[3] * (1.0 - alpha);
    }

    fn fill(&mut self, rgb: Rgb) {
        self.pixels.fill([rgb[0], rgb[1], rgb[2], 1.0]);
    }

    /// A filled circle; each pixel's share is counted on a 4 x 4 grid.
    fn disc(&mut self, cx: f32, cy: f32, r: f32, rgb: Rgb, opacity: f32) {
        let first = |v: f32| (v - r).floor().max(0.0) as usize;
        let last = |v: f32, limit: usize| ((v + r).ceil().max(0.0) as usize).min(limit);
        for y in first(cy)..last(cy, self.height) {
            for x in first(cx)..last(cx, self.width) {
                let mut inside = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let dx = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
                        let dy = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
                        if dx * dx + dy * dy <= r * r {
                            inside += 1;
                        }
                    }
                }
                if inside > 0 {
                    self.blend(x, y, rgb, opacity * inside as f32 / 16.0);
                }
            }
        }
    }

    /// A filled square with round corners, edges smoothed over one pixel.
    fn plate(&mut self, left: f32, top: f32, side: f32, radius: f32, rgb: Rgb) {
        let half = side / 2.0;
        let (cx, cy) = (left + half, top + half);
        for y in 0..self.height {
            for x in 0..self.width {
                let qx = (x as f32 + 0.5 - cx).abs() - (half - radius);
                let qy = (y as f32 + 0.5 - cy).abs() - (half - radius);
                let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                let cover = (0.5 - outside).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, rgb, cover);
                }
            }
        }
    }

    fn paste(&mut self, other: &Canvas, left: usize, top: usize) {
        for y in 0..other.height {
            for x in 0..other.width {
                let [r, g, b, a] = other.pixels[y * other.width + x];
                if a > 0.0 {
                    // Already premultiplied: undo it for `blend`.
                    self.blend(left + x, top + y, [r / a, g / a, b / a], a);
                }
            }
        }
    }

    fn save(&self, path: &Path) {
        let mut bytes = Vec::with_capacity(self.pixels.len() * 4);
        for [r, g, b, a] in &self.pixels {
            for c in [r, g, b] {
                let straight = if *a > 0.0 { c / a } else { 0.0 };
                bytes.push((straight.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            bytes.push((a.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        let file = File::create(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut encoder =
            png::Encoder::new(BufWriter::new(file), self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("PNG header");
        writer.write_image_data(&bytes).expect("PNG data");
    }
}

fn rgb(color: iced::Color) -> Rgb {
    [color.r, color.g, color.b]
}

/// The mark's circles on `canvas`, its 64-unit box `side` pixels wide with
/// its corner at (`left`, `top`). `dots` colours the dots; `core` replaces
/// the core's own colours when given (the template images are one colour).
fn draw_mark(canvas: &mut Canvas, left: f32, top: f32, side: f32, dots: Rgb, core: Option<Rgb>) {
    let unit = side / 64.0;
    for Disc {
        x,
        y,
        r,
        color,
        opacity,
    } in mark::at_rest()
    {
        let (paint, radius) = match color {
            Some(own) => (core.unwrap_or(rgb(own)), r * unit),
            None => (dots, (r * unit).max(SMALLEST_DOT)),
        };
        canvas.disc(left + x * unit, top + y * unit, radius, paint, opacity);
    }
}

/// The app icon, `size` pixels wide: the mark as the night theme shows it
/// (the sidebar's colours) on a plate of the night background.
fn icon(size: usize) -> Canvas {
    let scale = size as f32 / GRID;
    let mut canvas = Canvas::new(size, size);
    let inset = (GRID - PLATE) / 2.0 * scale;
    canvas.plate(
        inset,
        inset,
        PLATE * scale,
        PLATE_RADIUS * scale,
        rgb(NIGHT.bg),
    );
    let corner = (GRID - MARK) / 2.0 * scale;
    draw_mark(
        &mut canvas,
        corner,
        corner,
        MARK * scale,
        rgb(NIGHT.strong),
        None,
    );
    canvas
}

/// The mark alone, black with transparency: macOS colours a template image
/// itself.
fn template(size: usize) -> Canvas {
    let mut canvas = Canvas::new(size, size);
    let black = [0.0; 3];
    draw_mark(&mut canvas, 0.0, 0.0, size as f32, black, Some(black));
    canvas
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: icon OUT_DIR");
        std::process::exit(2);
    });
    let out = Path::new(&out);
    let iconset = out.join("icon.iconset");
    fs::create_dir_all(&iconset).expect("the output folder");

    for points in [16, 32, 128, 256, 512] {
        icon(points).save(&iconset.join(format!("icon_{points}x{points}.png")));
        icon(points * 2).save(&iconset.join(format!("icon_{points}x{points}@2x.png")));
    }
    template(18).save(&out.join("tray-template.png"));
    template(36).save(&out.join("tray-template@2x.png"));

    let mut sheet = Canvas::new(1232, 1064);
    sheet.fill([0.82, 0.83, 0.85]);
    sheet.paste(&icon(1024), 20, 20);
    sheet.paste(&icon(128), 1074, 120);
    sheet.paste(&icon(32), 1122, 288);
    sheet.save(&out.join("preview.png"));
}
