//! ffmpeg post-processing: trim, normalise, encode, and build the padded narration.

use crate::util::run_tool;
use crate::wav::{read_wav, WavWriter};
use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::Command;

/// Output sample rate of processed clips and the narration (Opus native rate).
pub const RATE: u32 = 48000;
pub const OPUS_BITRATE: &str = "48k";

/// Trim leading/trailing silence with gentle thresholds, keeping a few ms of room tone.
/// Trailing silence is trimmed by reversing, trimming the start, and reversing back.
pub const TRIM_FILTER: &str = "silenceremove=start_periods=1:start_threshold=-50dB:start_silence=0.03:detection=peak,\
areverse,silenceremove=start_periods=1:start_threshold=-50dB:start_silence=0.08:detection=peak,areverse";
/// Single-pass loudness normalisation to -16 LUFS.
pub const LOUDNORM_FILTER: &str = "loudnorm=I=-16:TP=-1.5:LRA=11";

pub fn ffmpeg() -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]);
    c
}

fn wav_out_args(c: &mut Command) {
    c.args(["-ac", "1", "-c:a", "pcm_s16le", "-map_metadata", "-1"]);
    c.args(["-fflags", "+bitexact", "-flags:a", "+bitexact", "-f", "wav"]);
}

/// Raw TTS WAV -> trimmed, normalised mono 16-bit 48 kHz WAV. Returns speech seconds
/// (measured from the processed samples, so it matches what the narration contains).
///
/// Two ffmpeg runs on purpose: with ffmpeg 6.1, `silenceremove,areverse,...,loudnorm` in one
/// graph can stall forever on some inputs; separate passes are reliable.
pub fn process_clip(raw: &Path, out: &Path) -> Result<f64> {
    let trimmed = out.with_extension("trim.wav");
    let mut c = ffmpeg();
    c.arg("-i").arg(raw).args(["-af", TRIM_FILTER]);
    wav_out_args(&mut c);
    c.arg(&trimmed);
    let r = run_tool(&mut c, "ffmpeg (trim silence)");
    if let Err(e) = r {
        let _ = std::fs::remove_file(&trimmed);
        return Err(e);
    }
    let w = read_wav(&trimmed)?;
    if w.samples.is_empty() {
        // Nothing but silence: keep an empty clip rather than failing the build.
        let _ = std::fs::remove_file(&trimmed);
        crate::wav::write_wav(out, RATE, &[])?;
        return Ok(0.0);
    }
    let mut c = ffmpeg();
    c.arg("-i").arg(&trimmed).args(["-af", LOUDNORM_FILTER, "-ar", &RATE.to_string()]);
    wav_out_args(&mut c);
    c.arg(out);
    let r = run_tool(&mut c, "ffmpeg (loudnorm)");
    let _ = std::fs::remove_file(&trimmed);
    r?;
    let w = read_wav(out)?;
    if w.rate != RATE {
        bail!("processed clip has rate {} (expected {RATE})", w.rate);
    }
    Ok(w.seconds())
}

/// Encode a WAV to Opus (libopus, 48 kHz mono). Writes via a temp file then renames.
pub fn encode_opus(wav: &Path, out: &Path) -> Result<()> {
    let dir = out.parent().context("output has no parent")?;
    let name = out.file_name().context("output has no name")?.to_string_lossy();
    let tmp = dir.join(format!(".tmp-{}-{name}", std::process::id()));
    let mut c = ffmpeg();
    c.arg("-i").arg(wav);
    c.args(["-c:a", "libopus", "-b:a", OPUS_BITRATE, "-ar", &RATE.to_string(), "-ac", "1"]);
    c.args(["-application", "audio", "-map_metadata", "-1", "-f", "opus"]);
    c.arg(&tmp);
    if let Err(e) = run_tool(&mut c, "ffmpeg (opus encode)") {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, out)?;
    Ok(())
}

/// Duration of a media file in seconds, via ffprobe.
pub fn probe_duration(path: &Path) -> Result<f64> {
    let mut c = Command::new("ffprobe");
    c.args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"]);
    c.arg(path);
    let out = run_tool(&mut c, "ffprobe")?;
    out.trim().parse::<f64>().with_context(|| format!("ffprobe gave '{}'", out.trim()))
}

/// One placed clip in the narration.
pub struct Placement<'a> {
    pub clip: &'a Path,
    pub start: f64,
    pub end: f64,
}

/// Write the narration WAV: each clip starts at exactly its cue start (sample-rounded from
/// absolute timeline time, so error never accumulates) and is padded with silence to its cue
/// end. Total length = `duration`.
pub fn write_narration_wav(out: &Path, placements: &[Placement], duration: f64) -> Result<()> {
    let at = |t: f64| (t * RATE as f64).round().max(0.0) as u64;
    let total = at(duration);
    if total > u32::MAX as u64 / 2 {
        bail!("narration too long");
    }
    let mut w = WavWriter::create(out, RATE, total as u32)?;
    let mut pos: u64 = 0;
    for p in placements {
        let start = at(p.start);
        let end = at(p.end).min(total);
        if start > pos {
            w.write_silence((start - pos) as u32)?;
            pos = start;
        }
        let clip = read_wav(p.clip)?;
        let room = end.saturating_sub(pos) as usize;
        let n = clip.samples.len().min(room);
        w.write(&clip.samples[..n])?;
        pos += n as u64;
        if end > pos {
            w.write_silence((end - pos) as u32)?;
            pos = end;
        }
    }
    w.finish()
}
