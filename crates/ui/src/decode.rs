//! Pictures read whole out of files, whatever their size: PNG, JPEG and
//! WebP, told apart by how they begin, never by a name; and SVG, kept as
//! it is, to be drawn at the size it shows. Reading a large one takes a
//! while: on a thread of its own, never in a frame.

use crate::picture::Picture;

/// Longer than this a side, a picture is not read.
pub const LONGEST: u32 = 16384;

impl Picture {
    /// From a PNG, JPEG or WebP file's bytes, at its own size. A JPEG is
    /// turned upright, as its EXIF says it was taken.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.starts_with(b"\x89PNG") {
            png(bytes)
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            jpeg(bytes)
        } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            webp(bytes)
        } else {
            Err("not a PNG, a JPEG or a WebP".into())
        }
    }
}

/// `pixels` as a picture, where they are as many as its size says and it is
/// no longer than a picture may be.
fn made(width: u32, height: u32, pixels: Vec<u8>) -> Result<Picture, String> {
    if width > LONGEST || height > LONGEST {
        return Err(format!("{width} by {height}: longer than {LONGEST} a side"));
    }
    Picture::from_rgba(width, height, pixels).ok_or_else(|| "an empty picture".into())
}

fn png(bytes: &[u8]) -> Result<Picture, String> {
    let pixmap = resvg::tiny_skia::Pixmap::decode_png(bytes).map_err(|error| format!("a broken PNG: {error}"))?;
    made(pixmap.width(), pixmap.height(), pixmap.take())
}

fn jpeg(bytes: &[u8]) -> Result<Picture, String> {
    use zune_jpeg::{
        JpegDecoder,
        zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
    };
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(LONGEST as usize)
        .set_max_height(LONGEST as usize);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    // Opaque: straight and premultiplied are the same.
    let pixels = decoder.decode().map_err(|error| format!("a broken JPEG: {error}"))?;
    let info = decoder.info().ok_or("a JPEG of no size")?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let turn = decoder.exif().map_or(1, |exif| orientation(exif));
    let (width, height, pixels) = turned(width, height, pixels, turn);
    made(width, height, pixels)
}

fn webp(bytes: &[u8]) -> Result<Picture, String> {
    let broken = |error: image_webp::DecodingError| format!("a broken WebP: {error}");
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(broken)?;
    let (width, height) = decoder.dimensions();
    if width > LONGEST || height > LONGEST {
        return Err(format!("{width} by {height}: longer than {LONGEST} a side"));
    }
    let mut read = vec![0; decoder.output_buffer_size().ok_or("a WebP too large")?];
    decoder.read_image(&mut read).map_err(broken)?;
    let pixels = if decoder.has_alpha() {
        for pixel in read.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        read
    } else {
        read.as_chunks::<3>()
            .0
            .iter()
            .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
            .collect()
    };
    made(width, height, pixels)
}

/// How a picture is to be turned to stand upright, 1 to 8, as its EXIF
/// says, from the TIFF header on: 1, as it is, where it says nothing.
fn orientation(exif: &[u8]) -> u8 {
    let little = match exif.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return 1,
    };
    let short = |at: usize| {
        let bytes = exif.get(at..at.checked_add(2)?)?;
        let bytes = [bytes[0], bytes[1]];
        Some(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let long = |at: usize| {
        let (first, second) = (u32::from(short(at)?), u32::from(short(at + 2)?));
        Some(if little {
            second << 16 | first
        } else {
            first << 16 | second
        })
    };
    // The first directory: a count, then entries of twelve bytes, each a
    // tag, a type, a count and the value.
    let Some(directory) = long(4).map(|at| at as usize) else {
        return 1;
    };
    let entries = short(directory).unwrap_or(0) as usize;
    (0..entries)
        .map(|entry| directory + 2 + 12 * entry)
        .find(|at| short(*at) == Some(0x0112))
        .and_then(|at| short(at + 8))
        .filter(|turn| (1..=8).contains(turn))
        .map_or(1, |turn| turn as u8)
}

/// RGBA `pixels`, `width` by `height`, turned as EXIF's `turn` says: its
/// new width and height, and the pixels.
fn turned(width: u32, height: u32, pixels: Vec<u8>, turn: u8) -> (u32, u32, Vec<u8>) {
    if !(2..=8).contains(&turn) {
        return (width, height, pixels);
    }
    let (w, h) = (width as usize, height as usize);
    // From 5 on it lies on its side.
    let (new_w, new_h) = if turn >= 5 { (h, w) } else { (w, h) };
    let mut out = Vec::with_capacity(pixels.len());
    for y in 0..new_h {
        for x in 0..new_w {
            // Where the pixel that goes to x, y was.
            let (from_x, from_y) = match turn {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let at = (from_y * w + from_x) * 4;
            out.extend_from_slice(&pixels[at..at + 4]);
        }
    }
    (new_w as u32, new_h as u32, out)
}

/// An SVG read, to be drawn at any size: what scales without loss is drawn
/// at the size it shows, never stretched from another.
pub struct Vector(resvg::usvg::Tree);

impl Vector {
    pub fn parse(text: &[u8]) -> Result<Self, String> {
        resvg::usvg::Tree::from_data(text, &resvg::usvg::Options::default())
            .map(Self)
            .map_err(|error| format!("a broken SVG: {error}"))
    }

    /// Its own size, in its own units: what a pixel is at its own scale.
    pub fn size(&self) -> (f32, f32) {
        let size = self.0.size();
        (size.width(), size.height())
    }

    /// What of it, drawn `size` large, lies in the part of that `width` by
    /// `height` at `x`, `y`: only that much is drawn.
    pub fn draw(&self, size: (u32, u32), part: (u32, u32, u32, u32)) -> Result<Picture, String> {
        use resvg::tiny_skia::{Pixmap, Transform};
        let (x, y, width, height) = part;
        if width > LONGEST || height > LONGEST {
            return Err(format!("{width} by {height}: longer than {LONGEST} a side"));
        }
        let mut pixmap = Pixmap::new(width, height).ok_or("an empty picture")?;
        let (own_w, own_h) = self.size();
        let placed = Transform::from_scale(size.0 as f32 / own_w.max(1e-3), size.1 as f32 / own_h.max(1e-3))
            .post_translate(-(x as f32), -(y as f32));
        resvg::render(&self.0, placed, &mut pixmap.as_mut());
        made(width, height, pixmap.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16 by 8, its left half red, its right half blue.
    #[rustfmt::skip]
    const HALVES: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
        0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x02, 0x02, 0x02, 0x03,
        0x02, 0x02, 0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x06, 0x04, 0x04, 0x04, 0x04, 0x04, 0x08, 0x06,
        0x06, 0x05, 0x06, 0x09, 0x08, 0x0a, 0x0a, 0x09, 0x08, 0x09, 0x09, 0x0a, 0x0c, 0x0f, 0x0c, 0x0a,
        0x0b, 0x0e, 0x0b, 0x09, 0x09, 0x0d, 0x11, 0x0d, 0x0e, 0x0f, 0x10, 0x10, 0x11, 0x10, 0x0a, 0x0c,
        0x12, 0x13, 0x12, 0x10, 0x13, 0x0f, 0x10, 0x10, 0x10, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x03, 0x03,
        0x03, 0x04, 0x03, 0x04, 0x08, 0x04, 0x04, 0x08, 0x10, 0x0b, 0x09, 0x0b, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0xff, 0xc0,
        0x00, 0x11, 0x08, 0x00, 0x08, 0x00, 0x10, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
        0x01, 0xff, 0xc4, 0x00, 0x15, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0x08, 0xff, 0xc4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xc4,
        0x00, 0x15, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x09, 0x07, 0xff, 0xc4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xda, 0x00, 0x0c, 0x03,
        0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0x9d, 0x10, 0xc2, 0xa6, 0x02, 0x38, 0xc1,
        0xd1, 0xff, 0xd9, 
    ];

    /// `HALVES` with an EXIF block saying `turn`, in either byte order.
    fn halves_turned(turn: u8, little: bool) -> Vec<u8> {
        let mut tiff: Vec<u8> = if little {
            vec![
                b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, turn, 0, 0, 0,
            ]
        } else {
            vec![
                b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, turn, 0, 0,
            ]
        };
        tiff.extend_from_slice(&[0; 4]);
        let mut block = b"Exif\0\0".to_vec();
        block.extend_from_slice(&tiff);
        let mut jpeg = HALVES[..2].to_vec();
        jpeg.extend_from_slice(&[0xFF, 0xE1]);
        jpeg.extend_from_slice(&(block.len() as u16 + 2).to_be_bytes());
        jpeg.extend_from_slice(&block);
        jpeg.extend_from_slice(&HALVES[2..]);
        jpeg
    }

    fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * picture.width + x) * 4) as usize;
        [0, 1, 2, 3].map(|channel| picture.pixels[at + channel])
    }

    fn reddish(pixel: [u8; 4]) -> bool {
        pixel[0] > 200 && pixel[2] < 50 && pixel[3] == 255
    }

    fn bluish(pixel: [u8; 4]) -> bool {
        pixel[0] < 50 && pixel[2] > 200 && pixel[3] == 255
    }

    #[test]
    fn a_jpeg_is_read_whole_and_opaque() {
        let picture = Picture::decode(HALVES).unwrap();
        assert_eq!((picture.width, picture.height), (16, 8));
        assert!(reddish(pixel(&picture, 2, 4)), "{:?}", pixel(&picture, 2, 4));
        assert!(bluish(pixel(&picture, 13, 4)), "{:?}", pixel(&picture, 13, 4));
    }

    #[test]
    fn a_jpeg_is_turned_as_its_exif_says() {
        // Taken on its side, the top of the scene at its right: red, the
        // left half, comes to the top.
        for little in [true, false] {
            let picture = Picture::decode(&halves_turned(6, little)).unwrap();
            assert_eq!((picture.width, picture.height), (8, 16));
            assert!(reddish(pixel(&picture, 4, 2)) && bluish(pixel(&picture, 4, 13)));
        }
        // Upside down: red at the right.
        let picture = Picture::decode(&halves_turned(3, true)).unwrap();
        assert_eq!((picture.width, picture.height), (16, 8));
        assert!(bluish(pixel(&picture, 2, 4)) && reddish(pixel(&picture, 13, 4)));
        // A turn there is none of: as it is.
        let picture = Picture::decode(&halves_turned(9, true)).unwrap();
        assert!(reddish(pixel(&picture, 2, 4)));
    }

    #[test]
    fn every_turn_puts_each_corner_where_it_goes() {
        // 2 by 1: a then b.
        let (a, b) = ([1, 1, 1, 255], [2, 2, 2, 255]);
        let pixels = [a, b].concat();
        let after = |turn| turned(2, 1, pixels.clone(), turn);
        assert_eq!(after(1), (2, 1, [a, b].concat()));
        assert_eq!(after(2), (2, 1, [b, a].concat()));
        assert_eq!(after(3), (2, 1, [b, a].concat()));
        assert_eq!(after(4), (2, 1, [a, b].concat()));
        assert_eq!(after(5), (1, 2, [a, b].concat()));
        assert_eq!(after(6), (1, 2, [a, b].concat()));
        assert_eq!(after(7), (1, 2, [b, a].concat()));
        assert_eq!(after(8), (1, 2, [b, a].concat()));
    }

    #[test]
    fn exif_cut_short_or_of_another_kind_turns_nothing() {
        assert_eq!(orientation(b""), 1);
        assert_eq!(orientation(b"II*\0\x08\0\0\0\x01"), 1);
        assert_eq!(orientation(b"XX*\0\x08\0\0\0\x00\x00"), 1);
        // A directory said to lie past the end.
        assert_eq!(orientation(b"II*\0\xff\xff\xff\x7f"), 1);
    }

    #[test]
    fn a_png_larger_than_an_icon_is_read_whole() {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(300, 2).unwrap();
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(0, 255, 0, 255));
        let picture = Picture::decode(&pixmap.encode_png().unwrap()).unwrap();
        assert_eq!((picture.width, picture.height), (300, 2));
        assert_eq!(pixel(&picture, 299, 1), [0, 255, 0, 255]);
    }

    #[test]
    fn a_webp_is_read_with_its_alpha_premultiplied_or_with_none() {
        // Two pixels: opaque red, half-transparent white.
        let mut file = Vec::new();
        image_webp::WebPEncoder::new(&mut file)
            .encode(
                &[255, 0, 0, 255, 255, 255, 255, 128],
                2,
                1,
                image_webp::ColorType::Rgba8,
            )
            .unwrap();
        let picture = Picture::decode(&file).unwrap();
        assert_eq!(*picture.pixels, [255, 0, 0, 255, 128, 128, 128, 128]);
        let mut file = Vec::new();
        image_webp::WebPEncoder::new(&mut file)
            .encode(&[0, 0, 255, 10, 20, 30], 2, 1, image_webp::ColorType::Rgb8)
            .unwrap();
        let picture = Picture::decode(&file).unwrap();
        assert_eq!(*picture.pixels, [0, 0, 255, 255, 10, 20, 30, 255]);
    }

    #[test]
    fn what_is_no_picture_or_a_broken_one_says_why() {
        assert!(Picture::decode(b"hello").unwrap_err().contains("not a PNG"));
        assert!(Picture::decode(&HALVES[..40]).unwrap_err().contains("JPEG"));
        assert!(
            Picture::decode(b"\x89PNG\r\n\x1a\nnothing")
                .unwrap_err()
                .contains("PNG")
        );
        assert!(
            Picture::decode(b"RIFF\0\0\0\0WEBPnothing")
                .unwrap_err()
                .contains("WebP")
        );
    }

    #[test]
    fn an_svg_is_drawn_at_any_size_asked() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 8"><rect width="8" height="8" fill="#f00"/><rect x="8" width="8" height="8" fill="#00f"/></svg>"##;
        let vector = Vector::parse(svg).unwrap();
        assert_eq!(vector.size(), (16.0, 8.0));
        let picture = vector.draw((400, 100), (0, 0, 400, 100)).unwrap();
        assert_eq!((picture.width, picture.height), (400, 100));
        assert_eq!(pixel(&picture, 100, 50), [255, 0, 0, 255]);
        assert_eq!(pixel(&picture, 300, 50), [0, 0, 255, 255]);
        // Only a part of it: the edge between its halves, 200 across, is
        // 10 into a part from 190.
        let part = vector.draw((400, 100), (190, 40, 20, 20)).unwrap();
        assert_eq!((part.width, part.height), (20, 20));
        assert_eq!(
            [pixel(&part, 9, 5), pixel(&part, 10, 5)],
            [[255, 0, 0, 255], [0, 0, 255, 255]]
        );
        assert!(Vector::parse(b"<svg").is_err());
    }
}
