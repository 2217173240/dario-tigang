use crate::icon::{self, LogoStyle};
use gif::{DisposalMethod, Encoder, Frame, Repeat};
use std::borrow::Cow;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

/// Default square resolution (px) for exported transparent GIF stickers.
pub const DEFAULT_GIF_SIZE: u16 = 128;

/// Frame delay in centiseconds (3 = 30ms ≈ 33.3fps, universally smooth in WeChat/macOS/browsers).
const FRAME_DELAY_CS: u16 = 3;

/// Clean alpha threshold for 1-bit GIF transparency (avoids white/black edge fringes on any bubble bg).
const ALPHA_THRESHOLD: f32 = 0.48;

/// Smooth looping squeeze-hold-relax curve for `phase ∈ [0.0, 1.0)`.
/// 0.00..0.20: fast cubic ease-out squeeze (0 -> 1)
/// 0.20..0.40: tight hold (1.0)
/// 0.40..0.74: smooth cubic ease-out relax (1 -> 0)
/// 0.74..1.00: relaxed rest (0.0)
pub fn squeeze_wave(phase: f32) -> f32 {
    let p = phase.rem_euclid(1.0);
    if p < 0.20 {
        let u = p / 0.20;
        1.0 - (1.0 - u).powi(3)
    } else if p < 0.40 {
        1.0
    } else if p < 0.74 {
        let u = (p - 0.40) / 0.34;
        (1.0 - u).powi(3)
    } else {
        0.0
    }
}

/// Crisp ping-pong wave for Claude Code 6-stage CLI spinner (`✽ → ✻ → ∗ → ✳ → ✢ → · → ... → ✽`).
pub fn claude_code_wave(phase: f32) -> f32 {
    let p = phase.rem_euclid(1.0);
    if p < 0.42 {
        let u = p / 0.42;
        u * u * (3.0 - 2.0 * u)
    } else if p < 0.52 {
        1.0
    } else if p < 0.90 {
        let u = (p - 0.52) / 0.38;
        1.0 - (u * u * (3.0 - 2.0 * u))
    } else {
        0.0
    }
}

/// Exports a single transparent-background looping squeeze-hold-relax GIF for `style`.
pub fn export_single_gif(style: LogoStyle, path: &Path, size: u16) -> Result<(), String> {
    let [r, g, b] = style.brand_rgb();
    // 2-entry power-of-two global palette: index 0 = transparent, index 1 = pure brand RGB
    let palette: [u8; 6] = [0, 0, 0, r, g, b];

    let file = File::create(path)
        .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = Encoder::new(&mut writer, size, size, &palette)
        .map_err(|e| format!("failed to init GIF encoder for {}: {e}", path.display()))?;
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|e| format!("failed to set GIF repeat for {}: {e}", path.display()))?;

    let frame_count: usize = if style == LogoStyle::ClaudeCode { 42 } else { 60 };
    let px_count = size as usize * size as usize;

    for i in 0..frame_count {
        let phase = i as f32 / frame_count as f32;
        let t = if style == LogoStyle::ClaudeCode {
            claude_code_wave(phase)
        } else {
            squeeze_wave(phase)
        };

        let alpha = icon::render_alpha_scaled(style, t, size as u32);
        let mut indices = Vec::with_capacity(px_count);
        for a in alpha {
            indices.push(if a >= ALPHA_THRESHOLD { 1 } else { 0 });
        }

        let mut frame = Frame::default();
        frame.width = size;
        frame.height = size;
        frame.delay = FRAME_DELAY_CS;
        frame.dispose = DisposalMethod::Background;
        frame.transparent = Some(0);
        frame.buffer = Cow::Owned(indices);

        encoder
            .write_frame(&frame)
            .map_err(|e| format!("failed to write GIF frame {i} for {}: {e}", path.display()))?;
    }

    Ok(())
}

/// Exports the combined horizontal 3-in-a-row "北美御三家" GIF (Claude + OpenAI + Gemini)
/// pulsing together in a synchronized wave on a transparent background.
pub fn export_trio_gif(path: &Path, tile_size: u16) -> Result<(), String> {
    let styles = [LogoStyle::Claude, LogoStyle::OpenAI, LogoStyle::Gemini];
    let phase_offsets = [0.0f32, 0.10, 0.20];

    let [r0, g0, b0] = styles[0].brand_rgb();
    let [r1, g1, b1] = styles[1].brand_rgb();
    let [r2, g2, b2] = styles[2].brand_rgb();
    // 4-entry power-of-two global palette: 0 = transparent, 1 = Claude, 2 = OpenAI, 3 = Gemini
    let palette: [u8; 12] = [0, 0, 0, r0, g0, b0, r1, g1, b1, r2, g2, b2];

    let width = tile_size
        .checked_mul(3)
        .ok_or_else(|| "tile_size overflow".to_string())?;
    let height = tile_size;

    let file = File::create(path)
        .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = Encoder::new(&mut writer, width, height, &palette)
        .map_err(|e| format!("failed to init trio GIF encoder for {}: {e}", path.display()))?;
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|e| format!("failed to set trio GIF repeat for {}: {e}", path.display()))?;

    let frame_count: usize = 60;
    let ts = tile_size as usize;
    let w = width as usize;
    let h = height as usize;

    for i in 0..frame_count {
        let base_phase = i as f32 / frame_count as f32;
        let mut indices = vec![0u8; w * h];

        for (slot, (&style, &offset)) in styles.iter().zip(phase_offsets.iter()).enumerate() {
            let t = squeeze_wave(base_phase - offset);
            let alpha = icon::render_alpha_scaled(style, t, tile_size as u32);
            let color_idx = (slot + 1) as u8;
            let x_off = slot * ts;
            for y in 0..ts {
                let src_row = y * ts;
                let dst_row = y * w + x_off;
                for x in 0..ts {
                    if alpha[src_row + x] >= ALPHA_THRESHOLD {
                        indices[dst_row + x] = color_idx;
                    }
                }
            }
        }

        let mut frame = Frame::default();
        frame.width = width;
        frame.height = height;
        frame.delay = FRAME_DELAY_CS;
        frame.dispose = DisposalMethod::Background;
        frame.transparent = Some(0);
        frame.buffer = Cow::Owned(indices);

        encoder
            .write_frame(&frame)
            .map_err(|e| format!("failed to write trio GIF frame {i}: {e}"))?;
    }

    Ok(())
}

/// Exports all 4 individual AI logo GIFs plus `beimei_yusanjia.gif` (5 GIFs total) into `out_dir`.
pub fn export_all_gifs(out_dir: &Path) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create output dir {}: {e}", out_dir.display()))?;

    let mut outputs = Vec::with_capacity(LogoStyle::ALL.len() + 1);
    for style in LogoStyle::ALL {
        let file_path = out_dir.join(format!("{}.gif", style.slug()));
        export_single_gif(style, &file_path, DEFAULT_GIF_SIZE)?;
        outputs.push(file_path);
    }

    let trio_path = out_dir.join("beimei_yusanjia.gif");
    export_trio_gif(&trio_path, DEFAULT_GIF_SIZE)?;
    outputs.push(trio_path);

    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_curves_stay_in_unit_interval() {
        assert!((squeeze_wave(0.0) - 0.0).abs() < 1e-5);
        assert!((squeeze_wave(0.30) - 1.0).abs() < 1e-5);
        assert!((squeeze_wave(0.90) - 0.0).abs() < 1e-5);

        assert!((claude_code_wave(0.0) - 0.0).abs() < 1e-5);
        assert!((claude_code_wave(0.47) - 1.0).abs() < 1e-5);
        assert!((claude_code_wave(0.95) - 0.0).abs() < 1e-5);

        for i in 0..100 {
            let p = i as f32 / 100.0;
            let a = squeeze_wave(p);
            let b = claude_code_wave(p);
            assert!((0.0..=1.0).contains(&a));
            assert!((0.0..=1.0).contains(&b));
        }
    }

    #[test]
    fn export_all_gifs_produces_five_valid_gif89a_files() {
        let dir = std::env::temp_dir().join(format!(
            "dario_tigang_gif_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);

        let files = export_all_gifs(&dir).expect("export_all_gifs");
        assert_eq!(files.len(), 5);

        let expected = [
            "claude.gif",
            "claude_code.gif",
            "openai.gif",
            "gemini.gif",
            "beimei_yusanjia.gif",
        ];
        for name in expected {
            let path = dir.join(name);
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("missing {name}: {e}"));
            assert!(bytes.len() > 512, "{name} unexpectedly tiny: {} bytes", bytes.len());
            assert_eq!(&bytes[..6], b"GIF89a", "{name} missing GIF89a header");
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
