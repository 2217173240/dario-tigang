use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const TEXT_BOX_X: usize = 38;
pub const TEXT_BOX_W: usize = 53;
pub const TEXT_BOX_H: usize = 36;

/// Renders `text` into a cached `TEXT_BOX_W × TEXT_BOX_H` (`53 × 36`) alpha mask in `[0.0, 1.0]`
/// using native macOS CoreText + CoreGraphics, and composites it into `dst` (stride `dst_w`)
/// starting at `x = TEXT_BOX_X`.
pub fn blit_text(dst: &mut [f32], dst_w: usize, dst_h: usize, text: &str) {
    if text.trim().is_empty() || dst_h < TEXT_BOX_H || dst_w < TEXT_BOX_X + TEXT_BOX_W {
        return;
    }

    static CACHE: OnceLock<Mutex<HashMap<String, Vec<f32>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    let mask = {
        let mut map = cache.lock().expect("text cache lock poisoned");
        map.entry(text.to_string())
            .or_insert_with(|| render_text_mask(text))
            .clone()
    };

    for y in 0..TEXT_BOX_H {
        let src_row = y * TEXT_BOX_W;
        let dst_row = y * dst_w + TEXT_BOX_X;
        for x in 0..TEXT_BOX_W {
            let a = mask[src_row + x];
            if a > 0.0 {
                let idx = dst_row + x;
                dst[idx] = dst[idx].max(a);
            }
        }
    }
}

/// Renders `text` into a fresh `TEXT_BOX_W × TEXT_BOX_H` alpha mask in `[0.0, 1.0]`.
#[cfg(target_os = "macos")]
pub fn render_text_mask(text: &str) -> Vec<f32> {
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }

    const CGAFFINE_IDENTITY: CGAffineTransform = CGAffineTransform {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CG_IMAGE_ALPHA_NONE: u32 = 0;
    const K_CT_FONT_UI_FONT_SYSTEM: u32 = 2;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;

        fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            num_bytes: isize,
            encoding: u32,
            is_external_representation: u8,
        ) -> *const c_void;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFAttributedStringCreate(
            alloc: *const c_void,
            str_ref: *const c_void,
            attributes: *const c_void,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorSpaceCreateDeviceGray() -> *const c_void;
        fn CGColorSpaceRelease(space: *const c_void);
        fn CGColorCreateGenericGray(gray: f64, alpha: f64) -> *const c_void;
        fn CGColorRelease(color: *const c_void);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
        ) -> *mut c_void;
        fn CGContextRelease(c: *mut c_void);
        fn CGContextSetAllowsAntialiasing(c: *mut c_void, allows: bool);
        fn CGContextSetShouldAntialias(c: *mut c_void, should: bool);
        fn CGContextSetAllowsFontSmoothing(c: *mut c_void, allows: bool);
        fn CGContextSetShouldSmoothFonts(c: *mut c_void, should: bool);
        fn CGContextSetAllowsFontSubpixelPositioning(c: *mut c_void, allows: bool);
        fn CGContextSetShouldSubpixelPositionFonts(c: *mut c_void, should: bool);
        fn CGContextSetTextMatrix(c: *mut c_void, t: CGAffineTransform);
        fn CGContextSetTextPosition(c: *mut c_void, x: f64, y: f64);
    }

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        static kCTFontAttributeName: *const c_void;
        static kCTForegroundColorAttributeName: *const c_void;

        fn CTFontCreateWithName(
            name: *const c_void,
            size: f64,
            matrix: *const CGAffineTransform,
        ) -> *const c_void;
        fn CTFontCreateUIFontForLanguage(
            ui_type: u32,
            size: f64,
            language: *const c_void,
        ) -> *const c_void;
        fn CTLineCreateWithAttributedString(attr_string: *const c_void) -> *const c_void;
        fn CTLineGetTypographicBounds(
            line: *const c_void,
            ascent: *mut f64,
            descent: *mut f64,
            leading: *mut f64,
        ) -> f64;
        fn CTLineGetImageBounds(line: *const c_void, context: *mut c_void) -> CGRect;
        fn CTLineDraw(line: *const c_void, context: *mut c_void);
    }

    unsafe fn make_cf_string(s: &str) -> *const c_void {
        unsafe {
            CFStringCreateWithBytes(
                kCFAllocatorDefault,
                s.as_ptr(),
                s.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        }
    }

    unsafe fn make_font(size: f64) -> *const c_void {
        unsafe {
            let name = make_cf_string("PingFangSC-Semibold");
            let mut font = if !name.is_null() {
                let f = CTFontCreateWithName(name, size, ptr::null());
                CFRelease(name);
                f
            } else {
                ptr::null()
            };
            if font.is_null() {
                font = CTFontCreateUIFontForLanguage(K_CT_FONT_UI_FONT_SYSTEM, size, ptr::null());
            }
            font
        }
    }

    unsafe fn make_line(s: &str, font: *const c_void, color: *const c_void) -> *const c_void {
        unsafe {
            let cf_str = make_cf_string(s);
            if cf_str.is_null() {
                return ptr::null();
            }
            let keys = [kCTFontAttributeName, kCTForegroundColorAttributeName];
            let vals = [font, color];
            let attrs = CFDictionaryCreate(
                kCFAllocatorDefault,
                keys.as_ptr(),
                vals.as_ptr(),
                2,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            );
            let attr_str = CFAttributedStringCreate(kCFAllocatorDefault, cf_str, attrs);
            let line = if !attr_str.is_null() {
                CTLineCreateWithAttributedString(attr_str)
            } else {
                ptr::null()
            };
            if !attr_str.is_null() {
                CFRelease(attr_str);
            }
            if !attrs.is_null() {
                CFRelease(attrs);
            }
            CFRelease(cf_str);
            line
        }
    }

    unsafe fn measure_image_bounds(line: *const c_void, ctx: *mut c_void) -> CGRect {
        unsafe {
            CGContextSetTextPosition(ctx, 0.0, 0.0);
            CTLineGetImageBounds(line, ctx)
        }
    }

    unsafe fn measure_baseline_y(line: *const c_void, ctx: *mut c_void) -> f64 {
        unsafe {
            let bounds = measure_image_bounds(line, ctx);
            if bounds.size.height > 1.0 && bounds.size.height.is_finite() {
                let mid_y = bounds.origin.y + bounds.size.height * 0.5;
                (TEXT_BOX_H as f64) * 0.5 - mid_y
            } else {
                let mut ascent = 0.0f64;
                let mut descent = 0.0f64;
                let mut leading = 0.0f64;
                CTLineGetTypographicBounds(line, &mut ascent, &mut descent, &mut leading);
                (TEXT_BOX_H as f64) * 0.5 - (ascent - descent) * 0.5
            }
        }
    }

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![0.0; TEXT_BOX_W * TEXT_BOX_H];
    }

    let mut gray_buf = vec![0u8; TEXT_BOX_W * TEXT_BOX_H];

    unsafe {
        let color_space = CGColorSpaceCreateDeviceGray();
        if color_space.is_null() {
            return vec![0.0; TEXT_BOX_W * TEXT_BOX_H];
        }
        let ctx = CGBitmapContextCreate(
            gray_buf.as_mut_ptr() as *mut c_void,
            TEXT_BOX_W,
            TEXT_BOX_H,
            8,
            TEXT_BOX_W,
            color_space,
            K_CG_IMAGE_ALPHA_NONE,
        );
        if ctx.is_null() {
            CGColorSpaceRelease(color_space);
            return vec![0.0; TEXT_BOX_W * TEXT_BOX_H];
        }

        CGContextSetAllowsAntialiasing(ctx, true);
        CGContextSetShouldAntialias(ctx, true);
        CGContextSetAllowsFontSmoothing(ctx, false);
        CGContextSetShouldSmoothFonts(ctx, false);
        CGContextSetAllowsFontSubpixelPositioning(ctx, true);
        CGContextSetShouldSubpixelPositionFonts(ctx, true);
        CGContextSetTextMatrix(ctx, CGAFFINE_IDENTITY);

        let white = CGColorCreateGenericGray(1.0, 1.0);
        let base_font_size = if trimmed.chars().count() == 1 { 25.0 } else { 23.0 };
        let mut font = make_font(base_font_size);

        if !font.is_null() && !white.is_null() {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() == 2 && parts[1].chars().all(|c| c.is_ascii_digit()) {
                // Two-part countdown ("收 5", "放 3"): fix left/right slots so CJK glyph never jitters
                // as digits change width (e.g. "5" -> "4" -> "1").
                let line_left = make_line(parts[0], font, white);
                let line_right = make_line(parts[1], font, white);
                let ref_line = make_line("收 8", font, white);
                let baseline_y = if !ref_line.is_null() {
                    let by = measure_baseline_y(ref_line, ctx);
                    CFRelease(ref_line);
                    by
                } else if !line_left.is_null() {
                    measure_baseline_y(line_left, ctx)
                } else {
                    10.0
                };

                if !line_left.is_null() {
                    let b = measure_image_bounds(line_left, ctx);
                    let x = (15.0 - (b.origin.x + b.size.width * 0.5)).max(1.0);
                    CGContextSetTextPosition(ctx, x, baseline_y);
                    CTLineDraw(line_left, ctx);
                    CFRelease(line_left);
                }
                if !line_right.is_null() {
                    let b = measure_image_bounds(line_right, ctx);
                    let x = (39.5 - (b.origin.x + b.size.width * 0.5))
                        .min((TEXT_BOX_W as f64) - 1.5 - (b.origin.x + b.size.width));
                    CGContextSetTextPosition(ctx, x, baseline_y);
                    CTLineDraw(line_right, ctx);
                    CFRelease(line_right);
                }
            } else {
                // Single token ("完成", "3", "2", "1", etc.): center optically in 53x36 box.
                let mut line = make_line(trimmed, font, white);
                if !line.is_null() {
                    let mut bounds = measure_image_bounds(line, ctx);
                    let max_w = (TEXT_BOX_W as f64) - 3.0;
                    if bounds.size.width > max_w && bounds.size.width > 1.0 {
                        let scaled = (base_font_size * (max_w / bounds.size.width)).max(12.0);
                        CFRelease(line);
                        CFRelease(font);
                        font = make_font(scaled);
                        line = make_line(trimmed, font, white);
                        if !line.is_null() {
                            bounds = measure_image_bounds(line, ctx);
                        }
                    }

                    if !line.is_null() {
                        let baseline_y = measure_baseline_y(line, ctx);
                        let x = (TEXT_BOX_W as f64) * 0.5 - (bounds.origin.x + bounds.size.width * 0.5);
                        CGContextSetTextPosition(ctx, x, baseline_y);
                        CTLineDraw(line, ctx);
                        CFRelease(line);
                    }
                }
            }
        }

        if !font.is_null() {
            CFRelease(font);
        }
        if !white.is_null() {
            CGColorRelease(white);
        }
        CGContextRelease(ctx);
        CGColorSpaceRelease(color_space);
    }

    gray_buf.into_iter().map(|v| v as f32 / 255.0).collect()
}

#[cfg(not(target_os = "macos"))]
pub fn render_text_mask(_text: &str) -> Vec<f32> {
    vec![0.0; TEXT_BOX_W * TEXT_BOX_H]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn renders_crisp_countdown_strings() {
        for sample in ["收 5", "收 3", "放 2", "完成", "3", "2", "1"] {
            let mask = render_text_mask(sample);
            assert_eq!(mask.len(), TEXT_BOX_W * TEXT_BOX_H);
            let sum: f32 = mask.iter().sum();
            assert!(
                sum > 25.0,
                "rendered text {sample:?} unexpectedly blank (alpha sum={sum})"
            );
            let max_a = mask.iter().copied().fold(0.0f32, f32::max);
            assert!(
                max_a > 0.8,
                "rendered text {sample:?} peak alpha too faint ({max_a})"
            );
            // Verify vertical centering: ink exists in the middle band and is not clipped off-canvas
            let mut min_y = TEXT_BOX_H;
            let mut max_y = 0usize;
            for y in 0..TEXT_BOX_H {
                for x in 0..TEXT_BOX_W {
                    if mask[y * TEXT_BOX_W + x] > 0.2 {
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
            assert!(min_y < max_y, "{sample:?} has no visible ink bounds");
            let center_y = (min_y + max_y) as f32 * 0.5;
            assert!(
                (12.0..=24.0).contains(&center_y),
                "{sample:?} vertical center {center_y} out of expected range (min_y={min_y}, max_y={max_y})"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blit_text_populates_right_region_without_touching_icon_region() {
        let w = 91;
        let h = 36;
        let mut canvas = vec![0.0f32; w * h];
        blit_text(&mut canvas, w, h, "收 5");

        // Icon region [0..36] remains completely untouched
        let mut icon_ink = 0.0f32;
        for y in 0..h {
            for x in 0..36 {
                icon_ink += canvas[y * w + x];
            }
        }
        assert_eq!(icon_ink, 0.0);

        // Text region [38..91] has crisp ink in BOTH left (CJK) and right (digit) halves
        let mut left_ink = 0.0f32;
        let mut right_ink = 0.0f32;
        for y in 0..h {
            for x in TEXT_BOX_X..(TEXT_BOX_X + 27) {
                left_ink += canvas[y * w + x];
            }
            for x in (TEXT_BOX_X + 28)..w {
                right_ink += canvas[y * w + x];
            }
        }
        assert!(left_ink > 35.0, "left CJK slot too faint: {left_ink}");
        assert!(right_ink > 20.0, "right digit slot too faint: {right_ink}");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn non_macos_fallback_returns_empty_mask_safely() {
        let mask = render_text_mask("收 5");
        assert_eq!(mask.len(), TEXT_BOX_W * TEXT_BOX_H);
        assert!(mask.iter().all(|&a| a == 0.0));

        let mut canvas = vec![0.0f32; 91 * 36];
        blit_text(&mut canvas, 91, 36, "收 5");
        assert!(canvas.iter().all(|&a| a == 0.0));
    }
}
