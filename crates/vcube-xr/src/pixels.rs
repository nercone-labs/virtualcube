//! Copying the guest's framebuffer into the layer's image: the format to ask the runtime
//! for, and the copy itself, which swaps red and blue for an RGBA image and scales down a
//! screen larger than the runtime's largest image.

use ash::vk;

/// The formats the viewer can fill, best first. The framebuffer is BGRA, so a BGRA image
/// takes it as it is; sRGB, because the guest's pixels are sRGB-encoded and the
/// compositor must not encode them again.
pub const PREFERRED_FORMATS: [vk::Format; 4] = [vk::Format::B8G8R8A8_SRGB, vk::Format::R8G8B8A8_SRGB, vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM];

/// The first of [`PREFERRED_FORMATS`] that the runtime offers (`offered` holds raw
/// `VkFormat` values, as OpenXR lists them).
pub fn choose_format(offered: &[i64]) -> Option<vk::Format> {
    PREFERRED_FORMATS.into_iter().find(|f| offered.contains(&i64::from(f.as_raw())))
}

/// Whether an image of `format` stores red first, so BGRA pixels must be swapped.
pub fn is_rgba(format: vk::Format) -> bool {
    matches!(format, vk::Format::R8G8B8A8_SRGB | vk::Format::R8G8B8A8_UNORM)
}

/// The size of the image for a `width` × `height` screen: the screen's own, scaled down
/// (keeping its shape) to fit `max`.
pub fn fit(width: u32, height: u32, max: (u32, u32)) -> (u32, u32) {
    let (mw, mh) = (max.0.max(1), max.1.max(1));
    if width <= mw && height <= mh {
        return (width.max(1), height.max(1));
    }
    let scale = (mw as f64 / width as f64).min(mh as f64 / height as f64);
    (((width as f64 * scale) as u32).clamp(1, mw), ((height as f64 * scale) as u32).clamp(1, mh))
}

/// Copies a `src_w` × `src_h` BGRA picture into `dst`, tightly packed `dst_w` × `dst_h`,
/// swapping red and blue when `rgba`, picking the nearest pixel when the sizes differ, and
/// making every pixel opaque (the framebuffer's fourth byte is padding, not alpha).
pub fn convert(src: &[u8], src_w: u32, src_h: u32, dst: &mut [u8], dst_w: u32, dst_h: u32, rgba: bool) {
    let (sw, sh, dw, dh) = (src_w as usize, src_h as usize, dst_w as usize, dst_h as usize);
    if sw == 0 || sh == 0 || src.len() < sw * sh * 4 || dst.len() < dw * dh * 4 {
        return;
    }
    let same = sw == dw && sh == dh;
    if same && !rgba {
        // The common case, a BGRA image of the screen's size: a plain copy, then alpha.
        let n = sw * sh * 4;
        dst[..n].copy_from_slice(&src[..n]);
        for px in dst[..n].as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        return;
    }
    for y in 0..dh {
        let sy = if same { y } else { y * sh / dh };
        let src_row = &src[sy * sw * 4..(sy + 1) * sw * 4];
        let dst_row = &mut dst[y * dw * 4..(y + 1) * dw * 4];
        for (x, out) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let sx = if same { x } else { x * sw / dw };
            let p = &src_row[sx * 4..sx * 4 + 4];
            if rgba {
                out.copy_from_slice(&[p[2], p[1], p[0], 255]);
            } else {
                out.copy_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_choice() {
        let raw = |f: vk::Format| i64::from(f.as_raw());
        // vk::Format has no Debug without ash's `debug` feature: compare raw values.
        let choose = |offered: &[i64]| choose_format(offered).map(raw);
        assert_eq!(choose(&[raw(vk::Format::R8G8B8A8_UNORM), raw(vk::Format::R8G8B8A8_SRGB)]), Some(raw(vk::Format::R8G8B8A8_SRGB)));
        assert_eq!(choose(&[raw(vk::Format::R8G8B8A8_SRGB), raw(vk::Format::B8G8R8A8_SRGB)]), Some(raw(vk::Format::B8G8R8A8_SRGB)));
        assert_eq!(choose(&[raw(vk::Format::R16G16B16A16_SFLOAT)]), None);
        assert!(is_rgba(vk::Format::R8G8B8A8_SRGB) && !is_rgba(vk::Format::B8G8R8A8_SRGB));
    }

    #[test]
    fn swizzle_and_alpha() {
        let src = [1, 2, 3, 0, 4, 5, 6, 9];
        let mut dst = [0u8; 8];
        convert(&src, 2, 1, &mut dst, 2, 1, true);
        assert_eq!(dst, [3, 2, 1, 255, 6, 5, 4, 255]);
        convert(&src, 2, 1, &mut dst, 2, 1, false);
        assert_eq!(dst, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn scaling() {
        assert_eq!(fit(1920, 1080, (4096, 4096)), (1920, 1080));
        assert_eq!(fit(7680, 4320, (4096, 4096)), (4096, 2304));
        // 4 × 2 to 2 × 1 takes every other pixel of every other row.
        let src: Vec<u8> = (0..8u8).flat_map(|i| [i, 0, 0, 0]).collect();
        let mut dst = [0u8; 8];
        convert(&src, 4, 2, &mut dst, 2, 1, false);
        assert_eq!(dst, [0, 0, 0, 255, 2, 0, 0, 255]);
    }
}
