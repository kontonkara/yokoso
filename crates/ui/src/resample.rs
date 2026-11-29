//! A picture made another size, well and fast: its rows first, then its
//! columns, each new pixel a weighted mean of the old ones it lies over. As
//! many as it covers where the picture is made smaller, so nothing thin is
//! lost; the nearest four where it is made larger. Only the part asked for
//! is made: a picture that covers a screen is not scaled where it is cut.
//!
//! Slow enough for a large picture to belong on a thread, though many
//! times faster than drawing it scaled.

use crate::picture::Picture;

/// Catmull-Rom's curve: through the pixels themselves, sharp, no blur where
/// the size stays.
fn kernel(x: f32) -> f32 {
    let x = x.abs();
    if x < 1.0 {
        (1.5 * x - 2.5) * x * x + 1.0
    } else if x < 2.0 {
        ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
    } else {
        0.0
    }
}

/// What each new pixel along one side is made of: the first old pixel, and
/// `each` weights from there on, summing to one.
struct Taps {
    starts: Vec<usize>,
    weights: Vec<f32>,
    each: usize,
}

/// The taps for `count` new pixels from `first` on, of the `new` that `old`
/// pixels are made into. Past either end the last old pixel counts again.
fn taps(old: u32, new: u32, first: u32, count: u32) -> Taps {
    let scale = new as f32 / old as f32;
    // How many old pixels a new one covers, made smaller.
    let spread = (1.0 / scale).max(1.0);
    let reach = 2.0 * spread;
    let each = (2.0 * reach).ceil() as usize + 1;
    let last = i64::from(old) - 1;
    let mut starts = Vec::with_capacity(count as usize);
    let mut weights = vec![0.0; count as usize * each];
    for (index, own) in weights.chunks_exact_mut(each).enumerate() {
        // Where the new pixel's middle is among the old ones.
        let middle = (first as f32 + index as f32 + 0.5) / scale - 0.5;
        let from = (middle - reach).ceil() as i64;
        let start = from.clamp(0, last);
        for tap in 0..each as i64 {
            let at = from + tap;
            let weight = kernel((at as f32 - middle) / spread);
            own[(at.clamp(0, last) - start) as usize] += weight;
        }
        let sum: f32 = own.iter().sum();
        if sum.abs() > 1e-6 {
            own.iter_mut().for_each(|weight| *weight /= sum);
        }
        starts.push(start as usize);
    }
    Taps { starts, weights, each }
}

/// What of `picture`, made `size` large, lies in the part of it `width` by
/// `height` at `x`, `y`: premultiplied RGBA as it is. None for a part
/// that is empty or not all inside.
pub fn scaled(picture: &Picture, size: (u32, u32), part: (u32, u32, u32, u32)) -> Option<Picture> {
    let (x, y, width, height) = part;
    if width == 0 || height == 0 || x + width > size.0 || y + height > size.1 {
        return None;
    }
    let (old_w, old_h) = (picture.width as usize, picture.height as usize);
    let across = taps(picture.width, size.0, x, width);
    let down = taps(picture.height, size.1, y, height);
    let (wide, tall) = (width as usize, height as usize);
    // The old rows the part is made of, and no others.
    let top = down.starts.iter().copied().min().unwrap_or(0);
    let bottom = down
        .starts
        .iter()
        .map(|start| (start + down.each).min(old_h))
        .max()
        .unwrap_or(old_h);
    let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    // Rows: each old row made as wide as the part.
    let mut rows = vec![0u8; wide * (bottom - top) * 4];
    for (row, made) in rows.chunks_exact_mut(wide * 4).enumerate() {
        let old = &picture.pixels[(top + row) * old_w * 4..][..old_w * 4];
        for (index, pixel) in made.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let weights = &across.weights[index * across.each..][..across.each];
            let mut sum = [0.0f32; 4];
            for (tap, weight) in weights.iter().enumerate() {
                let at = (across.starts[index] + tap).min(old_w - 1) * 4;
                for (sum, value) in sum.iter_mut().zip(&old[at..at + 4]) {
                    *sum += weight * f32::from(*value);
                }
            }
            *pixel = sum.map(byte);
        }
    }
    // Columns: each new row out of the rows it lies over, a whole row at
    // a time.
    let mut pixels = Vec::with_capacity(wide * tall * 4);
    let mut sums = vec![0.0f32; wide * 4];
    for index in 0..tall {
        sums.fill(0.0);
        let weights = &down.weights[index * down.each..][..down.each];
        for (tap, weight) in weights.iter().enumerate() {
            if *weight == 0.0 {
                continue;
            }
            let at = (down.starts[index] + tap).min(old_h - 1) - top;
            let row = &rows[at * wide * 4..][..wide * 4];
            for (sum, value) in sums.iter_mut().zip(row) {
                *sum += weight * f32::from(*value);
            }
        }
        pixels.extend(sums.iter().map(|sum| byte(*sum)));
    }
    Picture::from_rgba(width, height, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `width` by `height`, each pixel what `color` says of its place.
    fn picture(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Picture {
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| color(x, y))
            .collect();
        Picture::from_rgba(width, height, pixels).unwrap()
    }

    fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * picture.width + x) * 4) as usize;
        [0, 1, 2, 3].map(|channel| picture.pixels[at + channel])
    }

    #[test]
    fn the_same_size_is_the_same_picture() {
        let old = picture(5, 3, |x, y| [x as u8 * 50, y as u8 * 80, 7, 255]);
        let new = scaled(&old, (5, 3), (0, 0, 5, 3)).unwrap();
        assert_eq!(new.pixels, old.pixels);
    }

    #[test]
    fn one_color_stays_that_color_at_any_size() {
        let old = picture(7, 5, |_, _| [200, 100, 50, 255]);
        for size in [(3, 2), (7, 5), (20, 31), (1, 1)] {
            let new = scaled(&old, size, (0, 0, size.0, size.1)).unwrap();
            assert!(
                new.pixels.as_chunks::<4>().0.iter().all(|p| *p == [200, 100, 50, 255]),
                "{size:?}"
            );
        }
    }

    #[test]
    fn made_larger_each_half_keeps_its_color_and_the_edge_stays_in_the_middle() {
        // Black then white, 4 wide: 16 wide, the edge between 7 and 8.
        let old = picture(4, 2, |x, _| if x < 2 { [0, 0, 0, 255] } else { [255; 4] });
        let new = scaled(&old, (16, 8), (0, 0, 16, 8)).unwrap();
        assert_eq!((new.width, new.height), (16, 8));
        assert_eq!([pixel(&new, 0, 0), pixel(&new, 2, 7)], [[0, 0, 0, 255]; 2]);
        assert_eq!([pixel(&new, 15, 0), pixel(&new, 13, 7)], [[255; 4]; 2]);
        assert!(pixel(&new, 7, 4)[0] < 128 && pixel(&new, 8, 4)[0] > 127);
        // As dark on one side of the edge as it is light on the other.
        assert_eq!(pixel(&new, 7, 4)[0], 255 - pixel(&new, 8, 4)[0]);
    }

    #[test]
    fn made_smaller_every_pixel_under_a_new_one_counts() {
        // Stripes a pixel wide, black and white: grey, an eighth the size,
        // not one of the two as taking the nearest pixel would give.
        let old = picture(64, 64, |x, _| if x % 2 == 0 { [0, 0, 0, 255] } else { [255; 4] });
        let new = scaled(&old, (8, 8), (0, 0, 8, 8)).unwrap();
        for x in 1..7 {
            let grey = pixel(&new, x, 4)[0];
            assert!((120..=135).contains(&grey), "{x}: {grey}");
        }
    }

    #[test]
    fn a_part_is_that_part_of_the_whole() {
        let old = picture(40, 30, |x, y| [(x * 6) as u8, (y * 8) as u8, ((x + y) * 3) as u8, 255]);
        let whole = scaled(&old, (100, 90), (0, 0, 100, 90)).unwrap();
        let part = scaled(&old, (100, 90), (30, 20, 50, 40)).unwrap();
        assert_eq!((part.width, part.height), (50, 40));
        for (x, y) in [(0, 0), (49, 39), (25, 13), (7, 30)] {
            assert_eq!(pixel(&part, x, y), pixel(&whole, x + 30, y + 20), "{x} {y}");
        }
        // Past the picture, or of no size: none.
        assert!(scaled(&old, (100, 90), (60, 0, 50, 40)).is_none());
        assert!(scaled(&old, (100, 90), (0, 0, 0, 40)).is_none());
    }

    #[test]
    fn what_is_clear_stays_clear_and_a_picture_of_one_pixel_fills_any_size() {
        let old = picture(3, 3, |_, _| [0; 4]);
        let new = scaled(&old, (9, 2), (0, 0, 9, 2)).unwrap();
        assert!(new.pixels.iter().all(|byte| *byte == 0));
        let old = picture(1, 1, |_, _| [10, 20, 30, 255]);
        let new = scaled(&old, (4, 4), (1, 1, 2, 2)).unwrap();
        assert_eq!(pixel(&new, 1, 1), [10, 20, 30, 255]);
    }
}
