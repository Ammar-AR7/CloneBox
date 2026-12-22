use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn icon_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn expand_env_vars(input: &str) -> String {
    let mut out = input.to_string();
    let mut start = 0usize;
    while let Some(rel_open) = out[start..].find('%') {
        let open = start + rel_open;
        if let Some(rel_close) = out[open + 1..].find('%') {
            let close = open + 1 + rel_close;
            let var_name = &out[open + 1..close];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.replace_range(open..=close, &val);
                    start = open + val.len();
                    continue;
                }
            }
            start = close + 1;
        } else {
            break;
        }
    }
    out
}

fn find_fallback_icon_in_dir(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let mut exe_candidates: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "ico" {
            return Some(path);
        }
        if ext == "exe" {
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !fname.starts_with("unins")
                && !fname.contains("uninstall")
                && !fname.contains("setup")
                && !fname.contains("update")
            {
                exe_candidates.push(path);
            }
        }
    }
    exe_candidates.into_iter().next()
}

pub fn parse_icon_location(display_icon: &str, install_location: &str) -> Option<(PathBuf, i32)> {
    let trimmed = display_icon.trim();
    if !trimmed.is_empty() {
        let (raw_path, index) = match trimmed.rfind(',') {
            Some(comma_idx) => {
                let suffix = trimmed[comma_idx + 1..].trim();
                if let Ok(idx) = suffix.parse::<i32>() {
                    (trimmed[..comma_idx].trim(), idx)
                } else {
                    (trimmed, 0)
                }
            }
            None => (trimmed, 0),
        };

        let unquoted = raw_path.trim_matches('"').trim();
        let expanded = expand_env_vars(unquoted);
        if !expanded.is_empty() {
            let candidate = PathBuf::from(&expanded);
            if candidate.is_file() {
                return Some((candidate, index));
            }
            if candidate.is_dir() {
                if let Some(found) = find_fallback_icon_in_dir(&candidate) {
                    return Some((found, 0));
                }
            }
        }
    }

    let inst_trimmed = expand_env_vars(install_location.trim().trim_matches('"').trim());
    if !inst_trimmed.is_empty() {
        let inst_path = PathBuf::from(&inst_trimmed);
        if inst_path.is_file() {
            return Some((inst_path, 0));
        }
        if let Some(found) = find_fallback_icon_in_dir(&inst_path) {
            return Some((found, 0));
        }
    }

    None
}

fn resize_rgba_premultiplied(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src.to_vec();
    }
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 || src.len() < src_w * src_h * 4 {
        return vec![0u8; dst_w * dst_h * 4];
    }
    let mut dst = vec![0u8; dst_w * dst_h * 4];
    for y in 0..dst_h {
        let sy = (y as f32 + 0.5) * (src_h as f32 / dst_h as f32) - 0.5;
        let y0 = (sy.floor() as isize).clamp(0, src_h as isize - 1) as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let fy = (sy - y0 as f32).clamp(0.0, 1.0);

        for x in 0..dst_w {
            let sx = (x as f32 + 0.5) * (src_w as f32 / dst_w as f32) - 0.5;
            let x0 = (sx.floor() as isize).clamp(0, src_w as isize - 1) as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let fx = (sx - x0 as f32).clamp(0.0, 1.0);

            let idx00 = (y0 * src_w + x0) * 4;
            let idx10 = (y0 * src_w + x1) * 4;
            let idx01 = (y1 * src_w + x0) * 4;
            let idx11 = (y1 * src_w + x1) * 4;

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let a00 = src[idx00 + 3] as f32 / 255.0;
            let a10 = src[idx10 + 3] as f32 / 255.0;
            let a01 = src[idx01 + 3] as f32 / 255.0;
            let a11 = src[idx11 + 3] as f32 / 255.0;

            let out_a = (a00 * w00 + a10 * w10 + a01 * w01 + a11 * w11).clamp(0.0, 1.0);
            let dst_idx = (y * dst_w + x) * 4;
            if out_a <= 0.001 {
                dst[dst_idx] = 0;
                dst[dst_idx + 1] = 0;
                dst[dst_idx + 2] = 0;
                dst[dst_idx + 3] = 0;
            } else {
                for c in 0..3 {
                    let premul = (src[idx00 + c] as f32 * a00) * w00
                        + (src[idx10 + c] as f32 * a10) * w10
                        + (src[idx01 + c] as f32 * a01) * w01
                        + (src[idx11 + c] as f32 * a11) * w11;
                    dst[dst_idx + c] = (premul / out_a).round().clamp(0.0, 255.0) as u8;
                }
                dst[dst_idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    dst
}

const MAX_ICON_EDGE: usize = 96;

/// Encode RGBA pixels into a crisp PNG data URI (preserving native resolution up to 96x96
/// and using premultiplied-alpha downscaling only when larger).
fn encode_rgba_crisp_png_data_uri(rgba: &[u8], width: usize, height: usize) -> Option<String> {
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return None;
    }
    let (out_rgba, out_w, out_h) = if width > MAX_ICON_EDGE || height > MAX_ICON_EDGE {
        let scale = (MAX_ICON_EDGE as f32 / width.max(height) as f32).min(1.0);
        let tw = ((width as f32 * scale).round() as usize).max(1);
        let th = ((height as f32 * scale).round() as usize).max(1);
        (resize_rgba_premultiplied(rgba, width, height, tw, th), tw, th)
    } else {
        (rgba.to_vec(), width, height)
    };
    let mut png_bytes: Vec<u8> = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, out_w as u32, out_h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&out_rgba).ok()?;
    }
    Some(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&png_bytes)
    ))
}

#[cfg(target_os = "windows")]
#[link(name = "user32")]
extern "system" {
    fn PrivateExtractIconsW(
        szFileName: *const u16,
        nIconIndex: i32,
        cxIcon: i32,
        cyIcon: i32,
        phicon: *mut *mut std::ffi::c_void,
        piconid: *mut u32,
        nIcons: u32,
        flags: u32,
    ) -> u32;
}

#[cfg(target_os = "windows")]
fn extract_via_win32_hicon(path: &Path, icon_index: i32) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    let path_str = path.to_string_lossy();
    let wide_path: Vec<u16> = path_str.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        let mut chosen = HICON::default();
        let mut extra_to_destroy: Vec<HICON> = Vec::new();

        // Try high-resolution icon extraction first (96px / 64px / 48px) for razor-sharp UI icons
        for desired_px in [96i32, 64, 48] {
            let mut raw_hicon: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut icon_id: u32 = 0;
            let count = PrivateExtractIconsW(
                wide_path.as_ptr(),
                icon_index,
                desired_px,
                desired_px,
                &mut raw_hicon,
                &mut icon_id,
                1,
                0,
            );
            if count > 0 && count != u32::MAX && !raw_hicon.is_null() {
                chosen = HICON(raw_hicon);
                break;
            }
        }

        if chosen.0.is_null() {
            let mut large_icon = HICON::default();
            let mut small_icon = HICON::default();
            let extracted = ExtractIconExW(
                PCWSTR(wide_path.as_ptr()),
                icon_index,
                Some(&mut large_icon),
                Some(&mut small_icon),
                1,
            );

            if extracted == 0 || extracted == u32::MAX {
                if !large_icon.0.is_null() {
                    let _ = DestroyIcon(large_icon);
                }
                if !small_icon.0.is_null() {
                    let _ = DestroyIcon(small_icon);
                }
                return None;
            }

            if !large_icon.0.is_null() {
                chosen = large_icon;
                if !small_icon.0.is_null() {
                    extra_to_destroy.push(small_icon);
                }
            } else if !small_icon.0.is_null() {
                chosen = small_icon;
            } else {
                return None;
            }
        }

        let mut icon_info = ICONINFO::default();
        let got_info = GetIconInfo(chosen, &mut icon_info).is_ok();

        let result = if got_info {
            let mut res: Option<String> = None;
            let color_bm_handle = icon_info.hbmColor;
            let mask_bm_handle = icon_info.hbmMask;

            let (target_bm, width, height, is_monochrome) = if !color_bm_handle.0.is_null() {
                let mut bm = BITMAP::default();
                let sz = GetObjectW(
                    HGDIOBJ(color_bm_handle.0),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut _ as *mut std::ffi::c_void),
                );
                if sz > 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
                    (color_bm_handle, bm.bmWidth, bm.bmHeight, false)
                } else {
                    (HBITMAP::default(), 0, 0, false)
                }
            } else if !mask_bm_handle.0.is_null() {
                let mut bm = BITMAP::default();
                let sz = GetObjectW(
                    HGDIOBJ(mask_bm_handle.0),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut _ as *mut std::ffi::c_void),
                );
                if sz > 0 && bm.bmWidth > 0 && bm.bmHeight >= 2 {
                    (mask_bm_handle, bm.bmWidth, bm.bmHeight / 2, true)
                } else {
                    (HBITMAP::default(), 0, 0, true)
                }
            } else {
                (HBITMAP::default(), 0, 0, false)
            };

            if !target_bm.0.is_null() && width > 0 && height > 0 && width <= 512 && height <= 512 {
                let hdc: HDC = GetDC(None);
                if !hdc.0.is_null() {
                    let mut bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: width,
                            biHeight: -height, // top-down DIB
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };

                    let pixel_count = (width as usize) * (height as usize);
                    let mut pixels = vec![0u8; pixel_count * 4];
                    let lines = GetDIBits(
                        hdc,
                        target_bm,
                        0,
                        height as u32,
                        Some(pixels.as_mut_ptr() as *mut std::ffi::c_void),
                        &mut bmi,
                        DIB_RGB_COLORS,
                    );

                    if lines > 0 {
                        // Convert BGRA -> RGBA
                        let mut any_alpha = false;
                        for px in pixels.chunks_exact_mut(4) {
                            px.swap(0, 2);
                            if px[3] != 0 {
                                any_alpha = true;
                            }
                        }

                        // Legacy icons without alpha channel use hbmMask for transparency
                        if !any_alpha && !is_monochrome && !mask_bm_handle.0.is_null() {
                            let mut mask_pixels = vec![0u8; pixel_count * 4];
                            let mut mask_bmi = bmi;
                            let mask_lines = GetDIBits(
                                hdc,
                                mask_bm_handle,
                                0,
                                height as u32,
                                Some(mask_pixels.as_mut_ptr() as *mut std::ffi::c_void),
                                &mut mask_bmi,
                                DIB_RGB_COLORS,
                            );
                            if mask_lines > 0 {
                                for i in 0..pixel_count {
                                    let mask_val = mask_pixels[i * 4];
                                    pixels[i * 4 + 3] = if mask_val == 0 { 255 } else { 0 };
                                }
                            } else {
                                for px in pixels.chunks_exact_mut(4) {
                                    px[3] = 255;
                                }
                            }
                        } else if is_monochrome {
                            for px in pixels.chunks_exact_mut(4) {
                                px[3] = if px[0] == 0 && px[1] == 0 && px[2] == 0 {
                                    255
                                } else {
                                    0
                                };
                            }
                        }

                        res = encode_rgba_crisp_png_data_uri(
                            &pixels,
                            width as usize,
                            height as usize,
                        );
                    }

                    let _ = ReleaseDC(None, hdc);
                }
            }

            if !icon_info.hbmColor.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(icon_info.hbmColor.0));
            }
            if !icon_info.hbmMask.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(icon_info.hbmMask.0));
            }
            res
        } else {
            None
        };

        if !chosen.0.is_null() {
            let _ = DestroyIcon(chosen);
        }
        for extra in extra_to_destroy {
            if !extra.0.is_null() {
                let _ = DestroyIcon(extra);
            }
        }

        result
    }
}

fn extract_via_ico_crate(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    if ext != "ico" {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let icon_dir = ico::IconDir::read(file).ok()?;
    // Prefer icons closest to 96-256px and 32-bit color depth
    let best = icon_dir
        .entries()
        .iter()
        .max_by_key(|e| (e.bits_per_pixel(), e.width()))?;
    let image = best.decode().ok()?;
    encode_rgba_crisp_png_data_uri(
        image.rgba_data(),
        image.width() as usize,
        image.height() as usize,
    )
}

fn extract_via_png_file(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    if ext != "png" {
        return None;
    }
    let raw = std::fs::read(path).ok()?;
    if raw.len() <= 512 * 1024 && raw.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(&raw)
        ));
    }
    None
}

/// Extract an application icon from `.png`, `.ico`, `.exe`, or `.dll` into a cached crisp PNG data URI (up to 96x96).
pub fn extract_icon_base64(display_icon: &str, install_location: &str) -> Option<String> {
    let cache_key = format!(
        "{}||{}",
        display_icon.trim().to_ascii_lowercase(),
        install_location.trim().to_ascii_lowercase()
    );
    if cache_key == "||" {
        return None;
    }

    {
        let guard = match icon_cache().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(cached) = guard.get(&cache_key) {
            return cached.clone();
        }
    }

    let computed = parse_icon_location(display_icon, install_location).and_then(|(path, idx)| {
        if let Some(uri) = extract_via_png_file(&path) {
            return Some(uri);
        }
        // For .ico files, decode largest frame via `ico` crate FIRST for full 256px->96px fidelity
        if let Some(uri) = extract_via_ico_crate(&path) {
            return Some(uri);
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(uri) = extract_via_win32_hicon(&path, idx) {
                return Some(uri);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = idx;

        None
    });

    {
        let mut guard = match icon_cache().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.insert(cache_key, computed.clone());
    }

    computed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_rgba_crisp_preserves_resolution_up_to_96px_and_downscales_larger() {
        let mut rgba_64 = vec![0u8; 64 * 64 * 4];
        for px in rgba_64.chunks_exact_mut(4) {
            px[0] = 0x00;
            px[1] = 0xA0;
            px[2] = 0xFF;
            px[3] = 0xFF;
        }
        let uri64 = encode_rgba_crisp_png_data_uri(&rgba_64, 64, 64).expect("64x64 png data uri");
        assert!(uri64.starts_with("data:image/png;base64,"));
        let raw64 = BASE64_STANDARD
            .decode(uri64.strip_prefix("data:image/png;base64,").unwrap())
            .expect("valid base64");
        assert_eq!(&raw64[..8], b"\x89PNG\r\n\x1a\n");
        let dec64 = png::Decoder::new(std::io::Cursor::new(&raw64));
        let info64 = dec64.read_info().expect("png info").info().clone();
        assert_eq!((info64.width, info64.height), (64, 64));

        let rgba_256 = vec![255u8; 256 * 256 * 4];
        let uri256 = encode_rgba_crisp_png_data_uri(&rgba_256, 256, 256).expect("256->96 png");
        let raw256 = BASE64_STANDARD
            .decode(uri256.strip_prefix("data:image/png;base64,").unwrap())
            .expect("valid base64");
        let dec256 = png::Decoder::new(std::io::Cursor::new(&raw256));
        let info256 = dec256.read_info().expect("png info").info().clone();
        assert_eq!((info256.width, info256.height), (96, 96));
    }

    #[test]
    fn extract_icon_base64_caches_missing_paths_cleanly() {
        let res1 = extract_icon_base64(r"Z:\nonexistent_clonebox_app_12345.exe,0", "");
        assert!(res1.is_none());
        let res2 = extract_icon_base64(r"Z:\nonexistent_clonebox_app_12345.exe,0", "");
        assert!(res2.is_none());
    }
}
