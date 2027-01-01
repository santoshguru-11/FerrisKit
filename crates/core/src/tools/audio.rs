use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use std::f64::consts::PI;

pub struct WavSynthTool;

impl Tool for WavSynthTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "wav-synth",
            name: "WAV Tone & Binaural Synthesizer",
            category: ToolCategory::Audio,
            description: "Synthesize real 16-bit PCM `.wav` audio files locally (sine, square, triangle, sawtooth, or stereo binaural beats) in pure Rust.",
            keywords: &["audio", "wav", "tone", "synth", "binaural", "frequency", "hz", "sound"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("waveform", "Waveform", "sine, square, triangle, sawtooth, or binaural", FieldKind::Select { options: vec!["sine".into(), "square".into(), "triangle".into(), "sawtooth".into(), "binaural".into()] }, false, Some("sine")),
                FieldSpec::new("freq_hz", "Frequency (Hz)", "Base tone frequency (20 to 16000 Hz)", FieldKind::Number, false, Some("440")),
                FieldSpec::new("beat_hz", "Binaural Beat Offset (Hz)", "Right-ear delta for binaural mode (e.g. 10 Hz alpha)", FieldKind::Number, false, Some("10")),
                FieldSpec::new("duration_sec", "Duration (seconds)", "Audio length (0.1 to 10.0 seconds)", FieldKind::Number, false, Some("2.0")),
            ],
            outputs: vec![FieldSpec::new("file", "Synthesized WAV", "Downloadable 44.1 kHz 16-bit WAV file", FieldKind::File { accept: vec!["audio/wav".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let waveform = input.param("waveform").unwrap_or("sine").to_ascii_lowercase();
        let freq = input.param_f64("freq_hz", 440.0)?;
        let beat = input.param_f64("beat_hz", 10.0)?;
        let dur = input.param_f64("duration_sec", 2.0)?;
        if !(20.0..=16_000.0).contains(&freq) {
            return Err(ToolError::InvalidInput("frequency must be between 20 and 16000 Hz".into()));
        }
        if !(0.1..=15.0).contains(&dur) {
            return Err(ToolError::InvalidInput("duration must be between 0.1 and 15.0 seconds".into()));
        }

        let sample_rate: u32 = 44_100;
        let channels: u16 = if waveform == "binaural" { 2 } else { 1 };
        let total_frames = (sample_rate as f64 * dur).round() as usize;
        let mut samples = Vec::with_capacity(total_frames * channels as usize);

        for i in 0..total_frames {
            let t = i as f64 / sample_rate as f64;
            let amp = 0.45 * i16::MAX as f64;
            if waveform == "binaural" {
                let l = (2.0 * PI * freq * t).sin();
                let r = (2.0 * PI * (freq + beat) * t).sin();
                samples.push((l * amp) as i16);
                samples.push((r * amp) as i16);
            } else {
                let phase = (freq * t).fract();
                let v = match waveform.as_str() {
                    "sine" => (2.0 * PI * phase).sin(),
                    "square" => if phase < 0.5 { 1.0 } else { -1.0 },
                    "triangle" => 4.0 * (phase - 0.5).abs() - 1.0,
                    "sawtooth" => 2.0 * phase - 1.0,
                    other => return Err(ToolError::UnsupportedFormat(format!("unsupported waveform `{other}`"))),
                };
                samples.push((v * amp) as i16);
            }
        }

        let wav_bytes = encode_pcm16_wav(&samples, sample_rate, channels);
        let filename = format!("ferriskit-{waveform}-{freq:.0}hz.wav");
        let len = wav_bytes.len();
        Ok(ToolOutput::text_only(format!("Synthesized {filename} ({dur:.1}s, {sample_rate} Hz, {channels}ch, {len} B)"))
            .with_meta("sample_rate", format!("{sample_rate} Hz"))
            .with_meta("channels", channels.to_string())
            .with_meta("output_bytes", len.to_string())
            .with_file(FilePayload { name: filename, mime: "audio/wav".into(), bytes: wav_bytes }))
    }
}

pub struct WavInspectTool;

impl Tool for WavInspectTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "wav-inspect",
            name: "WAV Audio Inspector & Gain",
            category: ToolCategory::Audio,
            description: "Inspect RIFF/WAV audio headers (channels, sample rate, bit depth, duration) and optionally normalize/boost volume.",
            keywords: &["audio", "wav", "inspect", "volume", "gain", "normalize", "metadata"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "WAV Audio File", "Upload a `.wav` file", FieldKind::File { accept: vec!["audio/wav".into(), ".wav".into()] }, true, None),
                FieldSpec::new("gain_db", "Gain Adjustment (dB)", "Optional gain in dB (0 = inspect only, e.g. +6 or -6)", FieldKind::Number, false, Some("0")),
            ],
            outputs: vec![FieldSpec::new("text", "Audio Info", "Header details and optional gain-adjusted WAV", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a `.wav` audio file".into()))?;
        let b = &file.bytes;
        if b.len() < 44 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
            return Err(ToolError::ParseError { message: "not a valid RIFF/WAVE file".into(), line: None, column: None });
        }
        let audio_fmt = u16::from_le_bytes([b[20], b[21]]);
        let channels = u16::from_le_bytes([b[22], b[23]]);
        let sample_rate = u32::from_le_bytes([b[24], b[25], b[26], b[27]]);
        let byte_rate = u32::from_le_bytes([b[28], b[29], b[30], b[31]]);
        let bits_per_sample = u16::from_le_bytes([b[34], b[35]]);
        let data_size = b.len().saturating_sub(44);
        let duration = if byte_rate > 0 { data_size as f64 / byte_rate as f64 } else { 0.0 };

        let report = format!(
            "File            : {}\nFormat          : {} (1 = PCM)\nChannels        : {channels}\nSample Rate     : {sample_rate} Hz\nBit Depth       : {bits_per_sample}-bit\nBitrate         : {} kbps\nDuration        : {duration:.2} s\nFile Size       : {} bytes",
            file.name, audio_fmt, (byte_rate * 8) / 1000, b.len()
        );
        let gain_db = input.param_f64("gain_db", 0.0)?;
        let mut out = ToolOutput::text_only(report)
            .with_meta("sample_rate", format!("{sample_rate} Hz"))
            .with_meta("duration", format!("{duration:.2}s"));

        if gain_db.abs() > 0.01 && audio_fmt == 1 && bits_per_sample == 16 {
            let mult = 10.0_f64.powf(gain_db / 20.0);
            let mut adjusted = Vec::with_capacity(data_size / 2);
            for chunk in b[44..].chunks_exact(2) {
                let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f64;
                adjusted.push((s * mult).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16);
            }
            let new_bytes = encode_pcm16_wav(&adjusted, sample_rate, channels);
            let stem = file.name.strip_suffix(".wav").unwrap_or(&file.name);
            out = out.with_file(FilePayload {
                name: format!("{stem}-gain.wav"),
                mime: "audio/wav".into(),
                bytes: new_bytes,
            });
        }
        Ok(out)
    }
}

fn encode_pcm16_wav(samples: &[i16], sample_rate: u32, channels: u16) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let byte_rate = sample_rate * channels as u32 * 2;
    let block_align = channels * 2;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&block_align.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_wav_synth_and_inspect_roundtrip() {
        let synth = WavSynthTool
            .execute(ToolInput::default().with_param("waveform", "binaural").with_param("duration_sec", "0.2"))
            .unwrap();
        assert_eq!(synth.files.len(), 1);
        let insp = WavInspectTool
            .execute(ToolInput::default().with_file(synth.files[0].clone()).with_param("gain_db", "3"))
            .unwrap();
        assert_eq!(insp.metadata.get("sample_rate").map(String::as_str), Some("44100 Hz"));
        assert_eq!(insp.files.len(), 1);
    }
}
