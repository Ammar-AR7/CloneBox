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

fn resize_rgba_nearest_or_bilinear(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src.to_vec();
    }
    if src_w == 0 || src_h == 0 || src.len() < src_w * src_h * 4 {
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

            let dst_idx = (y * dst_w + x) * 4;
            for c in 0..4 {
                let v00 = src[idx00 + c] as f32;
                let v10 = src[idx10 + c] as f32;
                let v01 = src[idx01 + c] as f32;
                let v11 = src[idx11 + c] as f32;
                let top = v00 * (1.0 - fx) + v10 * fx;
                let bot = v01 * (1.0 - fx) + v11 * fx;
                let val = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                dst[dst_idx + c] = val;
            }
        }
    }
    dst
}

fn encode_rgba_32x32_png_data_uri(rgba: &[u8], width: usize, height: usize) -> Option<String> {
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return None;
    }
    let resized = resize_rgba_nearest_or_bilinear(rgba, width, height, 32, 32);
    let mut png_bytes: Vec<u8> = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, 32, 32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&resized).ok()?;
    }
    Some(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&png_bytes)
    ))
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
        let mut large_icon = HICON::default();
        let mut small_icon = HICON::default();
        let extracted = ExtractIconExW(
            PCWSTR(wide_path.as_ptr()),
            icon_index,
            Some(&mut large_icon),
            Some(&mut small_icon),
            1,
        );

        let chosen = if !large_icon.0.is_null() {
            large_icon
        } else if !small_icon.0.is_null() {
            small_icon
        } else {
            return None;
        };

        if extracted == 0 || extracted == u32::MAX {
            if !large_icon.0.is_null() {
                let _ = DestroyIcon(large_icon);
            }
            if !small_icon.0.is_null() {
                let _ = DestroyIcon(small_icon);
            }
            return None;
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

                        res = encode_rgba_32x32_png_data_uri(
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

        if !large_icon.0.is_null() {
            let _ = DestroyIcon(large_icon);
        }
        if !small_icon.0.is_null() {
            let _ = DestroyIcon(small_icon);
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
    let best = icon_dir
        .entries()
        .iter()
        .max_by_key(|e| (e.width(), e.bits_per_pixel()))?;
    let image = best.decode().ok()?;
    encode_rgba_32x32_png_data_uri(
        image.rgba_data(),
        image.width() as usize,
        image.height() as usize,
    )
}

/// Extract an application icon from `.exe`, `.dll`, or `.ico` into a cached 32x32 RGBA PNG data URI.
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
        #[cfg(target_os = "windows")]
        {
            if let Some(uri) = extract_via_win32_hicon(&path, idx) {
                return Some(uri);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = idx;

        extract_via_ico_crate(&path)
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
    fn encode_rgba_32x32_produces_valid_png_data_uri() {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for px in rgba.chunks_exact_mut(4) {
            px[0] = 0x00;
            px[1] = 0xA0;
            px[2] = 0xFF;
            px[3] = 0xFF;
        }
        let uri = encode_rgba_32x32_png_data_uri(&rgba, 16, 16).expect("png data uri");
        assert!(uri.starts_with("data:image/png;base64,"));
        let b64 = uri.strip_prefix("data:image/png;base64,").unwrap();
        let raw = BASE64_STANDARD.decode(b64).expect("valid base64");
        assert_eq!(&raw[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn extract_icon_base64_caches_missing_paths_cleanly() {
        let res1 = extract_icon_base64(r"Z:\nonexistent_clonebox_app_12345.exe,0", "");
        assert!(res1.is_none());
        let res2 = extract_icon_base64(r"Z:\nonexistent_clonebox_app_12345.exe,0", "");
        assert!(res2.is_none());
    }
}
