//! Where a picture goes on a screen, by its fit, and the pixels of it that
//! show there: made once the size they show, and only what of them lies on
//! the screen, so the GPU draws them a pixel to a pixel. Everything here is
//! in the screen's own pixels, and slow for a large picture: for the
//! loader's thread.

use std::path::Path;

use serde::{Deserialize, Serialize};
use yokoso_ui::{Color, decode::Vector, picture::Picture, resample};

/// How a picture is made to fit a screen.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Fills the screen, what is too much of it cut off evenly at two sides.
    #[default]
    Cover,
    /// All of it, as large as the screen takes: the color at two sides.
    Contain,
    /// Fills the screen, pulled out of its shape where it must be.
    Stretch,
    /// In the middle at its own size, a pixel of it to a pixel of the screen.
    Center,
    /// At its own size from the top left corner, again and again.
    Tile,
}

impl Fit {
    pub fn word(self) -> &'static str {
        match self {
            Fit::Cover => "cover",
            Fit::Contain => "contain",
            Fit::Stretch => "stretch",
            Fit::Center => "center",
            Fit::Tile => "tile",
        }
    }
}

/// A picture on a screen: the size it is scaled to, and where its top left
/// corner goes, off the screen where it is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub size: (u32, u32),
    pub at: (i32, i32),
}

/// Where a picture `own` large goes on a `screen`.
pub fn place(own: (f32, f32), screen: (u32, u32), fit: Fit) -> Placed {
    let (w, h) = (own.0.max(1e-3), own.1.max(1e-3));
    let (wide, tall) = (screen.0 as f32, screen.1 as f32);
    let whole = |v: f32| v.round().max(1.0) as u32;
    let size = match fit {
        // Never a pixel short of the screen, nor one past it.
        Fit::Cover => {
            let scale = (wide / w).max(tall / h);
            (whole(w * scale).max(screen.0), whole(h * scale).max(screen.1))
        }
        Fit::Contain => {
            let scale = (wide / w).min(tall / h);
            (whole(w * scale).min(screen.0), whole(h * scale).min(screen.1))
        }
        Fit::Stretch => screen,
        Fit::Center | Fit::Tile => (whole(w), whole(h)),
    };
    let middle = |screen: u32, size: u32| (screen as i32 - size as i32).div_euclid(2);
    let at = match fit {
        Fit::Tile => (0, 0),
        _ => (middle(screen.0, size.0), middle(screen.1, size.1)),
    };
    Placed { size, at }
}

/// A picture as its file has it.
pub enum Source {
    Raster(Picture),
    Vector(Box<Vector>),
}

impl Source {
    /// Reads `path`: an SVG by its name, anything else by how it begins.
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
        let svg = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"));
        if svg {
            Vector::parse(&bytes).map(|vector| Source::Vector(Box::new(vector)))
        } else {
            Picture::decode(&bytes).map(Source::Raster)
        }
    }

    /// Its own size: a raster's pixels, a drawing's units.
    pub fn size(&self) -> (f32, f32) {
        match self {
            Source::Raster(picture) => (picture.width as f32, picture.height as f32),
            Source::Vector(vector) => vector.size(),
        }
    }

    /// What of it, made `size` large, lies in the `part` of that: x, y,
    /// width and height. Its own pixels as they are where the size is its
    /// own.
    fn part(&self, size: (u32, u32), part: (u32, u32, u32, u32)) -> Result<Picture, String> {
        match self {
            Source::Raster(picture) if (picture.width, picture.height) == size => cut(picture, part),
            Source::Raster(picture) => resample::scaled(picture, size, part),
            Source::Vector(vector) => return vector.draw(size, part),
        }
        .ok_or_else(|| "nothing of it shows".into())
    }
}

/// What shows of a picture on a screen.
#[derive(Clone, Debug)]
pub struct Made {
    /// The pixels that show, none see-through.
    pub picture: Picture,
    /// Where on the screen their top left corner goes.
    pub at: (u32, u32),
    /// The picture's own size, rounded to whole pixels.
    pub own: (u32, u32),
    /// It had see-through parts, with the color put behind them: another
    /// color makes another picture.
    pub flattened: bool,
}

/// `source` as it shows on a `screen` by `fit`, `color` behind what of it is
/// see-through.
pub fn make(source: &Source, screen: (u32, u32), fit: Fit, color: Color) -> Result<Made, String> {
    if screen.0 == 0 || screen.1 == 0 {
        return Err("a screen of no size".into());
    }
    let own = source.size();
    let placed = place(own, screen, fit);
    let (at, picture) = match fit {
        // One tile, no more of it than the screen takes, then again and again.
        Fit::Tile => {
            let (width, height) = (placed.size.0.min(screen.0), placed.size.1.min(screen.1));
            let tile = source.part(placed.size, (0, 0, width, height))?;
            let pixels = tiled(&tile, screen);
            ((0, 0), Picture::from_rgba(screen.0, screen.1, pixels))
        }
        // What of it lies on the screen, and only that.
        _ => {
            let (left, top) = (placed.at.0.max(0), placed.at.1.max(0));
            let right = (placed.at.0 + placed.size.0 as i32).min(screen.0 as i32);
            let bottom = (placed.at.1 + placed.size.1 as i32).min(screen.1 as i32);
            let part = (
                (left - placed.at.0) as u32,
                (top - placed.at.1) as u32,
                (right - left).max(0) as u32,
                (bottom - top).max(0) as u32,
            );
            ((left as u32, top as u32), Some(source.part(placed.size, part)?))
        }
    };
    let mut picture = picture.ok_or("nothing of it shows")?;
    let flattened = picture.pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 255);
    if flattened {
        let mut pixels = picture.pixels.to_vec();
        flatten(&mut pixels, color);
        picture = Picture::from_rgba(picture.width, picture.height, pixels).ok_or("nothing of it shows")?;
    }
    Ok(Made {
        picture,
        at,
        own: (own.0.round().max(1.0) as u32, own.1.round().max(1.0) as u32),
        flattened,
    })
}

/// The `part` of `picture`, x, y, width and height, as it is: the picture
/// itself where that is all of it.
fn cut(picture: &Picture, part: (u32, u32, u32, u32)) -> Option<Picture> {
    let (x, y, width, height) = part;
    if (x, y, width, height) == (0, 0, picture.width, picture.height) {
        return Some(picture.clone());
    }
    if x + width > picture.width || y + height > picture.height {
        return None;
    }
    let stride = picture.width as usize * 4;
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in y as usize..(y + height) as usize {
        let start = row * stride + x as usize * 4;
        pixels.extend_from_slice(&picture.pixels[start..start + width as usize * 4]);
    }
    Picture::from_rgba(width, height, pixels)
}

/// `picture` again and again from the top left corner, a `screen` full.
fn tiled(picture: &Picture, screen: (u32, u32)) -> Vec<u8> {
    let (wide, tall) = (screen.0 as usize, screen.1 as usize);
    let (width, height) = (picture.width as usize, picture.height as usize);
    let mut pixels = Vec::with_capacity(wide * tall * 4);
    for y in 0..tall {
        let row = &picture.pixels[(y % height) * width * 4..][..width * 4];
        let mut x = 0;
        while x < wide {
            let run = width.min(wide - x);
            pixels.extend_from_slice(&row[..run * 4]);
            x += run;
        }
    }
    pixels
}

/// Puts `color` behind what of premultiplied `pixels` is see-through.
fn flatten(pixels: &mut [u8], color: Color) {
    let behind = color.0.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u32);
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 255 {
            continue;
        }
        for (channel, behind) in pixel[..3].iter_mut().zip(behind) {
            *channel = (u32::from(*channel) + (behind * (255 - alpha) + 127) / 255).min(255) as u8;
        }
        pixel[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const YELLOW: [u8; 4] = [255, 255, 0, 255];
    const GREY: Color = Color([0.5, 0.5, 0.5, 1.0]);

    /// `width` by `height`, a quarter each of red, green, blue and yellow:
    /// the top two, then the bottom two.
    fn quarters(width: u32, height: u32) -> Source {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&match (x < width / 2, y < height / 2) {
                    (true, true) => RED,
                    (false, true) => GREEN,
                    (true, false) => BLUE,
                    (false, false) => YELLOW,
                });
            }
        }
        Source::Raster(Picture::from_rgba(width, height, pixels).unwrap())
    }

    fn pixel(made: &Made, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * made.picture.width + x) * 4) as usize;
        [0, 1, 2, 3].map(|channel| made.picture.pixels[at + channel])
    }

    /// Alike but for what scaling does to the last bit.
    fn near(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2)
    }

    #[test]
    fn each_fit_puts_a_wide_picture_where_it_goes_on_a_screen() {
        // 400 by 200 on 1400 by 900: wider than the screen is.
        let on = |fit| place((400.0, 200.0), (1400, 900), fit);
        let placed = |w, h, x, y| Placed {
            size: (w, h),
            at: (x, y),
        };
        assert_eq!(on(Fit::Cover), placed(1800, 900, -200, 0));
        assert_eq!(on(Fit::Contain), placed(1400, 700, 0, 100));
        assert_eq!(on(Fit::Stretch), placed(1400, 900, 0, 0));
        assert_eq!(on(Fit::Center), placed(400, 200, 500, 350));
        assert_eq!(on(Fit::Tile), placed(400, 200, 0, 0));
    }

    #[test]
    fn a_tall_picture_and_one_larger_than_the_screen_go_the_other_way() {
        let on = |own, fit| place(own, (1400, 900), fit);
        // Taller than the screen is: cut at the top and bottom, or the
        // color at the sides.
        assert_eq!(on((100.0, 200.0), Fit::Cover).size, (1400, 2800));
        assert_eq!(on((100.0, 200.0), Fit::Cover).at, (0, -950));
        assert_eq!(on((100.0, 200.0), Fit::Contain).size, (450, 900));
        assert_eq!(on((100.0, 200.0), Fit::Contain).at, (475, 0));
        // Larger than the screen, in its middle: cut all around.
        assert_eq!(on((2000.0, 1000.0), Fit::Center).at, (-300, -50));
        // A size that does not divide: never a pixel short of the screen.
        let odd = place((3.0, 2.0), (1000, 667), Fit::Cover);
        assert!(odd.size.0 >= 1000 && odd.size.1 >= 667, "{odd:?}");
        let odd = place((3.0, 2.0), (1000, 667), Fit::Contain);
        assert!(odd.size.0 <= 1000 && odd.size.1 <= 667, "{odd:?}");
    }

    #[test]
    fn cover_fills_the_screen_and_cuts_what_is_too_much() {
        // 8 by 4 on 4 by 4: the middle half of it shows, all four colors.
        let made = make(&quarters(8, 4), (4, 4), Fit::Cover, GREY).unwrap();
        assert_eq!((made.picture.width, made.picture.height, made.at), (4, 4, (0, 0)));
        assert_eq!(
            [
                pixel(&made, 0, 0),
                pixel(&made, 3, 0),
                pixel(&made, 0, 3),
                pixel(&made, 3, 3)
            ],
            [RED, GREEN, BLUE, YELLOW]
        );
        assert_eq!(made.own, (8, 4));
        assert!(!made.flattened);
    }

    #[test]
    fn contain_and_center_leave_the_screen_around_them_to_the_color() {
        // 8 by 4 on 16 by 16: twice as large, across the middle.
        let made = make(&quarters(8, 4), (16, 16), Fit::Contain, GREY).unwrap();
        assert_eq!((made.picture.width, made.picture.height, made.at), (16, 8, (0, 4)));
        assert!(near(pixel(&made, 1, 0), RED) && near(pixel(&made, 14, 7), YELLOW));
        // At its own size, in the middle.
        let made = make(&quarters(8, 4), (16, 16), Fit::Center, GREY).unwrap();
        assert_eq!((made.picture.width, made.picture.height, made.at), (8, 4, (4, 6)));
        assert_eq!([pixel(&made, 0, 0), pixel(&made, 7, 3)], [RED, YELLOW]);
        // Larger than the screen: only its middle, the green and yellow
        // halves cut away with the rest.
        let made = make(&quarters(8, 4), (2, 2), Fit::Center, GREY).unwrap();
        assert_eq!((made.picture.width, made.picture.height, made.at), (2, 2, (0, 0)));
        assert_eq!(
            [
                pixel(&made, 0, 0),
                pixel(&made, 1, 0),
                pixel(&made, 0, 1),
                pixel(&made, 1, 1)
            ],
            [RED, GREEN, BLUE, YELLOW]
        );
    }

    #[test]
    fn stretch_fills_the_screen_out_of_shape() {
        let made = make(&quarters(8, 4), (4, 8), Fit::Stretch, GREY).unwrap();
        assert_eq!((made.picture.width, made.picture.height, made.at), (4, 8, (0, 0)));
        assert!(near(pixel(&made, 0, 0), RED) && near(pixel(&made, 3, 0), GREEN));
        assert!(near(pixel(&made, 0, 7), BLUE) && near(pixel(&made, 3, 7), YELLOW));
    }

    #[test]
    fn tile_repeats_from_the_top_left_corner_and_cuts_the_last() {
        // 4 by 2 on 10 by 5: two and a half across, two and a half down.
        let made = make(&quarters(4, 2), (10, 5), Fit::Tile, GREY).unwrap();
        assert_eq!((made.picture.width, made.picture.height, made.at), (10, 5, (0, 0)));
        assert_eq!(
            [0, 2, 4, 6, 8, 9].map(|x| pixel(&made, x, 0)),
            [RED, GREEN, RED, GREEN, RED, RED]
        );
        assert_eq!([0, 1, 2, 3, 4].map(|y| pixel(&made, 0, y)), [RED, BLUE, RED, BLUE, RED]);
        assert_eq!(pixel(&made, 7, 3), YELLOW);
    }

    #[test]
    fn what_is_see_through_gets_the_color_behind_it() {
        // Clear, half white, opaque red.
        let pixels = [[0, 0, 0, 0], [128, 128, 128, 128], RED].concat();
        let source = Source::Raster(Picture::from_rgba(3, 1, pixels).unwrap());
        let made = make(&source, (3, 1), Fit::Center, Color::rgb(0.0, 0.0, 1.0)).unwrap();
        assert!(made.flattened);
        assert_eq!(
            [pixel(&made, 0, 0), pixel(&made, 1, 0), pixel(&made, 2, 0)],
            [BLUE, [128, 128, 255, 255], RED]
        );
    }

    #[test]
    fn a_drawing_is_drawn_at_the_size_it_shows() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 4"><rect width="4" height="4" fill="#f00"/><rect x="4" width="4" height="4" fill="#00f"/></svg>"##;
        let source = Source::Vector(Box::new(Vector::parse(svg).unwrap()));
        assert_eq!(source.size(), (8.0, 4.0));
        // Covering 100 by 100: 200 by 100 of it drawn, its middle cut out,
        // the edge between its halves as sharp as one drawn that large.
        let made = make(&source, (100, 100), Fit::Cover, GREY).unwrap();
        assert_eq!((made.picture.width, made.picture.height), (100, 100));
        assert_eq!([pixel(&made, 49, 50), pixel(&made, 50, 50)], [RED, BLUE]);
    }

    #[test]
    fn a_file_is_read_by_what_it_is_and_one_that_is_none_says_why() {
        let dir = std::env::temp_dir().join(format!("yokoso-fit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let svg = dir.join("a.SVG");
        std::fs::write(
            &svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2"/>"#,
        )
        .unwrap();
        assert_eq!(Source::read(&svg).unwrap().size(), (3.0, 2.0));
        let text = dir.join("a.png");
        std::fs::write(&text, "not a picture").unwrap();
        assert!(Source::read(&text).is_err_and(|error| error.contains("not a PNG")));
        assert!(Source::read(&dir.join("none.png")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
