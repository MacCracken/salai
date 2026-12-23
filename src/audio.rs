//! Audio asset preview and play-mode utilities powered by [`dhvani`].
//!
//! Provides audio inspection (waveform, loudness, duration) for the asset
//! browser and audio clock integration for play-mode simulation.

use dhvani::AudioBuffer;

/// Audio asset metadata for the inspector and asset browser.
#[derive(Debug, Clone)]
pub struct AudioInfo {
    /// Duration in seconds.
    pub duration_secs: f64,
    /// Number of audio channels.
    pub channels: u32,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Peak amplitude (0.0 to 1.0).
    pub peak: f32,
    /// RMS level.
    pub rms: f32,
    /// Approximate loudness in LUFS, see [`inspect_audio_with_loudness`].
    ///
    /// `None` if it was not computed, or the audio is silent.
    pub loudness_lufs: Option<f32>,
}

/// Inspect an audio buffer and return metadata.
#[must_use]
pub fn inspect_audio(buf: &AudioBuffer) -> AudioInfo {
    AudioInfo {
        duration_secs: buf.duration_secs(),
        channels: buf.channels(),
        sample_rate: buf.sample_rate(),
        peak: buf.peak(),
        rms: buf.rms(),
        loudness_lufs: None,
    }
}

/// Inspect an audio buffer with an approximate loudness measurement (slower).
///
/// The loudness is the level of the whole buffer. Unlike an EBU R128
/// measurement it has no frequency weighting and does not leave out silence, so
/// use it to compare similar sounds rather than to meet a loudness target.
#[must_use]
pub fn inspect_audio_with_loudness(buf: &AudioBuffer) -> AudioInfo {
    let lufs = dhvani::analysis::loudness_lufs(buf);
    AudioInfo {
        loudness_lufs: lufs.is_finite().then_some(lufs),
        ..inspect_audio(buf)
    }
}

/// Generate waveform visualization data for an audio buffer.
///
/// Returns (min, max) pairs per channel. Each pair covers a whole number of
/// samples, so the real resolution is `rate / ceil(rate / peaks_per_second)` for
/// a sample rate `rate`: slightly lower than requested unless it divides evenly.
pub fn waveform(buf: &AudioBuffer, peaks_per_second: u32) -> dhvani::analysis::WaveformData {
    dhvani::analysis::compute_waveform(buf, peaks_per_second)
}

/// Format duration as M:SS.mmm, or a placeholder if it is negative or not finite.
#[must_use]
pub fn format_duration(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "-:--.---".into();
    }
    // Rounded before splitting, so that 59.9996 s becomes 1:00.000.
    let ms = (secs * 1000.0).round() as u64;
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// Format a peak/RMS value as dB.
#[must_use]
#[inline]
pub fn amplitude_to_db_str(amp: f32) -> String {
    if amp.is_nan() {
        return "-- dB".into();
    }
    if amp <= 0.0 {
        return "-inf dB".into();
    }
    let db = dhvani::amplitude_to_db(amp);
    format!("{db:.1} dB")
}

/// Create an audio buffer from interleaved f32 samples.
pub fn buffer_from_samples(
    samples: Vec<f32>,
    channels: u32,
    sample_rate: u32,
) -> Result<AudioBuffer, dhvani::NadaError> {
    AudioBuffer::from_interleaved(samples, channels, sample_rate)
}

/// Peaks below this (-120 dB) count as silence.
const SILENCE_PEAK: f32 = 1e-6;

/// Normalize an audio buffer to a target peak.
///
/// Does nothing if the buffer is silent, or the target is negative, or either of
/// them is not finite.
pub fn normalize(buf: &mut AudioBuffer, target_peak: f32) {
    let peak = buf.peak();
    let usable = peak.is_finite() && peak >= SILENCE_PEAK;
    if !usable || !target_peak.is_finite() || target_peak < 0.0 {
        tracing::debug!(target_peak, peak, "buffer not normalized");
        return;
    }
    dhvani::dsp::normalize(buf, target_peak);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_buffer(freq: f32, duration_secs: f32, sample_rate: u32) -> AudioBuffer {
        let num_samples = (duration_secs * sample_rate as f32) as usize;
        let samples: Vec<f32> = (0..num_samples)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                (2.0 * std::f32::consts::PI * freq * t).sin()
            })
            .collect();
        AudioBuffer::from_interleaved(samples, 1, sample_rate).unwrap()
    }

    fn silence_buffer(frames: usize) -> AudioBuffer {
        AudioBuffer::silence(1, frames, 44100)
    }

    #[test]
    fn inspect_sine() {
        let buf = sine_buffer(440.0, 1.0, 44100);
        let info = inspect_audio(&buf);
        assert!((info.duration_secs - 1.0).abs() < 0.01);
        assert_eq!(info.channels, 1);
        assert_eq!(info.sample_rate, 44100);
        assert!(info.peak > 0.9);
        assert!(info.rms > 0.0);
        assert!(info.loudness_lufs.is_none());
    }

    #[test]
    fn inspect_with_loudness() {
        let buf = sine_buffer(440.0, 0.5, 44100);
        let info = inspect_audio_with_loudness(&buf);
        // Full-scale sine: a mean square of 1/2 is -3.01 dB, minus the 0.691 offset.
        let lufs = info.loudness_lufs.unwrap();
        assert!((lufs + 3.70).abs() < 0.05, "{lufs}");

        let silence = inspect_audio_with_loudness(&silence_buffer(44100));
        assert_eq!(silence.loudness_lufs, None);
    }

    #[test]
    fn inspect_silence() {
        let buf = silence_buffer(44100);
        let info = inspect_audio(&buf);
        assert_eq!(info.peak, 0.0);
        assert_eq!(info.rms, 0.0);
    }

    #[test]
    fn waveform_basic() {
        let buf = sine_buffer(440.0, 1.0, 44100);
        let wf = waveform(&buf, 100);
        assert!(!wf.channels.is_empty());
        assert_eq!(wf.peaks_per_second, 100);
    }

    #[test]
    fn format_duration_basic() {
        assert_eq!(format_duration(0.0), "0:00.000");
        assert_eq!(format_duration(1.5), "0:01.500");
        assert_eq!(format_duration(65.0), "1:05.000");
        assert_eq!(format_duration(125.5), "2:05.500");
    }

    #[test]
    fn format_duration_edge_cases() {
        assert_eq!(format_duration(59.99952), "1:00.000");
        assert_eq!(format_duration(119.9999), "2:00.000");
        for secs in [-65.0, f64::NAN, f64::INFINITY] {
            assert_eq!(format_duration(secs), "-:--.---");
        }
    }

    #[test]
    fn amplitude_to_db_str_zero() {
        assert_eq!(amplitude_to_db_str(0.0), "-inf dB");
        assert_eq!(amplitude_to_db_str(f32::NAN), "-- dB");
    }

    #[test]
    fn amplitude_to_db_str_unity() {
        let s = amplitude_to_db_str(1.0);
        assert!(s.contains("0.0"));
    }

    #[test]
    fn amplitude_to_db_str_half() {
        let s = amplitude_to_db_str(0.5);
        assert!(s.contains("-6")); // ~-6 dB
    }

    #[test]
    fn buffer_from_samples_valid() {
        let samples = vec![0.0f32; 44100];
        let buf = buffer_from_samples(samples, 1, 44100).unwrap();
        assert_eq!(buf.channels(), 1);
        assert_eq!(buf.sample_rate(), 44100);
    }

    #[test]
    fn normalize_increases_level() {
        let mut buf = sine_buffer(440.0, 0.1, 44100);
        buf.apply_gain(0.1); // make quiet
        normalize(&mut buf, 0.5);
        assert!((buf.peak() - 0.5).abs() < 1e-3);
    }

    #[test]
    fn normalize_leaves_unusable_input_alone() {
        // The gain for a denormal peak would be infinite.
        let mut buf = buffer_from_samples(vec![0.0, 1e-39, 0.0, -1e-39], 1, 44100).unwrap();
        normalize(&mut buf, 1.0);
        assert!(buf.peak() < SILENCE_PEAK);

        // One infinite sample would silence all others.
        let mut buf = buffer_from_samples(vec![0.5, f32::INFINITY], 1, 44100).unwrap();
        normalize(&mut buf, 1.0);
        assert_eq!(buf.samples()[0], 0.5);

        let mut buf = sine_buffer(440.0, 0.1, 44100);
        let peak = buf.peak();
        for target in [-1.0, f32::NAN, f32::INFINITY] {
            normalize(&mut buf, target);
        }
        assert_eq!(buf.peak(), peak);
    }
}
