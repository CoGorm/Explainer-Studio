//! Minimal mono 16-bit PCM WAV reading and writing.

use anyhow::{bail, Context, Result};
use std::io::{BufWriter, Write};
use std::path::Path;

fn header(rate: u32, n_samples: u32) -> [u8; 44] {
    let data_len = n_samples * 2;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

pub fn write_wav(path: &Path, rate: u32, samples: &[i16]) -> Result<()> {
    let mut w = WavWriter::create(path, rate, samples.len() as u32)?;
    w.write(samples)?;
    w.finish()
}

/// Streaming writer for a WAV whose total length is known up front.
pub struct WavWriter {
    out: BufWriter<std::fs::File>,
    remaining: u32,
}

impl WavWriter {
    pub fn create(path: &Path, rate: u32, total_samples: u32) -> Result<Self> {
        let f = std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
        let mut out = BufWriter::new(f);
        out.write_all(&header(rate, total_samples))?;
        Ok(WavWriter { out, remaining: total_samples })
    }

    /// Write samples; anything beyond the declared total is dropped.
    pub fn write(&mut self, samples: &[i16]) -> Result<()> {
        let n = samples.len().min(self.remaining as usize);
        let mut buf = Vec::with_capacity(n * 2);
        for s in &samples[..n] {
            buf.extend_from_slice(&s.to_le_bytes());
        }
        self.out.write_all(&buf)?;
        self.remaining -= n as u32;
        Ok(())
    }

    pub fn write_silence(&mut self, n: u32) -> Result<()> {
        let n = n.min(self.remaining);
        let zeros = vec![0u8; 8192];
        let mut left = n as usize * 2;
        while left > 0 {
            let k = left.min(zeros.len());
            self.out.write_all(&zeros[..k])?;
            left -= k;
        }
        self.remaining -= n;
        Ok(())
    }

    pub fn remaining(&self) -> u32 {
        self.remaining
    }

    /// Pads with silence up to the declared length and flushes.
    pub fn finish(mut self) -> Result<()> {
        let r = self.remaining;
        self.write_silence(r)?;
        self.out.flush()?;
        Ok(())
    }
}

/// Decoded mono 16-bit WAV.
#[derive(Debug, Clone)]
pub struct Wav {
    pub rate: u32,
    pub samples: Vec<i16>,
}

impl Wav {
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / self.rate as f64
    }
}

/// Read a mono 16-bit PCM WAV (any chunk layout, as written by ffmpeg or soundfile).
pub fn read_wav(path: &Path) -> Result<Wav> {
    let b = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    parse_wav(&b).with_context(|| format!("decoding {}", path.display()))
}

pub fn parse_wav(b: &[u8]) -> Result<Wav> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        bail!("not a RIFF/WAVE file");
    }
    let mut i = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let body_start = i + 8;
        // ffmpeg writes 0xFFFFFFFF / 0 for streamed data chunks: take the rest of the file.
        let body_end = if id == b"data" && (len == 0 || len == u32::MAX as usize || body_start + len > b.len()) {
            b.len()
        } else {
            (body_start + len).min(b.len())
        };
        let body = &b[body_start..body_end];
        if id == b"fmt " {
            if body.len() < 16 {
                bail!("short fmt chunk");
            }
            let tag = u16::from_le_bytes([body[0], body[1]]);
            let ch = u16::from_le_bytes([body[2], body[3]]);
            let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            let bits = u16::from_le_bytes([body[14], body[15]]);
            fmt = Some((tag, ch, rate, bits));
        } else if id == b"data" {
            let (tag, ch, rate, bits) = fmt.context("data chunk before fmt chunk")?;
            // 1 = PCM, 0xFFFE = WAVE_FORMAT_EXTENSIBLE (assume PCM subformat).
            if !(tag == 1 || tag == 0xFFFE) || ch != 1 || bits != 16 {
                bail!("expected mono 16-bit PCM, got format {tag} with {ch} channels, {bits} bits");
            }
            let samples = body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
            return Ok(Wav { rate, samples });
        }
        i = body_end + (len & 1);
    }
    bail!("no data chunk")
}

/// A soft sine "voice" stand-in: 220 Hz with 30 ms fades, amplitude about -12 dBFS.
pub fn tone(rate: u32, seconds: f64) -> Vec<i16> {
    let n = (seconds * rate as f64).round().max(0.0) as usize;
    let fade = ((0.03 * rate as f64) as usize).max(1);
    let amp = 0.25 * i16::MAX as f64;
    (0..n)
        .map(|i| {
            let t = i as f64 / rate as f64;
            let env = (i.min(n - 1 - i) as f64 / fade as f64).min(1.0);
            (amp * env * (2.0 * std::f64::consts::PI * 220.0 * t).sin()).round() as i16
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.wav");
        let s = tone(24000, 1.5);
        assert_eq!(s.len(), 36000);
        write_wav(&p, 24000, &s).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(bytes.len(), 44 + 36000 * 2);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 24000);
        let w = read_wav(&p).unwrap();
        assert_eq!(w.rate, 24000);
        assert_eq!(w.samples, s);
        assert!((w.seconds() - 1.5).abs() < 1e-9);
        // Fades start and end at silence; the middle is loud.
        assert_eq!(s[0], 0);
        assert!(s.iter().map(|x| x.unsigned_abs()).max().unwrap() > 8000);
    }

    #[test]
    fn streaming_writer_pads_and_truncates() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.wav");
        let mut w = WavWriter::create(&p, 48000, 10).unwrap();
        w.write(&[1, 2, 3]).unwrap();
        w.write_silence(2).unwrap();
        w.write(&[9; 20]).unwrap(); // only 5 fit
        assert_eq!(w.remaining(), 0);
        w.finish().unwrap();
        let r = read_wav(&p).unwrap();
        assert_eq!(r.samples, vec![1, 2, 3, 0, 0, 9, 9, 9, 9, 9]);
    }

    #[test]
    fn skips_extra_chunks() {
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF\0\0\0\0WAVE");
        b.extend_from_slice(b"LIST\x03\0\0\0abc\0"); // odd length + pad byte
        b.extend_from_slice(&header(16000, 2)[12..36]);
        b.extend_from_slice(b"data\x04\0\0\0\x01\0\xff\xff");
        let w = parse_wav(&b).unwrap();
        assert_eq!(w.rate, 16000);
        assert_eq!(w.samples, vec![1, -1]);
    }
}
