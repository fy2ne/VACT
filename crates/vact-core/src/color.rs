use serde::{Deserialize, Serialize};
use crate::BoundingBox;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorInfo {
    pub name: String,
    pub hex: String,
    pub luminance: f32,
    pub is_dark: bool,
}

/// Unpack a little-endian `0xAABBGGRR` (`[r, g, b, a]`) color into `ColorInfo`.
pub fn color_info_from_rgba(rgba: u32) -> ColorInfo {
    let [r, g, b, _a] = rgba.to_le_bytes();
    color_info_from_rgb(r, g, b)
}

pub fn color_info_from_rgb(r: u8, g: u8, b: u8) -> ColorInfo {
    let hex = format!("#{:02X}{:02X}{:02X}", r, g, b);
    let luminance = (0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32)) / 255.0;
    let is_dark = luminance < 0.45;
    let name = classify_rgb_to_semantic_name(r, g, b, luminance);
    ColorInfo {
        name,
        hex,
        luminance,
        is_dark,
    }
}

pub fn analyze_region_color(
    bgra_data: &[u8],
    img_w: u32,
    img_h: u32,
    x1: u32,
    y1: u32,
    x2: u32,
    y2: u32,
) -> ColorInfo {
    if img_w == 0 || img_h == 0 || bgra_data.is_empty() {
        return ColorInfo {
            name: "gray".to_string(),
            hex: "#8E8E93".to_string(),
            luminance: 0.5,
            is_dark: false,
        };
    }

    let x1 = x1.min(img_w.saturating_sub(1));
    let y1 = y1.min(img_h.saturating_sub(1));
    let x2 = x2.clamp(x1 + 1, img_w);
    let y2 = y2.clamp(y1 + 1, img_h);

    let region_w = (x2 - x1) as usize;
    let region_h = (y2 - y1) as usize;

    let step_x = (region_w / 8).max(1);
    let step_y = (region_h / 8).max(1);

    let mut sum_r: u64 = 0;
    let mut sum_g: u64 = 0;
    let mut sum_b: u64 = 0;
    let mut count: u64 = 0;

    let mut cy = y1 as usize;
    while cy < y2 as usize {
        let row_stride = cy * (img_w as usize) * 4;
        let mut cx = x1 as usize;
        while cx < x2 as usize {
            let offset = row_stride + cx * 4;
            if offset + 3 < bgra_data.len() {
                sum_b += bgra_data[offset] as u64;
                sum_g += bgra_data[offset + 1] as u64;
                sum_r += bgra_data[offset + 2] as u64;
                count += 1;
            }
            cx += step_x;
        }
        cy += step_y;
    }

    if count == 0 {
        return ColorInfo {
            name: "gray".to_string(),
            hex: "#8E8E93".to_string(),
            luminance: 0.5,
            is_dark: false,
        };
    }

    let avg_r = (sum_r / count) as u8;
    let avg_g = (sum_g / count) as u8;
    let avg_b = (sum_b / count) as u8;
    color_info_from_rgb(avg_r, avg_g, avg_b)
}

#[inline]
pub fn analyze_bbox_color(
    bgra_data: &[u8],
    img_w: u32,
    img_h: u32,
    bbox: &BoundingBox,
) -> ColorInfo {
    analyze_region_color(bgra_data, img_w, img_h, bbox.x, bbox.y, bbox.right(), bbox.bottom())
}

fn classify_rgb_to_semantic_name(r: u8, g: u8, b: u8, luma: f32) -> String {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    let s = if max == 0.0 { 0.0 } else { delta / max };
    let v = max;

    if v < 0.18 {
        return "black".to_string();
    }
    if v > 0.88 && s < 0.10 {
        return "white".to_string();
    }
    if s < 0.14 {
        if luma < 0.35 {
            return "dark_gray".to_string();
        } else if luma < 0.70 {
            return "gray".to_string();
        } else {
            return "light_gray".to_string();
        }
    }

    let mut h = if delta == 0.0 {
        0.0
    } else if (max - rf).abs() < 1e-5 {
        60.0 * (((gf - bf) / delta) % 6.0)
    } else if (max - gf).abs() < 1e-5 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };

    if h < 0.0 {
        h += 360.0;
    }

    if h < 18.0 || h >= 345.0 {
        "red".to_string()
    } else if h < 45.0 {
        "orange".to_string()
    } else if h < 68.0 {
        "yellow".to_string()
    } else if h < 165.0 {
        "green".to_string()
    } else if h < 205.0 {
        "cyan".to_string()
    } else if h < 265.0 {
        "blue".to_string()
    } else if h < 315.0 {
        "purple".to_string()
    } else {
        "magenta".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_classification_red() {
        let mut bgra = vec![0u8; 100 * 100 * 4];
        for i in (0..bgra.len()).step_by(4) {
            bgra[i] = 0;
            bgra[i + 1] = 0;
            bgra[i + 2] = 255;
            bgra[i + 3] = 255;
        }

        let info = analyze_region_color(&bgra, 100, 100, 10, 10, 80, 80);
        assert_eq!(info.name, "red");
        assert_eq!(info.hex, "#FF0000");
    }

    #[test]
    fn test_color_classification_blue() {
        let mut bgra = vec![0u8; 100 * 100 * 4];
        for i in (0..bgra.len()).step_by(4) {
            bgra[i] = 255;
            bgra[i + 1] = 0;
            bgra[i + 2] = 0;
            bgra[i + 3] = 255;
        }

        let info = analyze_region_color(&bgra, 100, 100, 10, 10, 80, 80);
        assert_eq!(info.name, "blue");
        assert_eq!(info.hex, "#0000FF");
    }

    #[test]
    fn test_color_classification_dark_theme() {
        let mut bgra = vec![0u8; 100 * 100 * 4];
        for i in (0..bgra.len()).step_by(4) {
            bgra[i] = 30;
            bgra[i + 1] = 30;
            bgra[i + 2] = 30;
            bgra[i + 3] = 255;
        }

        let info = analyze_region_color(&bgra, 100, 100, 0, 0, 100, 100);
        assert_eq!(info.name, "black");
        assert!(info.is_dark);
    }

    #[test]
    fn test_color_info_from_rgba() {
        let packed = u32::from_le_bytes([0x00, 0xFF, 0x00, 0xFF]);
        let info = color_info_from_rgba(packed);
        assert_eq!(info.name, "green");
        assert_eq!(info.hex, "#00FF00");
        assert!(!info.is_dark);
    }
}
