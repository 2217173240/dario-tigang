use crate::text_render;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_3, FRAC_PI_6, PI, TAU};
use tray_icon::Icon;

pub const ICON_HEIGHT: usize = 36;
pub const ICON_WIDTH: usize = 36;
pub const WIDE_WIDTH: usize = 91;

/// Selectable AI menubar / GIF logo skins (all strictly zero-rotation radial contraction).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LogoStyle {
    /// Claude · 达里奥 (12-ray organic starburst)
    #[default]
    Claude,
    /// Claude Code 字符星芒 (6-stage CLI spinner · ✢ ✳ ∗ ✻ ✽ morphing smoothly with t)
    ClaudeCode,
    /// OpenAI · 奥特曼 (6-fold interwoven hexagon blossom knot with aperture squeeze)
    OpenAI,
    /// Gemini · 四角星 (4-pointed concave astroid sparkle)
    Gemini,
}

impl LogoStyle {
    pub const ALL: [LogoStyle; 4] = [
        LogoStyle::Claude,
        LogoStyle::ClaudeCode,
        LogoStyle::OpenAI,
        LogoStyle::Gemini,
    ];

    pub fn brand_rgb(self) -> [u8; 3] {
        match self {
            LogoStyle::Claude => [0xD9, 0x77, 0x57],
            LogoStyle::ClaudeCode => [0xD9, 0x77, 0x57],
            LogoStyle::OpenAI => [0x10, 0xA3, 0x7F],
            LogoStyle::Gemini => [0x42, 0x85, 0xF4],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LogoStyle::Claude => "Claude · 达里奥",
            LogoStyle::ClaudeCode => "Claude Code 字符星芒",
            LogoStyle::OpenAI => "OpenAI · 奥特曼",
            LogoStyle::Gemini => "Gemini · 四角星",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            LogoStyle::Claude => "claude",
            LogoStyle::ClaudeCode => "claude_code",
            LogoStyle::OpenAI => "openai",
            LogoStyle::Gemini => "gemini",
        }
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * (1.0 - h) + a * h - k * h * (1.0 - h)
}

#[inline]
fn sd_tapered_capsule(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r0: f32, r1: f32) -> f32 {
    let vx = x1 - x0;
    let vy = y1 - y0;
    let ux = px - x0;
    let uy = py - y0;
    let denom = vx * vx + vy * vy;
    let h = if denom > 1e-9 {
        ((ux * vx + uy * vy) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ux - vx * h;
    let cy = uy - vy * h;
    let dist = (cx * cx + cy * cy).sqrt();
    let r = r0 + (r1 - r0) * h;
    dist - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let ux = px - ax;
    let uy = py - ay;
    let denom = vx * vx + vy * vy;
    let h = if denom > 1e-9 {
        ((ux * vx + uy * vy) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ux - vx * h;
    let cy = uy - vy * h;
    (cx * cx + cy * cy).sqrt()
}

#[inline]
fn sd_arc(px: f32, py: f32, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> f32 {
    let dx = px - cx;
    let dy = py - cy;
    let mut ang = dy.atan2(dx);
    while ang < a0 {
        ang += TAU;
    }
    while ang >= a0 + TAU {
        ang -= TAU;
    }
    if ang <= a1 {
        ((dx * dx + dy * dy).sqrt() - r).abs()
    } else {
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let d0 = (px - (cx + r * c0)).hypot(py - (cy + r * s0));
        let d1 = (px - (cx + r * c1)).hypot(py - (cy + r * s1));
        d0.min(d1)
    }
}

/// Precomputed per-frame geometry for fast pixel evaluation across any canvas size.
enum StyleGeom {
    Claude {
        core_r: f32,
        smooth_k: f32,
        rays: [(f32, f32, f32, f32, f32, f32); 12],
    },
    ClaudeCode {
        i0: usize,
        i1: usize,
        frac: f32,
    },
    OpenAI {
        scale: f32,
        d_center: f32,
        h_hex: f32,
        r_arc: f32,
        half_w: f32,
        a_start: f32,
        a_end: f32,
    },
    Gemini {
        r_outer: f32,
        tip_r: f32,
        power: f32,
    },
}

/// 12-ray organic starburst angles (deg), length multipliers, and tip-width multipliers.
const CLAUDE_RAYS: [(f32, f32, f32); 12] = [
    (8.0, 0.90, 0.96),
    (39.0, 1.00, 1.04),
    (67.0, 0.86, 0.92),
    (95.0, 0.98, 1.00),
    (123.0, 0.95, 0.98),
    (150.0, 0.92, 0.94),
    (184.0, 1.04, 1.04),
    (217.0, 0.98, 1.00),
    (248.0, 1.03, 1.02),
    (280.0, 1.02, 1.02),
    (311.0, 0.94, 0.96),
    (342.0, 0.88, 0.92),
];

/// Precomputed cos/sin table for 6-fold symmetry (0, 60, 120, 180, 240, 300 deg).
const HEX_CS: [(f32, f32); 6] = [
    (1.0, 0.0),
    (0.5, 0.866_025_4),
    (-0.5, 0.866_025_4),
    (-1.0, 0.0),
    (-0.5, -0.866_025_4),
    (0.5, -0.866_025_4),
];

impl StyleGeom {
    fn new(style: LogoStyle, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        match style {
            LogoStyle::Claude => {
                let core_r = 5.4 - 2.3 * t;
                let inner_r = core_r * 0.42;
                let base_len = 14.5 - 7.3 * t;
                let base_w = 0.90 - 0.16 * t;
                let tip_w = 1.72 - 0.68 * t;
                let smooth_k = 0.60 * (1.0 - 0.45 * t);

                let mut rays = [(0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32); 12];
                for (slot, &(deg, lf, wf)) in rays.iter_mut().zip(CLAUDE_RAYS.iter()) {
                    let ang = deg.to_radians();
                    let (sa, ca) = ang.sin_cos();
                    let r_len = base_len * (lf * (1.0 - 0.14 * t) + 0.14 * t);
                    *slot = (
                        18.0 + inner_r * ca,
                        18.0 + inner_r * sa,
                        18.0 + r_len * ca,
                        18.0 + r_len * sa,
                        base_w * wf,
                        tip_w * wf,
                    );
                }
                Self::Claude {
                    core_r,
                    smooth_k,
                    rays,
                }
            }
            LogoStyle::ClaudeCode => {
                // 6-stage CLI spinner: t=0 -> ✽ (5), t=1 -> · (0)
                let s = (1.0 - t) * 5.0;
                let i0 = (s.floor() as usize).min(4);
                let i1 = i0 + 1;
                let frac = smoothstep(0.0, 1.0, s - i0 as f32);
                Self::ClaudeCode { i0, i1, frac }
            }
            LogoStyle::OpenAI => {
                let scale = 1.0 - 0.32 * t;
                let d_center = 6.95 + 0.15 * t;
                let h_hex = 3.475 * (1.0 - 0.36 * t);
                let r_arc = 0.5 * d_center + h_hex;
                let half_w = 1.38 + 0.16 * t;
                let cos_a = ((h_hex - d_center) / r_arc).clamp(-0.999, 0.999);
                let a_start = FRAC_PI_3 - cos_a.acos();
                let a_end = PI;
                Self::OpenAI {
                    scale,
                    d_center,
                    h_hex,
                    r_arc,
                    half_w,
                    a_start,
                    a_end,
                }
            }
            LogoStyle::Gemini => {
                let tip_r = 0.55 + 0.15 * t;
                let r_outer = 15.45 - 7.75 * t;
                let power = 0.58 - 0.04 * t;
                Self::Gemini {
                    r_outer,
                    tip_r,
                    power,
                }
            }
        }
    }

    #[inline]
    fn alpha_at(&self, px: f32, py: f32, px_size: f32) -> f32 {
        match *self {
            StyleGeom::Claude {
                core_r,
                smooth_k,
                ref rays,
            } => {
                let dx = px - 18.0;
                let dy = py - 18.0;
                let mut d = (dx * dx + dy * dy).sqrt() - core_r;
                for &(x0, y0, x1, y1, r0, r1) in rays {
                    let d_ray = sd_tapered_capsule(px, py, x0, y0, x1, y1, r0, r1);
                    d = smin(d, d_ray, smooth_k);
                }
                (-d / px_size + 0.5).clamp(0.0, 1.0)
            }
            StyleGeom::ClaudeCode { i0, i1, frac } => {
                let x = px - 18.0;
                let y = py - 18.0;
                let mut d = sdf_cc_blended(x, y, i0, i1, frac);
                if frac > 1e-4 && frac < 1.0 - 1e-4 && d.abs() < px_size * 2.5 {
                    let e = (px_size * 0.25).max(0.05);
                    let gx = (sdf_cc_blended(x + e, y, i0, i1, frac)
                        - sdf_cc_blended(x - e, y, i0, i1, frac))
                        / (2.0 * e);
                    let gy = (sdf_cc_blended(x, y + e, i0, i1, frac)
                        - sdf_cc_blended(x, y - e, i0, i1, frac))
                        / (2.0 * e);
                    let g = gx.hypot(gy).max(0.25);
                    d /= g;
                }
                (-d / px_size + 0.5).clamp(0.0, 1.0)
            }
            StyleGeom::OpenAI {
                scale,
                d_center,
                h_hex,
                r_arc,
                half_w,
                a_start,
                a_end,
            } => {
                let x = (px - 18.0) / scale;
                let y = (py - 18.0) / scale;

                const INV_SQRT3: f32 = 0.577_350_26;
                const HALF_SQRT3: f32 = 0.866_025_4;
                let cx = 0.5 * d_center;
                let cy = HALF_SQRT3 * d_center;
                let y_hex = -h_hex * INV_SQRT3;

                let mut min_d = f32::MAX;
                for &(ck, sk) in &HEX_CS {
                    let lx = x * ck + y * sk;
                    let ly = -x * sk + y * ck;
                    let d_seg = sd_segment(lx, ly, -h_hex, y_hex, -h_hex, cy);
                    let d_arc = sd_arc(lx, ly, cx, cy, r_arc, a_start, a_end);
                    min_d = min_d.min(d_seg).min(d_arc);
                }
                let d_screen = (min_d - half_w) * scale;
                (-d_screen / px_size + 0.5).clamp(0.0, 1.0)
            }
            StyleGeom::Gemini {
                r_outer,
                tip_r,
                power,
            } => {
                let x = (px - 18.0).abs();
                let y = (py - 18.0).abs();

                let eps = 0.04;
                let nx = (x + eps) / r_outer;
                let ny = (y + eps) / r_outer;
                let f = nx.powf(power) + ny.powf(power) - 1.0;
                let gx = (power / r_outer) * nx.powf(power - 1.0);
                let gy = (power / r_outer) * ny.powf(power - 1.0);
                let grad = gx.hypot(gy).max(1e-6);
                let mut d = f / grad - tip_r;
                d = d.max(x.max(y) - (r_outer + tip_r));
                (-d / px_size + 0.5).clamp(0.0, 1.0)
            }
        }
    }
}

#[inline]
fn sdf_star_spokes(
    x: f32,
    y: f32,
    n: usize,
    outer_r: f32,
    base_w: f32,
    tip_w: f32,
    core_r: f32,
    rot_rad: f32,
    inner_start: f32,
) -> f32 {
    let mut d = x.hypot(y) - core_r;
    let step = TAU / n as f32;
    for i in 0..n {
        let (sa, ca) = (i as f32 * step + rot_rad).sin_cos();
        let d_ray = sd_tapered_capsule(
            x,
            y,
            inner_start * ca,
            inner_start * sa,
            outer_r * ca,
            outer_r * sa,
            base_w,
            tip_w,
        );
        d = d.min(d_ray);
    }
    d
}

/// Analytical SDF for the 6 Claude Code CLI spinner stages:
/// 0 = `·`, 1 = `✢`, 2 = `✳`, 3 = `∗`, 4 = `✻`, 5 = `✽`.
#[inline]
fn sdf_cc_stage(x: f32, y: f32, stage: usize) -> f32 {
    match stage {
        0 => x.hypot(y) - 3.6,
        1 => sdf_star_spokes(x, y, 4, 9.5, 1.05, 2.35, 2.5, 0.0, 1.5),
        2 => sdf_star_spokes(x, y, 8, 11.8, 1.18, 1.18, 2.8, 0.0, 1.0),
        3 => sdf_star_spokes(x, y, 6, 13.0, 1.48, 1.48, 2.9, FRAC_PI_6, 0.8),
        4 => sdf_star_spokes(x, y, 6, 14.0, 0.98, 2.48, 3.1, FRAC_PI_6, 1.8),
        _ => sdf_star_spokes(x, y, 6, 14.6, 1.28, 3.38, 3.5, FRAC_PI_6, 2.2),
    }
}

#[inline]
fn sdf_cc_blended(x: f32, y: f32, i0: usize, i1: usize, frac: f32) -> f32 {
    if frac <= 1e-4 {
        sdf_cc_stage(x, y, i0)
    } else if frac >= 1.0 - 1e-4 {
        sdf_cc_stage(x, y, i1)
    } else {
        sdf_cc_stage(x, y, i0) * (1.0 - frac) + sdf_cc_stage(x, y, i1) * frac
    }
}

/// Evaluates logo alpha in `[0.0, 1.0]` at canonical 36×36 coordinates `(px, py)`
/// with pixel footprint `px_size` (`1.0` for 36×36, `36.0 / size` for scaled exports).
#[allow(dead_code)]
pub fn eval_alpha(style: LogoStyle, px: f32, py: f32, t: f32, px_size: f32) -> f32 {
    StyleGeom::new(style, t).alpha_at(px, py, px_size)
}

/// Renders a high-resolution `size × size` RGBA8888 bitmap of `style` at contraction `t ∈ [0, 1]`.
#[allow(dead_code)]
pub fn render_rgba_scaled(style: LogoStyle, t: f32, size: u32, color: [u8; 3]) -> Vec<u8> {
    let s = size.max(1) as usize;
    let px_size = ICON_WIDTH as f32 / s as f32;
    let geom = StyleGeom::new(style, t);
    let [r, g, b] = color;
    let mut rgba = Vec::with_capacity(s * s * 4);

    for y in 0..s {
        let py = (y as f32 + 0.5) * px_size;
        for x in 0..s {
            let px = (x as f32 + 0.5) * px_size;
            let a = geom.alpha_at(px, py, px_size);
            rgba.push(r);
            rgba.push(g);
            rgba.push(b);
            rgba.push((a * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    rgba
}

/// Renders a high-resolution `size × size` alpha mask in `[0.0, 1.0]` (used by GIF export).
pub(crate) fn render_alpha_scaled(style: LogoStyle, t: f32, size: u32) -> Vec<f32> {
    let s = size.max(1) as usize;
    let px_size = ICON_WIDTH as f32 / s as f32;
    let geom = StyleGeom::new(style, t);
    let mut alpha = Vec::with_capacity(s * s);
    for y in 0..s {
        let py = (y as f32 + 0.5) * px_size;
        for x in 0..s {
            let px = (x as f32 + 0.5) * px_size;
            alpha.push(geom.alpha_at(px, py, px_size));
        }
    }
    alpha
}

/// Renders the 36px-tall menubar icon (and optional CoreText countdown text) into RGBA8888.
pub fn render_rgba(
    style: LogoStyle,
    t: f32,
    dot: bool,
    text: Option<&str>,
    color: Option<[u8; 3]>,
) -> (Vec<u8>, u32) {
    let w = if text.is_some() { WIDE_WIDTH } else { ICON_WIDTH };
    let mut alpha = vec![0.0f32; w * ICON_HEIGHT];
    let geom = StyleGeom::new(style, t);

    for y in 0..ICON_HEIGHT {
        let py = y as f32 + 0.5;
        let dy_d = py - 4.6;
        let dy_d2 = dy_d * dy_d;

        for x in 0..ICON_WIDTH {
            let px = x as f32 + 0.5;
            let mut a = geom.alpha_at(px, py, 1.0);

            // Sit-reminder badge dot at (31.4, 4.6) with 5.8px halo cutout and 4.2px dot
            if dot {
                let dx_d = px - 31.4;
                let dist_d = (dx_d * dx_d + dy_d2).sqrt();
                a *= (dist_d - 5.8 + 0.5).clamp(0.0, 1.0);
                a = a.max((4.2 - dist_d + 0.5).clamp(0.0, 1.0));
            }

            alpha[y * w + x] = a;
        }
    }

    if let Some(txt) = text {
        text_render::blit_text(&mut alpha, w, ICON_HEIGHT, txt);
    }

    let [r, g, b] = color.unwrap_or([0, 0, 0]);
    let mut rgba = Vec::with_capacity(w * ICON_HEIGHT * 4);
    for a in alpha {
        rgba.push(r);
        rgba.push(g);
        rgba.push(b);
        rgba.push((a * 255.0).round().clamp(0.0, 255.0) as u8);
    }
    (rgba, w as u32)
}

pub fn render_icon(
    style: LogoStyle,
    t: f32,
    dot: bool,
    text: Option<&str>,
    color: Option<[u8; 3]>,
) -> Icon {
    let (rgba, w) = render_rgba(style, t, dot, text, color);
    Icon::from_rgba(rgba, w, ICON_HEIGHT as u32).expect("icon")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha_sum(rgba: &[u8]) -> u64 {
        rgba.chunks_exact(4).map(|px| px[3] as u64).sum()
    }

    #[test]
    fn all_four_ai_styles_render_menubar_wide_and_dot() {
        assert_eq!(LogoStyle::ALL.len(), 4);
        for style in LogoStyle::ALL {
            let (rgba, w) = render_rgba(style, 0.0, false, None, Some(style.brand_rgb()));
            assert_eq!(w, 36);
            assert_eq!(rgba.len(), 36 * 36 * 4);
            assert!(alpha_sum(&rgba) > 10_000, "{style:?} open icon too sparse");

            let (wide, ww) = render_rgba(style, 0.5, false, Some("收 5"), Some(style.brand_rgb()));
            assert_eq!(ww, 91);
            assert_eq!(wide.len(), 91 * 36 * 4);

            // Text area [38..91] must contain rendered text alpha on macOS (CoreText).
            #[cfg(target_os = "macos")]
            {
                let mut text_alpha: u64 = 0;
                for y in 0..ICON_HEIGHT {
                    for x in 38..WIDE_WIDTH {
                        text_alpha += wide[(y * WIDE_WIDTH + x) * 4 + 3] as u64;
                    }
                }
                assert!(text_alpha > 8_000, "{style:?} wide text missing");
            }

            let (dotted, _) = render_rgba(style, 0.0, true, None, None);
            // Dot center at (31, 4) must be opaque
            assert_eq!(dotted[(4 * 36 + 31) * 4 + 3], 255);
        }
    }

    #[test]
    fn all_ai_styles_visibly_contract_from_open_to_squeezed() {
        for style in LogoStyle::ALL {
            let open = render_rgba_scaled(style, 0.0, 128, style.brand_rgb());
            let tight = render_rgba_scaled(style, 1.0, 128, style.brand_rgb());
            assert_eq!(open.len(), 128 * 128 * 4);
            assert_eq!(tight.len(), 128 * 128 * 4);
            let sum_open = alpha_sum(&open);
            let sum_tight = alpha_sum(&tight);
            assert!(sum_tight > 20_000, "{style:?} vanished when squeezed");
            assert!(
                sum_tight < (sum_open * 75) / 100,
                "{style:?} did not contract enough: open={sum_open}, tight={sum_tight}"
            );
        }
    }

    #[test]
    fn no_rotation_during_contraction() {
        for t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            // Gemini: 4 points stay locked to N/E/S/W (exact x & y reflection symmetry)
            let g_left = eval_alpha(LogoStyle::Gemini, 15.0, 12.0, t, 0.25);
            let g_right = eval_alpha(LogoStyle::Gemini, 21.0, 12.0, t, 0.25);
            assert!(
                (g_left - g_right).abs() < 1e-4,
                "Gemini rotated at t={t}: left={g_left}, right={g_right}"
            );

            // ClaudeCode: symmetric across both vertical and horizontal axes at every t
            let cc_left = eval_alpha(LogoStyle::ClaudeCode, 14.0, 11.0, t, 0.25);
            let cc_right = eval_alpha(LogoStyle::ClaudeCode, 22.0, 11.0, t, 0.25);
            assert!(
                (cc_left - cc_right).abs() < 1e-4,
                "ClaudeCode rotated at t={t}: left={cc_left}, right={cc_right}"
            );
        }

        // Claude: ray directions stay identical between t=0 and t=1
        let g0 = StyleGeom::new(LogoStyle::Claude, 0.0);
        let g1 = StyleGeom::new(LogoStyle::Claude, 1.0);
        if let (StyleGeom::Claude { rays: r0, .. }, StyleGeom::Claude { rays: r1, .. }) = (g0, g1) {
            for (a, b) in r0.iter().zip(r1.iter()) {
                let ang0 = (a.3 - a.1).atan2(a.2 - a.0);
                let ang1 = (b.3 - b.1).atan2(b.2 - b.0);
                assert!((ang0 - ang1).abs() < 1e-5, "Claude ray rotated: {ang0} vs {ang1}");
            }
        }
    }

    #[test]
    fn metadata_and_serde_roundtrip() {
        for style in LogoStyle::ALL {
            assert!(!style.label().is_empty());
            assert!(!style.slug().is_empty());
            let json = serde_json::to_string(&style).expect("serialize");
            let back: LogoStyle = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(back, style);
        }
        assert_eq!(LogoStyle::Claude.brand_rgb(), [0xD9, 0x77, 0x57]);
        assert_eq!(LogoStyle::ClaudeCode.brand_rgb(), [0xD9, 0x77, 0x57]);
        assert_eq!(LogoStyle::OpenAI.brand_rgb(), [0x10, 0xA3, 0x7F]);
        assert_eq!(LogoStyle::Gemini.brand_rgb(), [0x42, 0x85, 0xF4]);
    }
}
