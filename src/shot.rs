//! Draws the interface into memory and writes a PNG, so the look can be checked and tuned
//! without opening a window or owning a display.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use cpui::{Context, Offscreen, Theme};

use crate::app::Kito;

/// What `--shot` was asked for.
pub struct Shot {
    pub path: String,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub light: bool,
}

impl Shot {
    /// Reads `--shot <path>`, `--size WxH`, `--scale <factor>` and `--light` out of the arguments.
    /// Returns `None` when `--shot` is absent, leaving the window to open as usual.
    pub fn from_args(args: &[String]) -> Result<Option<Shot>, Box<dyn Error>> {
        let Some(path) = value(args, "--shot") else {
            return Ok(None);
        };
        let (width, height) = match value(args, "--size") {
            Some(size) => {
                let (w, h) = size
                    .split_once(['x', 'X'])
                    .ok_or("--size wants WIDTHxHEIGHT, such as 1180x760")?;
                (w.parse()?, h.parse()?)
            }
            None => (1180.0, 760.0),
        };
        let scale = match value(args, "--scale") {
            Some(scale) => scale.parse()?,
            None => 2.0,
        };
        Ok(Some(Shot {
            path,
            width,
            height,
            scale,
            light: args.iter().any(|arg| arg == "--light"),
        }))
    }

    /// Renders two frames — the first pass only declares the layout — and writes the second.
    pub fn render(self) -> Result<(), Box<dyn Error>> {
        let mut target = Offscreen::new(self.width, self.height, self.scale)?;
        let theme = if self.light {
            Theme::light()
        } else {
            Theme::dark()
        };
        let mut ctx = Context::new(theme);
        let mut app = Kito::new();
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);

        let snapshot = target.snapshot();
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(&self.path)?),
            snapshot.width,
            snapshot.height,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        let mut rgba = Vec::with_capacity(snapshot.pixels.len() * 4);
        for pixel in &snapshot.pixels {
            // 0xAARRGGBB, as the renderer hands them out.
            rgba.extend_from_slice(&[
                (pixel >> 16) as u8,
                (pixel >> 8) as u8,
                *pixel as u8,
                (pixel >> 24) as u8,
            ]);
        }
        writer.write_image_data(&rgba)?;
        println!(
            "{}  {}x{} @{:.0}x",
            self.path, snapshot.width, snapshot.height, self.scale
        );
        Ok(())
    }
}

fn value(args: &[String], flag: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == flag {
            return iter.next().cloned();
        }
        if let Some(rest) = arg
            .strip_prefix(flag)
            .and_then(|rest| rest.strip_prefix('='))
        {
            return Some(rest.to_string());
        }
    }
    None
}
