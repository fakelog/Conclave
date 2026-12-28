//! Closed, bounded RIFF/WAVE PCM16 parser. It never interprets metadata,
//! invokes a codec, reopens a path, plays audio or reads from the network.
//! RIFF layout: Microsoft Resource Interchange File Format documentation.
use crate::{Error, Result};

pub const MAX_WAV_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_WAV_CHUNKS: usize = 128;
pub const MAX_SECONDS: u32 = 60;
pub const MAX_SAMPLE_RATE: u32 = 48_000;
pub const MIN_SAMPLE_RATE: u32 = 8_000;
pub const MAX_PCM_BYTES: usize = MAX_SECONDS as usize * MAX_SAMPLE_RATE as usize * 2 * 2;

/// Borrowed, exactly checked little-endian interleaved signed 16-bit frames.
/// No unvalidated caller metadata can construct this type.
#[derive(Clone, Copy)]
pub struct Pcm16<'a> {
    rate: u32,
    channels: u16,
    frames: usize,
    samples: &'a [u8],
}
impl<'a> Pcm16<'a> {
    pub fn rate(self) -> u32 {
        self.rate
    }
    pub fn channels(self) -> u16 {
        self.channels
    }
    pub fn frames(self) -> usize {
        self.frames
    }
    pub fn frame_bytes(self) -> usize {
        usize::from(self.channels) * 2
    }
    /// Rounded up to the nearest millisecond, including a one-frame file.
    pub fn duration_ms(self) -> u64 {
        (self.frames as u64 * 1000).div_ceil(u64::from(self.rate))
    }
    pub fn pcm_le(self) -> &'a [u8] {
        self.samples
    }
}

fn le_u16(bytes: &[u8], at: usize) -> Result<u16> {
    let end = at.checked_add(2).ok_or(Error::Limit)?;
    Ok(u16::from_le_bytes(
        bytes
            .get(at..end)
            .ok_or(Error::Invalid("truncated WAV"))?
            .try_into()
            .map_err(|_| Error::Invalid("truncated WAV"))?,
    ))
}
fn le_u32(bytes: &[u8], at: usize) -> Result<u32> {
    let end = at.checked_add(4).ok_or(Error::Limit)?;
    Ok(u32::from_le_bytes(
        bytes
            .get(at..end)
            .ok_or(Error::Invalid("truncated WAV"))?
            .try_into()
            .map_err(|_| Error::Invalid("truncated WAV"))?,
    ))
}

/// Only explicit conventional PCM WAVE: RIFF little-endian, format tag 1,
/// 16 bits, 1–2 channels, 8–48 kHz. No RF64/RIFX, compressed codecs,
/// WAVE_FORMAT_EXTENSIBLE, nested LIST data, or concatenated WAVs.
pub fn parse_pcm16(bytes: &[u8]) -> Result<Pcm16<'_>> {
    if bytes.len() > MAX_WAV_BYTES {
        return Err(Error::Limit);
    }
    if bytes.len() < 12 {
        return Err(Error::Invalid("truncated WAV"));
    }
    if &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(Error::Unsupported);
    }
    let total = usize::try_from(le_u32(bytes, 4)?)
        .map_err(|_| Error::Limit)?
        .checked_add(8)
        .ok_or(Error::Limit)?;
    if total != bytes.len() {
        return Err(Error::Invalid("WAV RIFF length"));
    }
    let mut format: Option<(u32, u16, usize)> = None;
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    let mut chunks = 0usize;
    while pos < total {
        chunks += 1;
        if chunks > MAX_WAV_CHUNKS {
            return Err(Error::Limit);
        }
        let body_start = pos.checked_add(8).ok_or(Error::Limit)?;
        let header = bytes
            .get(pos..body_start)
            .ok_or(Error::Invalid("truncated WAV chunk"))?;
        let n = usize::try_from(le_u32(header, 4)?).map_err(|_| Error::Limit)?;
        let body_end = body_start.checked_add(n).ok_or(Error::Limit)?;
        // RIFF chunk sizes exclude the even-byte padding. The pad itself is
        // never interpreted or included in the PCM data.
        let next = body_end.checked_add(n % 2).ok_or(Error::Limit)?;
        if next > total {
            return Err(Error::Invalid("truncated WAV chunk or pad"));
        }
        let body = &bytes[body_start..body_end];
        match &header[..4] {
            b"fmt " => {
                if format.is_some() || data.is_some() {
                    return Err(Error::Invalid("duplicate or late WAV format"));
                }
                // PCM's 16-byte format or WAVEFORMATEX with zero cbSize.
                if !matches!(body.len(), 16 | 18) || (body.len() == 18 && le_u16(body, 16)? != 0) {
                    return Err(Error::Unsupported);
                }
                if le_u16(body, 0)? != 1 || le_u16(body, 14)? != 16 {
                    return Err(Error::Unsupported);
                }
                let channels = le_u16(body, 2)?;
                let rate = le_u32(body, 4)?;
                if !(1..=2).contains(&channels)
                    || !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&rate)
                {
                    return Err(Error::Unsupported);
                }
                let frame_bytes = usize::from(channels) * 2;
                let expected_byte_rate = rate
                    .checked_mul(u32::try_from(frame_bytes).map_err(|_| Error::Limit)?)
                    .ok_or(Error::Limit)?;
                if usize::from(le_u16(body, 12)?) != frame_bytes
                    || le_u32(body, 8)? != expected_byte_rate
                {
                    return Err(Error::Invalid("WAV frame layout"));
                }
                format = Some((rate, channels, frame_bytes));
            }
            b"data" => {
                if data.is_some() || format.is_none() {
                    return Err(Error::Invalid("duplicate or premature WAV data"));
                }
                if body.is_empty() {
                    return Err(Error::Invalid("empty WAV data"));
                }
                if body.len() > MAX_PCM_BYTES {
                    return Err(Error::Limit);
                }
                data = Some(body);
            }
            // Opaque ancillary chunks are never parsed, retained, or passed
            // to an audio backend. Bounds and chunk count still apply.
            _ => {}
        }
        pos = next;
    }
    let (rate, channels, frame_bytes) = format.ok_or(Error::Invalid("missing WAV format"))?;
    let samples = data.ok_or(Error::Invalid("missing WAV data"))?;
    if !samples.len().is_multiple_of(frame_bytes) {
        return Err(Error::Invalid("partial WAV frame"));
    }
    let frames = samples.len() / frame_bytes;
    if frames as u64 > u64::from(rate) * u64::from(MAX_SECONDS) {
        return Err(Error::Limit);
    }
    Ok(Pcm16 {
        rate,
        channels,
        frames,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = tag.to_vec();
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        if !body.len().is_multiple_of(2) {
            v.push(0);
        }
        v
    }
    fn fmt(rate: u32, channels: u16) -> Vec<u8> {
        let mut f = 1u16.to_le_bytes().to_vec();
        f.extend_from_slice(&channels.to_le_bytes());
        f.extend_from_slice(&rate.to_le_bytes());
        f.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        f.extend_from_slice(&(channels * 2).to_le_bytes());
        f.extend_from_slice(&16u16.to_le_bytes());
        f
    }
    fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        for c in chunks {
            v.extend_from_slice(c);
        }
        let size = (v.len() - 8) as u32;
        v[4..8].copy_from_slice(&size.to_le_bytes());
        v
    }
    fn wav(rate: u32, channels: u16, frames: usize) -> Vec<u8> {
        riff(&[
            chunk(b"fmt ", &fmt(rate, channels)),
            chunk(b"data", &vec![0; frames * usize::from(channels) * 2]),
        ])
    }
    #[test]
    fn silence_mono_stereo_and_exact_pcm_slice() {
        for (rate, channels) in [(8000, 1), (44100, 2), (48000, 2)] {
            let bytes = wav(rate, channels, usize::try_from(rate).unwrap());
            let p = parse_pcm16(&bytes).unwrap();
            assert_eq!(
                (p.rate(), p.channels(), p.frames(), p.duration_ms()),
                (rate, channels, rate as usize, 1000)
            );
            assert_eq!(p.pcm_le().len(), rate as usize * usize::from(channels) * 2);
            assert!(p.pcm_le().iter().all(|b| *b == 0));
        }
        let mut f = fmt(16000, 1);
        f.extend_from_slice(&[0, 0]);
        let bytes = riff(&[
            chunk(b"JUNK", b"abc"),
            chunk(b"fmt ", &f),
            chunk(b"data", &[0, 0]),
            chunk(b"LIST", b"opaque"),
        ]);
        let p = parse_pcm16(&bytes).unwrap();
        assert_eq!(p.duration_ms(), 1);
        assert_eq!(p.pcm_le(), &[0, 0]);
    }
    #[test]
    fn rejects_unsupported_headers_and_formats() {
        let good = wav(44100, 2, 1);
        for tag in [b"RIFX", b"RF64", b"OggS"] {
            let mut b = good.clone();
            b[..4].copy_from_slice(tag);
            assert!(matches!(parse_pcm16(&b), Err(Error::Unsupported)));
        }
        for (at, bad) in [(0, 3u16), (0, 0xfffe), (2, 3), (14, 24), (14, 8)] {
            let mut f = fmt(44100, 2);
            f[at..at + 2].copy_from_slice(&bad.to_le_bytes());
            assert!(parse_pcm16(&riff(&[chunk(b"fmt ", &f), chunk(b"data", &[0; 4])])).is_err());
        }
        for rate in [0, 7999, 48001, 192000] {
            assert!(parse_pcm16(&wav(rate, 1, 1)).is_err());
        }
        let mut extended = fmt(16000, 1);
        extended.extend_from_slice(&[1, 0]);
        assert!(parse_pcm16(&riff(&[chunk(b"fmt ", &extended), chunk(b"data", &[0; 2])])).is_err());
    }
    #[test]
    fn rejects_truncation_overflow_duplicates_and_mismatched_frames() {
        let good = wav(16000, 2, 2);
        for n in 0..good.len() {
            assert!(parse_pcm16(&good[..n]).is_err(), "cut {n}");
        }
        let mut b = good.clone();
        b.push(0);
        assert!(parse_pcm16(&b).is_err());
        let mut b = good.clone();
        b[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_pcm16(&b).is_err());
        let f = chunk(b"fmt ", &fmt(16000, 2));
        let d = chunk(b"data", &[0; 4]);
        let odd = chunk(b"data", &[0; 3]);
        for c in [
            vec![d.clone(), f.clone()],
            vec![f.clone(), f.clone(), d.clone()],
            vec![f.clone(), d.clone(), d.clone()],
            vec![f.clone()],
            vec![f.clone(), chunk(b"data", &[])],
            vec![f.clone(), odd],
        ] {
            assert!(parse_pcm16(&riff(&c)).is_err());
        }
        for at in [8, 12] {
            let mut invalid = fmt(16000, 2);
            invalid[at] ^= 1;
            assert!(parse_pcm16(&riff(&[chunk(b"fmt ", &invalid), d.clone()])).is_err());
        }
        let mut bad_pad = riff(&[f.clone(), d.clone(), chunk(b"JUNK", &[1])]);
        bad_pad.pop();
        let size = (bad_pad.len() - 8) as u32;
        bad_pad[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(parse_pcm16(&bad_pad).is_err());
        let concatenated = [good.as_slice(), good.as_slice()].concat();
        assert!(parse_pcm16(&concatenated).is_err());
    }
    #[test]
    fn exact_limits_and_opaque_chunk_bound() {
        let max = wav(48000, 2, (MAX_SECONDS * 48000) as usize);
        let p = parse_pcm16(&max).unwrap();
        assert_eq!(p.pcm_le().len(), MAX_PCM_BYTES);
        assert_eq!(p.duration_ms(), 60000);
        assert!(matches!(
            parse_pcm16(&wav(48000, 2, (MAX_SECONDS * 48000 + 1) as usize)),
            Err(Error::Limit)
        ));
        assert!(matches!(
            parse_pcm16(&wav(8000, 1, (MAX_SECONDS * 8000 + 1) as usize)),
            Err(Error::Limit)
        ));
        assert!(matches!(
            parse_pcm16(&vec![0; MAX_WAV_BYTES + 1]),
            Err(Error::Limit)
        ));
        let mut c = vec![chunk(b"JUNK", &[]); MAX_WAV_CHUNKS - 2];
        c.push(chunk(b"fmt ", &fmt(8000, 1)));
        c.push(chunk(b"data", &[0; 2]));
        assert!(parse_pcm16(&riff(&c)).is_ok());
        c.push(chunk(b"JUNK", &[]));
        assert!(matches!(parse_pcm16(&riff(&c)), Err(Error::Limit)));
    }
}
