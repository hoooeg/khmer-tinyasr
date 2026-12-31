use std::io::Cursor;

use serde::{Deserialize, Serialize};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, CODEC_TYPE_OPUS, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::error::{CoreError, Result};

pub const TARGET_SAMPLE_RATE: u32 = tinyasr::SAMPLE_RATE;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioMeta {
    pub orig_sample_rate: u32,
    pub orig_channels: u16,
    pub duration_sec: f64,
    pub samples_16k: usize,
}

/// Decode WAV, MP3, OGG/Vorbis, FLAC, M4A/AAC, or WebM/MKV bytes into 16 kHz mono f32 PCM.
pub fn decode_audio_to_16k_mono(bytes: &[u8], filename_hint: Option<&str>) -> Result<(Vec<f32>, AudioMeta)> {
    if bytes.is_empty() {
        return Err(CoreError::AudioDecode("audio payload is empty".into()));
    }

    // Fast path for standard RIFF/WAVE files (avoids container probing overhead)
    if bytes.len() >= 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        if let Ok(decoded) = decode_wav_fast(bytes) {
            return Ok(decoded);
        }
    }

    decode_with_symphonia(bytes, filename_hint)
}

fn decode_wav_fast(data: &[u8]) -> Result<(Vec<f32>, AudioMeta)> {
    let mut pos = 12usize;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut pcm_bytes: Option<&[u8]> = None;

    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        let end = pos.saturating_add(size).min(data.len());
        match id {
            b"fmt " => {
                if size < 16 || end < pos + 16 {
                    return Err(CoreError::AudioDecode("invalid WAV fmt chunk".into()));
                }
                audio_format = u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap());
                channels = u16::from_le_bytes(data[pos + 2..pos + 4].try_into().unwrap());
                sample_rate = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap());
                bits_per_sample = u16::from_le_bytes(data[pos + 14..pos + 16].try_into().unwrap());
            }
            b"data" => {
                pcm_bytes = Some(&data[pos..end]);
            }
            _ => {}
        }
        pos = end + (size % 2);
    }

    let bytes = pcm_bytes.ok_or_else(|| CoreError::AudioDecode("WAV missing data chunk".into()))?;
    if channels == 0 || sample_rate == 0 {
        return Err(CoreError::AudioDecode("WAV missing fmt chunk".into()));
    }

    let interleaved: Vec<f32> = match (audio_format, bits_per_sample) {
        (1, 16) => bytes
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect(),
        (1, 24) => bytes
            .chunks_exact(3)
            .map(|c| {
                let sign = if c[2] & 0x80 != 0 { 0xFF } else { 0x00 };
                let v = i32::from_le_bytes([c[0], c[1], c[2], sign]);
                v as f32 / 8388608.0
            })
            .collect(),
        (1, 32) => bytes
            .chunks_exact(4)
            .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2147483648.0)
            .collect(),
        (3, 32) => bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
        _ => {
            return Err(CoreError::AudioDecode(format!(
                "unsupported WAV format={audio_format}, bits={bits_per_sample}"
            )));
        }
    };

    Ok(finalize_pcm(&interleaved, sample_rate, channels))
}

fn decode_with_symphonia(bytes: &[u8], filename_hint: Option<&str>) -> Result<(Vec<f32>, AudioMeta)> {
    let cursor = Cursor::new(bytes.to_vec());
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());

    let mut hint = Hint::new();
    if let Some(name) = filename_hint {
        if let Some(ext) = std::path::Path::new(name).extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| CoreError::AudioDecode(format!("unsupported audio format: {e}")))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| CoreError::AudioDecode("no supported audio track found".into()))?;

    let track_id = track.id;
    let codec = track.codec_params.codec;
    let mut sample_rate = track.codec_params.sample_rate.unwrap_or(0);
    let mut channels = track.codec_params.channels.map(|c| c.count() as u16).unwrap_or(0);

    // Pure-Rust Opus decode path (Telegram .ogg/.oga voice notes, WhatsApp .opus, WebM/Opus)
    if codec == CODEC_TYPE_OPUS {
        // Parse RFC 7845 OpusHead extra_data as fallback when container omits channels/pre-skip
        let (head_ch, head_preskip, head_sr) = track
            .codec_params
            .extra_data
            .as_deref()
            .and_then(parse_opus_head)
            .unwrap_or((0, 0, 0));

        let ch_raw = if channels > 0 { channels } else { head_ch };
        let ch = (ch_raw.max(1) as usize).min(2);
        let pre_skip_48k = track
            .codec_params
            .delay
            .map(|d| d as usize)
            .filter(|&d| d > 0)
            .unwrap_or(head_preskip as usize);
        let orig_sr = if sample_rate > 0 {
            sample_rate
        } else if head_sr > 0 {
            head_sr
        } else {
            48_000
        };
        let mut decoder = opus_decoder::OpusDecoder::new(TARGET_SAMPLE_RATE, ch)
            .map_err(|e| CoreError::AudioDecode(format!("opus decoder init failed: {e:?}")))?;

        // Max Opus frame duration is 120 ms -> 1920 samples per channel at 16 kHz
        let mut frame_buf = vec![0.0f32; 1920 * ch];
        let mut interleaved: Vec<f32> = Vec::new();

        loop {
            let packet = match format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(SymphoniaError::ResetRequired) => continue,
                Err(e) => return Err(CoreError::AudioDecode(format!("opus container error: {e}"))),
            };
            if packet.track_id() != track_id || packet.buf().is_empty() {
                continue;
            }
            match decoder.decode_float(packet.buf(), &mut frame_buf, false) {
                Ok(samples_per_ch) => {
                    interleaved.extend_from_slice(&frame_buf[..samples_per_ch * ch]);
                }
                Err(_) => continue,
            }
        }

        if interleaved.is_empty() {
            return Err(CoreError::AudioDecode("decoded Opus stream is empty".into()));
        }

        // Convert 48 kHz pre-skip to 16 kHz sample count and trim leading encoder delay
        let skip_samples = (pre_skip_48k / 3) * ch;
        let trimmed = if skip_samples < interleaved.len() {
            &interleaved[skip_samples..]
        } else {
            &interleaved[..]
        };

        let (pcm16k, mut meta) = finalize_pcm(trimmed, TARGET_SAMPLE_RATE, ch as u16);
        meta.orig_sample_rate = orig_sr;
        return Ok((pcm16k, meta));
    }

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| CoreError::AudioDecode(format!("unsupported audio codec: {e}")))?;

    let mut interleaved: Vec<f32> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(CoreError::AudioDecode(format!("container read error: {e}"))),
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                if sample_rate == 0 {
                    sample_rate = spec.rate;
                }
                if channels == 0 {
                    channels = spec.channels.count() as u16;
                }
                let duration = decoded.capacity() as u64;
                let sb = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(duration, spec));
                sb.copy_interleaved_ref(decoded);
                interleaved.extend_from_slice(sb.samples());
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(CoreError::AudioDecode(format!("codec decode error: {e}"))),
        }
    }

    if sample_rate == 0 || channels == 0 || interleaved.is_empty() {
        return Err(CoreError::AudioDecode("decoded audio stream is empty".into()));
    }

    Ok(finalize_pcm(&interleaved, sample_rate, channels))
}

fn finalize_pcm(interleaved: &[f32], sample_rate: u32, channels: u16) -> (Vec<f32>, AudioMeta) {
    let mono: Vec<f32> = if channels <= 1 {
        interleaved.to_vec()
    } else {
        let ch = channels as usize;
        interleaved
            .chunks_exact(ch)
            .map(|frame| frame.iter().sum::<f32>() / ch as f32)
            .collect()
    };

    let pcm16k = if sample_rate == TARGET_SAMPLE_RATE {
        mono
    } else {
        resample_linear(&mono, sample_rate, TARGET_SAMPLE_RATE)
    };

    let duration_sec = pcm16k.len() as f64 / TARGET_SAMPLE_RATE as f64;
    let meta = AudioMeta {
        orig_sample_rate: sample_rate,
        orig_channels: channels,
        duration_sec,
        samples_16k: pcm16k.len(),
    };
    (pcm16k, meta)
}

pub fn resample_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if input.is_empty() || src_rate == dst_rate {
        return input.to_vec();
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let out_len = ((input.len() as f64) / ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let s0 = input.get(idx).copied().unwrap_or(0.0);
        let s1 = input.get(idx + 1).copied().unwrap_or(s0);
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

/// Parse RFC 7845 `OpusHead` packet -> `(channels, pre_skip_48k, input_sample_rate)`.
fn parse_opus_head(data: &[u8]) -> Option<(u16, u16, u32)> {
    if data.len() < 19 || &data[0..8] != b"OpusHead" {
        return None;
    }
    let ch = data[9] as u16;
    let pre_skip = u16::from_le_bytes([data[10], data[11]]);
    let input_sr = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
    Some((ch, pre_skip, input_sr))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ogg_crc32(data: &[u8]) -> u32 {
        let mut crc = 0u32;
        for &b in data {
            crc ^= (b as u32) << 24;
            for _ in 0..8 {
                crc = if (crc & 0x8000_0000) != 0 {
                    (crc << 1) ^ 0x04C1_1DB7
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    fn make_ogg_page(header_type: u8, granule: u64, serial: u32, seq: u32, packets: &[&[u8]]) -> Vec<u8> {
        let mut lacing = Vec::new();
        let mut body = Vec::new();
        for pkt in packets {
            let mut rem = pkt.len();
            while rem >= 255 {
                lacing.push(255u8);
                rem -= 255;
            }
            lacing.push(rem as u8);
            body.extend_from_slice(pkt);
        }
        let mut page = Vec::with_capacity(27 + lacing.len() + body.len());
        page.extend_from_slice(b"OggS");
        page.push(0); // version
        page.push(header_type);
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&serial.to_le_bytes());
        page.extend_from_slice(&seq.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes()); // CRC placeholder
        page.push(lacing.len() as u8);
        page.extend_from_slice(&lacing);
        page.extend_from_slice(&body);
        let crc = ogg_crc32(&page);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        page
    }

    /// Build a valid RFC 7845 Ogg/Opus bitstream (Telegram voice note format) with N 20ms CELT silence frames.
    fn make_test_ogg_opus(channels: u8, num_frames: usize) -> Vec<u8> {
        let serial = 0x1234_5678u32;
        let pre_skip: u16 = 312;

        // OpusHead (19 bytes)
        let mut opus_head = Vec::with_capacity(19);
        opus_head.extend_from_slice(b"OpusHead");
        opus_head.push(1); // version
        opus_head.push(channels);
        opus_head.extend_from_slice(&pre_skip.to_le_bytes());
        opus_head.extend_from_slice(&48_000u32.to_le_bytes());
        opus_head.extend_from_slice(&0i16.to_le_bytes()); // output gain
        opus_head.push(0); // channel mapping family

        // OpusTags
        let mut opus_tags = Vec::new();
        opus_tags.extend_from_slice(b"OpusTags");
        opus_tags.extend_from_slice(&13u32.to_le_bytes());
        opus_tags.extend_from_slice(b"khmer-tinyasr");
        opus_tags.extend_from_slice(&0u32.to_le_bytes());

        // RFC 6716 valid 20ms fullband CELT silence packet (TOC 0xF8 = mono, 0xFC = stereo)
        let toc = if channels == 2 { 0xFCu8 } else { 0xF8u8 };
        let frame = [toc, 0xFF, 0xFE];
        let frames: Vec<&[u8]> = vec![&frame[..]; num_frames];

        let mut out = Vec::new();
        out.extend_from_slice(&make_ogg_page(0x02, 0, serial, 0, &[&opus_head]));
        out.extend_from_slice(&make_ogg_page(0x00, 0, serial, 1, &[&opus_tags]));
        out.extend_from_slice(&make_ogg_page(
            0x04,
            (num_frames as u64) * 960,
            serial,
            2,
            &frames,
        ));
        out
    }

    fn make_wav(samples: &[i16], sr: u32, channels: u16) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_len as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_len).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&channels.to_le_bytes());
        buf.extend_from_slice(&sr.to_le_bytes());
        buf.extend_from_slice(&(sr * channels as u32 * 2).to_le_bytes());
        buf.extend_from_slice(&(channels * 2).to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        for s in samples {
            buf.extend_from_slice(&s.to_le_bytes());
        }
        buf
    }

    #[test]
    fn decodes_and_resamples_stereo_48k_wav() {
        let samples = vec![16384i16; 4800 * 2]; // 0.1s stereo at 48 kHz
        let wav = make_wav(&samples, 48_000, 2);
        let (pcm, meta) = decode_audio_to_16k_mono(&wav, Some("test.wav")).unwrap();
        assert_eq!(meta.orig_sample_rate, 48_000);
        assert_eq!(meta.orig_channels, 2);
        assert_eq!(pcm.len(), 1600);
        assert!((pcm[0] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn decodes_real_ogg_opus_mono_and_stereo_streams() {
        for ch in [1u8, 2u8] {
            let ogg = make_test_ogg_opus(ch, 25); // 25 * 20ms = 0.5s
            let (pcm, meta) = decode_audio_to_16k_mono(&ogg, Some("voice.oga")).unwrap();
            assert_eq!(meta.orig_channels, ch as u16);
            assert_eq!(meta.orig_sample_rate, 48_000);
            // 0.5s at 16 kHz = 8000 samples minus pre_skip (312/3 = 104) = 7896 samples
            assert_eq!(pcm.len(), 8000 - 104);
        }
    }
}
