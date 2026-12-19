use super::{CharacterAlignment, NarrationTiming, SynthesisResult, derive_word_timings};
use anyhow::{Context, Result, bail, ensure};
use std::ffi::{CString, c_char};
use std::time::Duration;

const ZOE: &str = "com.apple.voice.premium.en-US.Zoe";
const AVA: &str = "com.apple.voice.premium.en-US.Ava";
const INSTALL: &str = "Download Zoe (Premium) or Ava (Premium) in System Settings → Accessibility → Read & Speak → System voice → ⓘ → English (US), then retry. Or set ELEVENLABS_API_KEY.";

unsafe extern "C" {
    fn cc_voice_status(identifier: *const c_char) -> i32;
    fn cc_narrate(
        identifier: *const c_char,
        path: *const c_char,
        texts: *const *const c_char,
        count: usize,
        ends: *mut f64,
        speed: f32,
        timeout: f64,
    ) -> i32;
}

pub(super) fn select_voice(name: Option<&str>) -> Result<&'static str> {
    select(name, |id| {
        let id = CString::new(id).unwrap();
        // SAFETY: the native lookup borrows this terminated string only for this call.
        unsafe { cc_voice_status(id.as_ptr()) }
    })
}

fn select(name: Option<&str>, status: impl Fn(&str) -> i32) -> Result<&'static str> {
    if let Some(name) = name {
        ensure!(
            super::premium_voice(name),
            "For macOS, use --voice Zoe or --voice Ava"
        );
        let id = if name.eq_ignore_ascii_case("zoe") {
            ZOE
        } else {
            AVA
        };
        ensure!(status(id) > 0, "{name} Premium is not installed. {INSTALL}");
        return Ok(id);
    }
    // Prefer the selected US voice when eligible, otherwise Zoe then Ava.
    match (status(ZOE), status(AVA)) {
        (2, _) => Ok(ZOE),
        (_, 2) => Ok(AVA),
        (1, _) => Ok(ZOE),
        (_, 1) => Ok(AVA),
        _ => bail!(INSTALL),
    }
}

pub(super) fn synthesize(
    voice: &str,
    script: &str,
    speed: f32,
    timeout: Duration,
) -> Result<SynthesisResult> {
    ensure!(
        matches!(voice, ZOE | AVA),
        "Only Zoe Premium and Ava Premium are supported"
    );
    ensure!(!timeout.is_zero(), "No time remains for macOS narration");
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("narration.wav");
    let filename = CString::new(path.as_os_str().as_encoded_bytes())?;
    let id = CString::new(voice)?;
    // render_script separates the storyteller's scenes with a blank line.
    let parts: Vec<_> = script
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let strings = parts
        .iter()
        .map(|s| CString::new(*s))
        .collect::<Result<Vec<_>, _>>()?;
    let texts: Vec<_> = strings.iter().map(|s| s.as_ptr()).collect();
    let mut ends = vec![0.; parts.len()];
    // SAFETY: both arrays have count entries and remain alive, together with all
    // C strings, until the synchronous call returns. No pointers are retained.
    let status = unsafe {
        cc_narrate(
            id.as_ptr(),
            filename.as_ptr(),
            texts.as_ptr(),
            texts.len(),
            ends.as_mut_ptr(),
            speed,
            timeout.as_secs_f64(),
        )
    };
    match status {
        0 => (),
        1 => bail!(INSTALL),
        2 => bail!("macOS narration timed out"),
        _ => bail!("macOS could not render the selected Premium voice. {INSTALL}"),
    }
    let alignment = scene_alignment(script, &parts, &ends)?;
    let audio = std::fs::read(path)?;
    ensure!(
        audio.starts_with(b"RIFF") && audio.len() > 44,
        "Invalid macOS narration WAV"
    );
    Ok(SynthesisResult {
        audio,
        timing: NarrationTiming {
            schema_version: 1,
            provider: "macos".into(),
            model: "AVSpeechSynthesizer".into(),
            voice: voice.into(),
            output_format: "wav".into(),
            duration_seconds: *ends.last().context("No narration scenes")?,
            source_character_count: alignment.characters.len(),
            words: derive_word_timings(&alignment),
            alignment,
            estimated_word_timings: true,
            normalized_alignment: None,
            normalized_words: vec![],
        },
    })
}

// Scene cuts come from actual PCM frame counts. Interpolate within each
// scene only, preserving the original Unicode text and whitespace exactly.
fn scene_alignment(script: &str, parts: &[&str], ends: &[f64]) -> Result<CharacterAlignment> {
    let characters: Vec<_> = script.chars().map(|c| c.to_string()).collect();
    let mut boundaries = vec![0.0];
    let mut rest = script;
    let mut start = 0.0;
    for (&part, &end) in parts.iter().zip(ends) {
        ensure!(end.is_finite() && end > start, "Empty macOS speech segment");
        let (gap, tail) = rest.split_once(part).context("Unmatched narration scene")?;
        boundaries.extend(std::iter::repeat_n(start, gap.chars().count()));
        let count = part.chars().count();
        for i in 1..count {
            boundaries.push(start + (end - start) * i as f64 / count as f64);
        }
        boundaries.push(end);
        rest = tail;
        start = end;
    }
    ensure!(rest.trim().is_empty(), "Incomplete macOS speech timing");
    boundaries.resize(characters.len() + 1, start);
    let alignment = CharacterAlignment {
        characters,
        character_start_times_seconds: boundaries[..boundaries.len() - 1].to_vec(),
        character_end_times_seconds: boundaries[1..].to_vec(),
    };
    super::validate_alignment(&alignment, "macOS")?;
    Ok(alignment)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_premium_voices_are_candidates() {
        assert_eq!(select(None, |_| 1).unwrap(), ZOE);
        assert_eq!(
            select(None, |id| if id == AVA { 2 } else { 1 }).unwrap(),
            AVA
        );
        assert_eq!(select(None, |id| i32::from(id == AVA)).unwrap(), AVA);
        assert_eq!(select(None, |id| i32::from(id == ZOE)).unwrap(), ZOE);
        assert!(
            select(None, |_| 0)
                .unwrap_err()
                .to_string()
                .contains("Download")
        );
    }
    #[test]
    fn named_voice_requires_the_requested_premium_voice() {
        assert_eq!(
            select(Some("Ava"), |id| if id == ZOE { 2 } else { 1 }).unwrap(),
            AVA
        );
        assert!(select(Some("zoe"), |id| i32::from(id == AVA)).is_err());
        assert!(select(Some("other"), |_| 1).is_err());
    }
    #[test]
    fn measured_cuts_survive_unicode_and_blank_lines() {
        let text = "  Redis’s keys.\n\n\n\n  Café ☕.\n";
        let alignment =
            scene_alignment(text, &["Redis’s keys.", "Café ☕."], &[2.75, 4.5]).unwrap();
        assert_eq!(alignment.characters.concat(), text);
        let words = derive_word_timings(&alignment);
        assert_eq!(words[1].end_seconds, 2.75);
        assert_eq!(words[2].start_seconds, 2.75);
        assert_eq!(words[3].end_seconds, 4.5);
        assert!(scene_alignment("a\n\nb", &["a", "b"], &[2.0, 2.0]).is_err());
    }
}
