//! Premultiplied BGRA → an output's pixel format on the CPU: what `frames/convert.rs`'s shaders do
//! on Windows' GPU, for sources without one (macOS reads ScreenCaptureKit's buffers straight from
//! unified memory). Same math: BT.709, limited range, Cb/Cr from the average of each pixel pair;
//! straight alpha unpremultiplies, `Uyvy` composites over the background color. Fixed point, one
//! pass per row, no allocation: the results match the float reference within ±1.

use super::frame_out::{AlphaMode, Lent, PixelFormat};

/// 16-bit fixed-point coefficients (scaled for 0..255 inputs).
struct K {
    y: [i32; 3],
    cb: [i32; 3],
    cr: [i32; 3],
}

const ONE: f64 = 65536.0;

fn k() -> K {
    let (r, g, b) = (0.2126, 0.7152, 0.0722);
    // Y' = 16 + 219/255 · Y; Cb/Cr from a pair's sum (so ÷ 2), 224/255 · (B−Y)/1.8556, (R−Y)/1.5748.
    let fy = 219.0 / 255.0;
    let fb = 224.0 / 255.0 / 1.8556 / 2.0;
    let fr = 224.0 / 255.0 / 1.5748 / 2.0;
    let q = |v: f64| (v * ONE).round() as i32;
    K {
        y: [q(r * fy), q(g * fy), q(b * fy)],
        cb: [q(-r * fb), q(-g * fb), q((1.0 - b) * fb)],
        cr: [q((1.0 - r) * fr), q(-g * fr), q(-b * fr)],
    }
}

const HALF: i32 = 1 << 15;

fn clamp8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// One pixel's color in 0..255 for the output: `[r, g, b]`.
#[inline(always)]
fn color(px: &[u8], mode: Mode, bg: [u8; 3]) -> [i32; 3] {
    let (b, g, r, a) = (px[0] as i32, px[1] as i32, px[2] as i32, px[3] as i32);
    match mode {
        Mode::Premultiplied => [r, g, b],
        Mode::Straight => {
            if a == 0 {
                [0, 0, 0]
            } else if a == 255 {
                [r, g, b]
            } else {
                let un = |c: i32| ((c * 255 + a / 2) / a).min(255);
                [un(r), un(g), un(b)]
            }
        }
        Mode::Over => {
            let k = 255 - a;
            let over = |c: i32, bg: u8| c + (bg as i32 * k + 127) / 255;
            [
                over(r, bg[0]).min(255),
                over(g, bg[1]).min(255),
                over(b, bg[2]).min(255),
            ]
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Straight,
    Premultiplied,
    /// Opaque over the background color (`Uyvy`).
    Over,
}

/// One row of premultiplied BGRA pixels (`src`) as BGRA with `alpha` into `dst` (the same
/// length): premultiplied is a copy, straight unpremultiplies. What [`convert`] does per row for
/// [`PixelFormat::Bgra`], and what a DeckLink card frame gets on macOS ([`bgra_into`]).
pub fn bgra_row(src: &[u8], alpha: AlphaMode, dst: &mut [u8]) {
    if alpha == AlphaMode::Premultiplied {
        dst.copy_from_slice(src);
        return;
    }
    for (px, out) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0)
    {
        let c = color(px, Mode::Straight, [0, 0, 0]);
        *out = [c[2] as u8, c[1] as u8, c[0] as u8, px[3]];
    }
}

/// A `w` × `h` premultiplied BGRA picture (`src`, rows `src_stride` bytes apart) straight into
/// lent memory (a DeckLink card frame), only the lent rows (one field of an interlaced frame).
/// `false`, writing nothing, when a buffer is too small or the picture's size isn't the frame's.
pub fn bgra_into(
    src: &[u8],
    src_stride: usize,
    w: usize,
    h: usize,
    alpha: AlphaMode,
    lent: &mut Lent,
) -> bool {
    if w == 0 || h == 0 || src_stride < w * 4 || src.len() < src_stride * (h - 1) + w * 4 {
        return false;
    }
    lent.fill_with(w * 4, h, |y, dst| {
        bgra_row(&src[y * src_stride..][..w * 4], alpha, dst);
    })
}

/// Converts `w` × `h` premultiplied BGRA pixels (`src`, rows `src_stride` bytes apart) into
/// `dst`, laid out as [`PixelFormat::frame_bytes`] says. `false` when a buffer is too small or
/// the size is zero.
#[allow(clippy::too_many_arguments)]
pub fn convert(
    src: &[u8],
    src_stride: usize,
    w: usize,
    h: usize,
    format: PixelFormat,
    alpha: AlphaMode,
    bg: [u8; 3],
    dst: &mut [u8],
) -> bool {
    if w == 0
        || h == 0
        || src_stride < w * 4
        || src.len() < src_stride * (h - 1) + w * 4
        || dst.len() < format.frame_bytes(w as u32, h as u32)
    {
        return false;
    }
    let mode = match (format, alpha) {
        (PixelFormat::Uyvy, _) => Mode::Over,
        (_, AlphaMode::Premultiplied) => Mode::Premultiplied,
        (_, AlphaMode::Straight) => Mode::Straight,
    };
    match format {
        PixelFormat::Bgra => {
            for y in 0..h {
                bgra_row(
                    &src[y * src_stride..][..w * 4],
                    alpha,
                    &mut dst[y * w * 4..][..w * 4],
                );
            }
        }
        PixelFormat::Uyva | PixelFormat::Uyvy => {
            let k = k();
            let luma =
                |c: [i32; 3]| 16 + ((k.y[0] * c[0] + k.y[1] * c[1] + k.y[2] * c[2] + HALF) >> 16);
            let stride = w * 2;
            for y in 0..h {
                let s = &src[y * src_stride..][..w * 4];
                let d = &mut dst[y * stride..][..stride];
                let mut x = 0;
                while x < w {
                    let a = color(&s[x * 4..], mode, bg);
                    // An odd last pixel pairs with itself.
                    let b = if x + 1 < w {
                        color(&s[(x + 1) * 4..], mode, bg)
                    } else {
                        a
                    };
                    let m = [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
                    let cb =
                        128 + ((k.cb[0] * m[0] + k.cb[1] * m[1] + k.cb[2] * m[2] + HALF) >> 16);
                    let cr =
                        128 + ((k.cr[0] * m[0] + k.cr[1] * m[1] + k.cr[2] * m[2] + HALF) >> 16);
                    let o = &mut d[x * 2..];
                    o[0] = clamp8(cb);
                    o[1] = clamp8(luma(a));
                    if x + 1 < w {
                        o[2] = clamp8(cr);
                        o[3] = clamp8(luma(b));
                    }
                    x += 2;
                }
            }
            if format == PixelFormat::Uyva {
                let plane = &mut dst[stride * h..][..w * h];
                for y in 0..h {
                    let s = &src[y * src_stride..][..w * 4];
                    for (out, px) in plane[y * w..][..w].iter_mut().zip(s.as_chunks::<4>().0) {
                        *out = px[3];
                    }
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The float reference (the same as `frames/convert.rs`'s GPU tests use).
    fn reference(
        bgra: &[u8],
        w: usize,
        h: usize,
        format: PixelFormat,
        alpha: AlphaMode,
        bg: [u8; 3],
    ) -> Vec<u8> {
        let color = |px: &[u8]| -> [f64; 3] {
            let (b, g, r, a) = (
                px[0] as f64 / 255.0,
                px[1] as f64 / 255.0,
                px[2] as f64 / 255.0,
                px[3] as f64 / 255.0,
            );
            match (format, alpha) {
                (PixelFormat::Uyvy, _) => {
                    let k = 1.0 - a;
                    [
                        r + bg[0] as f64 / 255.0 * k,
                        g + bg[1] as f64 / 255.0 * k,
                        b + bg[2] as f64 / 255.0 * k,
                    ]
                }
                (_, AlphaMode::Premultiplied) => [r, g, b],
                (_, AlphaMode::Straight) if a > 0.0 => {
                    [(r / a).min(1.0), (g / a).min(1.0), (b / a).min(1.0)]
                }
                _ => [0.0; 3],
            }
        };
        let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        let y_of = |c: [f64; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let mut out = Vec::new();
        match format {
            PixelFormat::Bgra => {
                for px in bgra.chunks(4) {
                    let c = color(px);
                    out.extend([q(c[2]), q(c[1]), q(c[0]), px[3]]);
                }
            }
            PixelFormat::Uyva | PixelFormat::Uyvy => {
                for y in 0..h {
                    for x in (0..w).step_by(2) {
                        let a = color(&bgra[(y * w + x) * 4..]);
                        let b = color(&bgra[(y * w + x + 1) * 4..]);
                        let (ya, yb) = (y_of(a), y_of(b));
                        let m = [
                            (a[0] + b[0]) / 2.0,
                            (a[1] + b[1]) / 2.0,
                            (a[2] + b[2]) / 2.0,
                        ];
                        let ym = (ya + yb) / 2.0;
                        let (cb, cr) = ((m[2] - ym) / 1.8556, (m[0] - ym) / 1.5748);
                        out.extend([
                            q((128.0 + 224.0 * cb) / 255.0),
                            q((16.0 + 219.0 * ya) / 255.0),
                            q((128.0 + 224.0 * cr) / 255.0),
                            q((16.0 + 219.0 * yb) / 255.0),
                        ]);
                    }
                }
                if format == PixelFormat::Uyva {
                    out.extend(bgra.chunks(4).map(|px| px[3]));
                }
            }
        }
        out
    }

    /// Premultiplied: clear, opaque green, half red, white, then a gradient of every alpha.
    fn image(w: usize, h: usize) -> Vec<u8> {
        let mut v = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let px: [u8; 4] = match (x / 4, y % 4) {
                    (0, _) => [0, 0, 0, 0],
                    (1, _) => [0, 255, 0, 255],
                    (2, _) => [0, 0, 128, 128],
                    (3, _) => [255, 255, 255, 255],
                    _ => {
                        let a = ((x * 37 + y * 11) % 256) as u8;
                        let c = |k: usize| ((k as u32 * a as u32) / 255) as u8;
                        [c(x * 3 % 256), c(y * 7 % 256), c((x + y) % 256), a]
                    }
                };
                v[(y * w + x) * 4..][..4].copy_from_slice(&px);
            }
        }
        v
    }

    fn check(format: PixelFormat, alpha: AlphaMode, bg: [u8; 3]) {
        let (w, h) = (64usize, 8usize);
        let src = image(w, h);
        // Rows 16 bytes longer than the picture, as a CVPixelBuffer's may be.
        let stride = w * 4 + 16;
        let mut padded = vec![0xAAu8; stride * h];
        for y in 0..h {
            padded[y * stride..][..w * 4].copy_from_slice(&src[y * w * 4..][..w * 4]);
        }
        let mut dst = vec![0u8; format.frame_bytes(w as u32, h as u32)];
        assert!(convert(&padded, stride, w, h, format, alpha, bg, &mut dst));
        let want = reference(&src, w, h, format, alpha, bg);
        assert_eq!(dst.len(), want.len());
        let worst = dst
            .iter()
            .zip(&want)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max();
        assert!(worst <= Some(1), "{format:?} {alpha:?}: off by {worst:?}");
    }

    #[test]
    fn every_format_matches_the_float_reference_within_one() {
        for alpha in [AlphaMode::Straight, AlphaMode::Premultiplied] {
            check(PixelFormat::Uyva, alpha, [0, 0, 0]);
            check(PixelFormat::Bgra, alpha, [0, 0, 0]);
        }
        check(PixelFormat::Uyvy, AlphaMode::Straight, [0, 0, 0]);
        check(PixelFormat::Uyvy, AlphaMode::Straight, [20, 40, 200]);
    }

    #[test]
    fn known_bt709_values() {
        // Opaque green → Y 173, Cb 42, Cr 26; half red straight → Y 63, alpha 128.
        let px = |p: [u8; 4]| p.repeat(2);
        let mut out = vec![0u8; PixelFormat::Uyva.frame_bytes(2, 1)];
        assert!(convert(
            &px([0, 255, 0, 255]),
            8,
            2,
            1,
            PixelFormat::Uyva,
            AlphaMode::Straight,
            [0; 3],
            &mut out
        ));
        assert_eq!(&out[..4], &[42, 173, 26, 173]);
        assert!(convert(
            &px([0, 0, 128, 128]),
            8,
            2,
            1,
            PixelFormat::Uyva,
            AlphaMode::Straight,
            [0; 3],
            &mut out
        ));
        assert_eq!((out[1], out[4]), (63, 128));
    }

    #[test]
    fn short_buffers_and_zero_sizes_are_refused() {
        let src = vec![0u8; 16];
        let mut dst = vec![0u8; 64];
        assert!(!convert(
            &src,
            16,
            0,
            1,
            PixelFormat::Bgra,
            AlphaMode::Straight,
            [0; 3],
            &mut dst
        ));
        assert!(!convert(
            &src,
            8,
            4,
            1,
            PixelFormat::Bgra,
            AlphaMode::Straight,
            [0; 3],
            &mut dst
        ));
        assert!(!convert(
            &src,
            16,
            4,
            1,
            PixelFormat::Bgra,
            AlphaMode::Straight,
            [0; 3],
            &mut dst[..8]
        ));
        assert!(convert(
            &src,
            16,
            4,
            1,
            PixelFormat::Bgra,
            AlphaMode::Straight,
            [0; 3],
            &mut dst
        ));
    }

    /// A DeckLink card frame on macOS: the CPU writes the picture straight into the lent frame,
    /// row for row what [`convert`] makes for BGRA, and one field touches only its rows.
    #[test]
    fn bgra_goes_straight_into_a_lent_card_frame() {
        use crate::core::frame_out::Rows;
        let (w, h) = (64usize, 8usize);
        let src = image(w, h);
        let stride = w * 4 + 16;
        let mut padded = vec![0xAAu8; stride * h];
        for y in 0..h {
            padded[y * stride..][..w * 4].copy_from_slice(&src[y * w * 4..][..w * 4]);
        }
        let lent = |card: &mut Vec<u8>, rows| {
            // SAFETY: the test keeps `card` alive and untouched while lent.
            unsafe { Lent::new(card.as_mut_ptr(), card.len(), w * 4, h, rows, 1) }
        };
        for alpha in [AlphaMode::Straight, AlphaMode::Premultiplied] {
            let mut want = vec![0u8; w * h * 4];
            assert!(convert(
                &padded,
                stride,
                w,
                h,
                PixelFormat::Bgra,
                alpha,
                [0; 3],
                &mut want
            ));
            let mut card = vec![0u8; w * h * 4];
            assert!(bgra_into(
                &padded,
                stride,
                w,
                h,
                alpha,
                &mut lent(&mut card, Rows::ALL)
            ));
            assert_eq!(card, want, "{alpha:?}");

            // The upper field only: the lower rows stay as they were.
            let mut card = vec![7u8; w * h * 4];
            assert!(bgra_into(
                &padded,
                stride,
                w,
                h,
                alpha,
                &mut lent(&mut card, Rows::field(0))
            ));
            for y in 0..h {
                let row = &card[y * w * 4..][..w * 4];
                if y % 2 == 0 {
                    assert_eq!(row, &want[y * w * 4..][..w * 4], "row {y}");
                } else {
                    assert!(row.iter().all(|v| *v == 7), "row {y} touched");
                }
            }
        }
        // Another size: nothing written.
        let mut card = vec![0u8; w * h * 4];
        let (a, p) = (AlphaMode::Straight, &padded);
        assert!(!bgra_into(
            p,
            stride,
            w,
            h - 1,
            a,
            &mut lent(&mut card, Rows::ALL)
        ));
        assert!(!bgra_into(
            p,
            stride,
            w / 2,
            h,
            a,
            &mut lent(&mut card, Rows::ALL)
        ));
        assert!(!bgra_into(
            &p[..stride],
            stride,
            w,
            h,
            a,
            &mut lent(&mut card, Rows::ALL)
        ));
        assert!(card.iter().all(|v| *v == 0));
    }
}
