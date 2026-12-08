use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};
use std::f32::consts::TAU;
use std::num::NonZero;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: u32 = 44_100;
pub const AUDIO_IDLE_DROP_SECS: u64 = 3;

const NOTE_C5: f32 = 523.251;
const NOTE_E5: f32 = 659.255;
const NOTE_G5: f32 = 783.991;
const NOTE_A5: f32 = 880.000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Tick,
    Squeeze,
    Relax,
    Done,
}

#[inline]
fn triangle_wave(phase_rad: f32) -> f32 {
    let p = (phase_rad / TAU).rem_euclid(1.0);
    if p < 0.25 {
        4.0 * p
    } else if p < 0.75 {
        2.0 - 4.0 * p
    } else {
        4.0 * p - 4.0
    }
}

#[inline]
fn smooth_ramp(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Applies short edge fades to guarantee click-free start and end.
fn apply_edge_fades(samples: &mut [f32], fade_in_ms: f32, fade_out_ms: f32) {
    let n = samples.len();
    if n == 0 {
        return;
    }
    let fade_in = ((fade_in_ms * 0.001 * SAMPLE_RATE as f32).round() as usize).min(n / 2);
    let fade_out = ((fade_out_ms * 0.001 * SAMPLE_RATE as f32).round() as usize).min(n / 2);

    for (i, s) in samples.iter_mut().take(fade_in).enumerate() {
        let u = i as f32 / fade_in.max(1) as f32;
        *s *= smooth_ramp(u);
    }
    for i in 0..fade_out {
        let idx = n - 1 - i;
        let u = i as f32 / fade_out.max(1) as f32;
        samples[idx] *= smooth_ramp(u);
    }
    samples[0] = 0.0;
    samples[n - 1] = 0.0;
}

/// Synthesizes an original, office-friendly procedural audio cue (44.1 kHz mono f32).
pub fn synthesize_cue(cue: Cue) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    match cue {
        Cue::Tick => {
            // Soft warm wooden/marimba click (~80ms, 880 Hz + subtle 2nd harmonic)
            let dur_secs = 0.080;
            let len = (dur_secs * sr).round() as usize;
            let mut out = Vec::with_capacity(len);
            for i in 0..len {
                let t = i as f32 / sr;
                let attack = smooth_ramp(t / 0.003);
                let env1 = attack * (-t * 48.0).exp();
                let env2 = attack * (-t * 85.0).exp();
                let env_wood = attack * (-t * 140.0).exp();

                let body = (TAU * NOTE_A5 * t).sin() * env1;
                let harmonic2 = (TAU * (NOTE_A5 * 2.0) * t).sin() * 0.22 * env2;
                let overtone = (TAU * (NOTE_A5 * 2.756) * t).sin() * 0.10 * env_wood;
                out.push(((body + harmonic2 + overtone) * 0.20).clamp(-1.0, 1.0));
            }
            apply_edge_fades(&mut out, 1.5, 8.0);
            out
        }
        Cue::Squeeze => {
            // Gentle rising two-tone harmonic swell (~260ms, C5 -> E5 soft sine + triangle blend)
            let dur_secs = 0.260;
            let len = (dur_secs * sr).round() as usize;
            let mut out = Vec::with_capacity(len);
            let mut phase = 0.0f32;
            let mut phase2 = 0.0f32;

            for i in 0..len {
                let t = i as f32 / sr;
                let glide_u = smooth_ramp((t - 0.035) / 0.130);
                let freq = NOTE_C5 + (NOTE_E5 - NOTE_C5) * glide_u;
                phase += TAU * freq / sr;
                phase2 += TAU * (freq * 2.0) / sr;

                let attack = smooth_ramp(t / 0.025);
                let decay = (-((t - 0.055).max(0.0)) * 7.8).exp();
                let env = attack * decay;

                let tone = 0.72 * phase.sin() + 0.28 * triangle_wave(phase);
                let shimmer = 0.14 * phase2.sin() * (-t * 12.0).exp();
                out.push(((tone + shimmer) * env * 0.21).clamp(-1.0, 1.0));
            }
            apply_edge_fades(&mut out, 4.0, 28.0);
            out
        }
        Cue::Relax => {
            // Gentle descending soft chime (~320ms, E5 -> C5 smooth fade)
            let dur_secs = 0.320;
            let len = (dur_secs * sr).round() as usize;
            let mut out = Vec::with_capacity(len);
            let mut phase = 0.0f32;
            let mut phase2 = 0.0f32;

            for i in 0..len {
                let t = i as f32 / sr;
                let glide_u = smooth_ramp((t - 0.030) / 0.165);
                let freq = NOTE_E5 + (NOTE_C5 - NOTE_E5) * glide_u;
                phase += TAU * freq / sr;
                phase2 += TAU * (freq * 2.0) / sr;

                let attack = smooth_ramp(t / 0.018);
                let decay = (-t * 6.5).exp();
                let env = attack * decay;

                let fundamental = phase.sin();
                let soft_oct = 0.12 * phase2.sin() * (-t * 11.0).exp();
                out.push(((fundamental + soft_oct) * env * 0.19).clamp(-1.0, 1.0));
            }
            apply_edge_fades(&mut out, 4.0, 35.0);
            out
        }
        Cue::Done => {
            // Pleasant 3-note warm triad chime (~650ms, C5 -> E5 -> G5 arpeggiated bell)
            let dur_secs = 0.650;
            let len = (dur_secs * sr).round() as usize;
            let mut out = vec![0.0f32; len];

            let notes = [
                (0.000f32, NOTE_C5, 0.16f32, 6.2f32),
                (0.115f32, NOTE_E5, 0.16f32, 6.0f32),
                (0.230f32, NOTE_G5, 0.19f32, 5.2f32),
            ];

            for &(onset, freq, gain, decay_rate) in &notes {
                let start_idx = (onset * sr).round() as usize;
                for (i, slot) in out.iter_mut().enumerate().skip(start_idx) {
                    let lt = (i - start_idx) as f32 / sr;
                    let attack = smooth_ramp(lt / 0.008);
                    let env = attack * (-lt * decay_rate).exp();
                    let env2 = attack * (-lt * (decay_rate * 1.9)).exp();
                    let env3 = attack * (-lt * (decay_rate * 2.8)).exp();

                    let s1 = (TAU * freq * lt).sin() * env;
                    let s2 = (TAU * (freq * 2.0) * lt).sin() * 0.24 * env2;
                    let s3 = (TAU * (freq * 3.0) * lt).sin() * 0.08 * env3;
                    *slot += (s1 + s2 + s3) * gain;
                }
            }

            for s in &mut out {
                *s = s.clamp(-1.0, 1.0);
            }
            apply_edge_fades(&mut out, 3.0, 50.0);
            out
        }
    }
}

fn cue_buffer(cue: Cue) -> SamplesBuffer {
    static TICK: OnceLock<SamplesBuffer> = OnceLock::new();
    static SQUEEZE: OnceLock<SamplesBuffer> = OnceLock::new();
    static RELAX: OnceLock<SamplesBuffer> = OnceLock::new();
    static DONE: OnceLock<SamplesBuffer> = OnceLock::new();

    let cell = match cue {
        Cue::Tick => &TICK,
        Cue::Squeeze => &SQUEEZE,
        Cue::Relax => &RELAX,
        Cue::Done => &DONE,
    };

    cell.get_or_init(|| {
        let channels = NonZero::new(1u16).expect("non-zero channel count");
        let rate = NonZero::new(SAMPLE_RATE).expect("non-zero sample rate");
        SamplesBuffer::new(channels, rate, synthesize_cue(cue))
    })
    .clone()
}

pub struct AudioPlayer {
    stream: Option<MixerDeviceSink>,
    sink: Option<Player>,
    last_play: Instant,
}

impl AudioPlayer {
    pub fn new() -> Self {
        Self {
            stream: None,
            sink: None,
            last_play: Instant::now(),
        }
    }

    pub fn play(&mut self, cue: Cue) {
        if self.stream.is_none() {
            if let Ok(stream) = DeviceSinkBuilder::open_default_sink() {
                let sink = Player::connect_new(stream.mixer());
                self.stream = Some(stream);
                self.sink = Some(sink);
            }
        }
        if let Some(sink) = &self.sink {
            let source = cue_buffer(cue);
            sink.stop();
            sink.append(source);
            sink.play();
            self.last_play = Instant::now();
        }
    }

    pub fn maybe_release(&mut self) {
        if self.stream.is_some()
            && self.last_play.elapsed() > Duration::from_secs(AUDIO_IDLE_DROP_SECS)
        {
            self.sink = None;
            self.stream = None;
        }
    }

    pub fn is_stream_open(&self) -> bool {
        self.stream.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;

    #[test]
    fn all_cues_have_expected_durations_and_gentle_levels() {
        let cases = [
            (Cue::Tick, 0.080f32),
            (Cue::Squeeze, 0.260f32),
            (Cue::Relax, 0.320f32),
            (Cue::Done, 0.650f32),
        ];

        for (cue, expected_secs) in cases {
            let samples = synthesize_cue(cue);
            let actual_secs = samples.len() as f32 / SAMPLE_RATE as f32;
            assert!(
                (actual_secs - expected_secs).abs() < 0.005,
                "{cue:?} duration mismatch: {actual_secs} vs {expected_secs}"
            );

            assert!(samples.iter().all(|s| s.is_finite()));
            let peak = samples
                .iter()
                .fold(0.0f32, |acc, &s| acc.max(s.abs()));
            assert!(
                (0.08..=0.45).contains(&peak),
                "{cue:?} peak {peak} outside office-friendly range"
            );

            let rms = (samples.iter().map(|&s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
            assert!(rms > 0.01, "{cue:?} RMS too quiet: {rms}");

            // Click-free start and end
            assert_eq!(samples[0], 0.0, "{cue:?} should start at 0.0");
            assert_eq!(samples[samples.len() - 1], 0.0, "{cue:?} should end at 0.0");

            // Rodio SamplesBuffer construction succeeds cleanly
            let buf = cue_buffer(cue);
            assert_eq!(buf.channels().get(), 1);
            assert_eq!(buf.sample_rate().get(), SAMPLE_RATE);
            assert!(buf.total_duration().is_some());
        }
    }
}
