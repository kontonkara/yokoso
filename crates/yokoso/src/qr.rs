//! Minimal ISO/IEC 18004 QR code encoder (Byte mode, ECC Level L, versions 1..6)
//! for Wi-Fi sharing in the Control Center.

use yokoso_ui::picture::Picture;

/// Formats a standard Wi-Fi QR payload (`WIFI:T:...;S:...;P:...;;`).
pub fn wifi_payload(ssid: &str, password: Option<&str>) -> String {
    let esc = |s: &str| {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            if matches!(c, '\\' | ';' | ',' | '"' | ':') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    match password.filter(|p| !p.is_empty()) {
        Some(pass) => format!("WIFI:T:WPA;S:{};P:{};;", esc(ssid), esc(pass)),
        None => format!("WIFI:T:nopass;S:{};;", esc(ssid)),
    }
}

/// Version parameters for ECC Level L (versions 1..=6):
/// `(version, size, total_data_codewords, ec_per_block, blocks, alignment_center)`.
const VERSIONS: [(u8, usize, usize, usize, usize, Option<usize>); 6] = [
    (1, 21, 19, 7, 1, None),
    (2, 25, 34, 10, 1, Some(18)),
    (3, 29, 55, 15, 1, Some(22)),
    (4, 33, 80, 20, 1, Some(26)),
    (5, 37, 108, 26, 1, Some(30)),
    (6, 41, 136, 18, 2, Some(34)),
];

/// Encodes `text` as a QR matrix (`true` = dark module). Returns `None` if the
/// payload exceeds version 6 Level L capacity (134 bytes).
pub fn encode(text: &str) -> Option<(usize, Vec<bool>)> {
    let bytes = text.as_bytes();
    let &(_ver, size, data_cw, ec_cw, blocks, align) = VERSIONS.iter().find(|&&(_, _, dcw, _, _, _)| {
        // 4 bits mode + 8 bits len + 8*n bits data <= dcw*8
        bytes.len() + 2 <= dcw
    })?;

    // 1. Build bit stream: Byte mode (0100), 8-bit length, payload, terminator, padding.
    let mut bits = Vec::with_capacity(data_cw * 8);
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, bytes.len() as u32, 8);
    for &b in bytes {
        push_bits(&mut bits, u32::from(b), 8);
    }
    let cap = data_cw * 8;
    let term = (cap - bits.len()).min(4);
    push_bits(&mut bits, 0, term);
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data = Vec::with_capacity(data_cw);
    for chunk in bits.as_chunks::<8>().0 {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        data.push(byte);
    }
    let pad_bytes = [0xECu8, 0x11u8];
    let mut pad_idx = 0;
    while data.len() < data_cw {
        data.push(pad_bytes[pad_idx % 2]);
        pad_idx += 1;
    }

    // 2. Split into blocks, compute Reed-Solomon EC codewords, and interleave.
    let block_len = data_cw / blocks;
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(blocks);
    for i in 0..blocks {
        let slice = &data[i * block_len..(i + 1) * block_len];
        data_blocks.push(slice);
        ec_blocks.push(rs_ec(slice, ec_cw));
    }
    let mut codewords = Vec::with_capacity(data_cw + ec_cw * blocks);
    for i in 0..block_len {
        for block in &data_blocks {
            codewords.push(block[i]);
        }
    }
    for i in 0..ec_cw {
        for block in &ec_blocks {
            codewords.push(block[i]);
        }
    }

    // 3. Place function patterns into matrix.
    let mut modules = vec![false; size * size];
    let mut is_func = vec![false; size * size];
    place_finder(&mut modules, &mut is_func, size, 0, 0);
    place_finder(&mut modules, &mut is_func, size, size - 7, 0);
    place_finder(&mut modules, &mut is_func, size, 0, size - 7);
    // Timing patterns.
    for i in 8..(size - 8) {
        let dark = i % 2 == 0;
        set_func(&mut modules, &mut is_func, size, i, 6, dark);
        set_func(&mut modules, &mut is_func, size, 6, i, dark);
    }
    // Alignment pattern (for versions 2..=6).
    if let Some(c) = align {
        for dy in -2isize..=2 {
            for dx in -2isize..=2 {
                let dark = dx.abs().max(dy.abs()) != 1;
                set_func(
                    &mut modules,
                    &mut is_func,
                    size,
                    (c as isize + dx) as usize,
                    (c as isize + dy) as usize,
                    dark,
                );
            }
        }
    }
    // Dark module + reserve format info areas.
    set_func(&mut modules, &mut is_func, size, 8, size - 8, true);
    for i in 0..9 {
        if i != 6 {
            is_func[8 * size + i] = true;
            is_func[i * size + 8] = true;
        }
    }
    for i in (size - 8)..size {
        is_func[8 * size + i] = true;
        is_func[i * size + 8] = true;
    }

    // 4. Place data bits in zigzag columns (mask 0: (x + y) % 2 == 0).
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut right = (size - 1) as isize;
    let mut upward = true;
    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for dx in 0..2 {
                let x = (right - dx) as usize;
                let idx = y * size + x;
                if !is_func[idx] {
                    let bit = if bit_idx < total_bits {
                        ((codewords[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1) != 0
                    } else {
                        false
                    };
                    bit_idx += 1;
                    let mask = (x + y).is_multiple_of(2);
                    modules[idx] = bit ^ mask;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }

    // 5. Write format info for ECC Level L (01) + Mask 0 (000) -> 0b01000 -> masked 0x77C4.
    let fmt: u16 = 0x77C4;
    for i in 0..6 {
        modules[8 * size + i] = ((fmt >> (14 - i)) & 1) != 0;
    }
    modules[8 * size + 7] = ((fmt >> 8) & 1) != 0;
    modules[8 * size + 8] = ((fmt >> 7) & 1) != 0;
    modules[7 * size + 8] = ((fmt >> 6) & 1) != 0;
    for i in 0..6 {
        modules[(5 - i) * size + 8] = ((fmt >> (5 - i)) & 1) != 0;
    }
    for i in 0..8 {
        modules[8 * size + (size - 1 - i)] = ((fmt >> i) & 1) != 0;
    }
    for i in 0..7 {
        modules[(size - 7 + i) * size + 8] = ((fmt >> (14 - i)) & 1) != 0;
    }

    Some((size, modules))
}

/// Renders a QR code for `text` into an RGBA `Picture` with a 4-module white
/// quiet zone, scaled by an integer factor to at least `min_px`.
pub fn render(text: &str, min_px: u32) -> Option<Picture> {
    let (size, modules) = encode(text)?;
    let quiet = 4usize;
    let total = size + 2 * quiet;
    let scale = (min_px as usize).div_ceil(total).max(2);
    let px = (total * scale) as u32;
    let mut rgba = vec![255u8; (px * px * 4) as usize];
    for my in 0..size {
        for mx in 0..size {
            if !modules[my * size + mx] {
                continue;
            }
            let x0 = (mx + quiet) * scale;
            let y0 = (my + quiet) * scale;
            for dy in 0..scale {
                for dx in 0..scale {
                    let off = ((y0 + dy) * px as usize + (x0 + dx)) * 4;
                    rgba[off] = 17;
                    rgba[off + 1] = 17;
                    rgba[off + 2] = 27;
                    rgba[off + 3] = 255;
                }
            }
        }
    }
    Picture::from_rgba(px, px, rgba)
}

fn push_bits(out: &mut Vec<bool>, val: u32, count: usize) {
    for i in (0..count).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn set_func(modules: &mut [bool], is_func: &mut [bool], size: usize, x: usize, y: usize, dark: bool) {
    let idx = y * size + x;
    modules[idx] = dark;
    is_func[idx] = true;
}

fn place_finder(modules: &mut [bool], is_func: &mut [bool], size: usize, x0: usize, y0: usize) {
    for dy in -1isize..=7 {
        for dx in -1isize..=7 {
            let x = x0 as isize + dx;
            let y = y0 as isize + dy;
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                continue;
            }
            let dark = (0..=6).contains(&dx)
                && (0..=6).contains(&dy)
                && (dx == 0 || dx == 6 || dy == 0 || dy == 6 || ((2..=4).contains(&dx) && (2..=4).contains(&dy)));
            set_func(modules, is_func, size, x as usize, y as usize, dark);
        }
    }
}

/// GF(256) multiplication with primitive polynomial 0x11D.
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    p
}

/// Reed-Solomon error-correction codewords for `data` of degree `degree`.
fn rs_ec(data: &[u8], degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree + 1];
    poly[degree] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            poly[j] = gf_mul(poly[j], root) ^ poly[j + 1];
        }
        poly[degree] = gf_mul(poly[degree], root);
        root = gf_mul(root, 2);
    }
    let mut rem = vec![0u8; degree];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[degree - 1] = 0;
        for j in 0..degree {
            rem[j] ^= gf_mul(poly[j + 1], factor);
        }
    }
    rem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_wifi_payload_with_escaping() {
        assert_eq!(
            wifi_payload("My:Home;Net", Some(r#"p"a\ss,1"#)),
            r#"WIFI:T:WPA;S:My\:Home\;Net;P:p\"a\\ss\,1;;"#
        );
        assert_eq!(wifi_payload("Cafe", None), "WIFI:T:nopass;S:Cafe;;");
    }

    #[test]
    fn renders_valid_qr_picture_with_finders_and_quiet_zone() {
        let payload = wifi_payload("TestNet", Some("secret12345"));
        let (size, mods) = encode(&payload).expect("fits in version 2");
        assert!(size >= 21);
        // Top-left 7x7 finder corners are dark.
        assert!(mods[0]);
        assert!(mods[6]);
        assert!(mods[6 * size]);
        assert!(mods[3 * size + 3]);
        // Rendered RGBA picture has white quiet zone at (0, 0).
        let pic = render(&payload, 180).expect("renders");
        assert!(pic.width >= 180 && pic.width == pic.height);
        assert_eq!(&pic.pixels[0..4], &[255, 255, 255, 255]);
    }
}
