use crate::engine::Unit;

/// Tuning parameters for grouping Khmer syllable/word units into readable subtitle cues.
#[derive(Debug, Clone, Copy)]
pub struct SubtitleConfig {
    /// Target maximum visible characters per cue before splitting at a natural boundary.
    pub max_chars: usize,
    /// Target maximum duration of a single cue in seconds.
    pub max_duration_sec: f32,
    /// Silence gap (seconds) that forces a new cue.
    pub pause_split_sec: f32,
}

impl Default for SubtitleConfig {
    fn default() -> Self {
        Self {
            max_chars: 46,
            max_duration_sec: 4.5,
            pause_split_sec: 0.75,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub index: usize,
    pub start: f32,
    pub end: f32,
    pub text: String,
}

fn is_sentence_end(s: &str) -> bool {
    let t = s.trim_end();
    t.ends_with('។') || t.ends_with('៕') || t.ends_with('.') || t.ends_with('?') || t.ends_with('!')
}

fn join_units(units: &[&Unit]) -> String {
    let mut out = String::new();
    for (i, u) in units.iter().enumerate() {
        let t = u.text.trim_matches('\n');
        if t.is_empty() {
            continue;
        }
        if i > 0 && !u.join && !out.is_empty() {
            out.push(' ');
        }
        out.push_str(t);
    }
    out.trim().to_string()
}

/// Group timed Khmer syllable/word units into clean subtitle cues without splitting mid-syllable.
pub fn build_cues(units: &[Unit], cfg: SubtitleConfig) -> Vec<SubtitleCue> {
    let mut cues: Vec<SubtitleCue> = Vec::new();
    let mut buf: Vec<&Unit> = Vec::new();
    let mut char_count: usize = 0;

    let flush = |buf: &mut Vec<&Unit>, char_count: &mut usize, cues: &mut Vec<SubtitleCue>| {
        if buf.is_empty() {
            return;
        }
        let text = join_units(buf);
        if !text.is_empty() {
            let start = buf.first().map(|u| u.start.max(0.0)).unwrap_or(0.0);
            let mut end = buf.last().map(|u| u.end.max(start)).unwrap_or(start);
            if end <= start {
                end = start + 0.25;
            }
            cues.push(SubtitleCue {
                index: cues.len() + 1,
                start,
                end,
                text,
            });
        }
        buf.clear();
        *char_count = 0;
    };

    for u in units {
        if u.text.trim().is_empty() {
            // Paragraph / newline marker from tinypar forces a clean cue break
            if u.text.contains('\n') {
                flush(&mut buf, &mut char_count, &mut cues);
            }
            continue;
        }

        if let Some(prev) = buf.last() {
            let gap = u.start - prev.end;
            let span = u.end - buf[0].start;
            let next_chars = char_count + u.text.chars().count() + usize::from(!u.join);

            let hard_pause = gap >= cfg.pause_split_sec;
            let over_limit_at_boundary =
                !u.join && (next_chars > cfg.max_chars || span > cfg.max_duration_sec);
            // Khmer sentences can be long without spaces (`join == true`), so allow breaking
            // cleanly between syllables once well past max_chars or max_duration.
            let over_hard_limit =
                next_chars > (cfg.max_chars + 16) || span > (cfg.max_duration_sec + 1.5);

            if hard_pause || over_limit_at_boundary {
                flush(&mut buf, &mut char_count, &mut cues);
            } else if over_hard_limit {
                // Prefer backtracking to the last clean word/clause boundary (`join == false`)
                // inside `buf` so Khmer words aren't split mid-cluster across cues.
                let min_idx = (buf.len() / 4).max(1);
                if let Some(split_at) = (min_idx..buf.len()).rev().find(|&i| !buf[i].join) {
                    let mut head: Vec<&Unit> = buf.drain(..split_at).collect();
                    let mut head_chars = 0usize;
                    flush(&mut head, &mut head_chars, &mut cues);
                    char_count = buf
                        .iter()
                        .enumerate()
                        .map(|(i, x)| x.text.chars().count() + usize::from(i > 0 && !x.join))
                        .sum();
                } else {
                    flush(&mut buf, &mut char_count, &mut cues);
                }
            }
        }

        char_count += u.text.chars().count() + usize::from(!buf.is_empty() && !u.join);
        buf.push(u);

        if is_sentence_end(&u.text) && char_count >= 12 {
            flush(&mut buf, &mut char_count, &mut cues);
        }
    }

    flush(&mut buf, &mut char_count, &mut cues);
    cues
}

fn format_ts(sec: f32, comma: bool) -> String {
    let total_ms = (sec.max(0.0) as f64 * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    let sep = if comma { ',' } else { '.' };
    format!("{h:02}:{m:02}:{s:02}{sep}{ms:03}")
}

/// Format timed units as SubRip (`.srt`).
pub fn format_srt(units: &[Unit], cfg: SubtitleConfig) -> String {
    let cues = build_cues(units, cfg);
    let mut out = String::new();
    for cue in cues {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            cue.index,
            format_ts(cue.start, true),
            format_ts(cue.end, true),
            cue.text
        ));
    }
    out
}

/// Format timed units as WebVTT (`.vtt`).
pub fn format_vtt(units: &[Unit], cfg: SubtitleConfig) -> String {
    let cues = build_cues(units, cfg);
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_ts(cue.start, false),
            format_ts(cue.end, false),
            cue.text
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(text: &str, start: f32, end: f32, join: bool) -> Unit {
        Unit {
            text: text.to_string(),
            start,
            end,
            join,
        }
    }

    #[test]
    fn formats_khmer_srt_and_vtt_cleanly() {
        let units = vec![
            unit("សួស្តី", 0.2, 0.7, false),
            unit("អ្នក", 0.75, 1.0, true),
            unit("ទាំងអស់គ្នា។", 1.05, 1.8, true),
            unit("តើ", 3.0, 3.2, false),
            unit("សុខសប្បាយទេ?", 3.25, 4.1, true),
        ];

        let srt = format_srt(&units, SubtitleConfig::default());
        assert!(srt.contains("1\n00:00:00,200 --> 00:00:01,800\nសួស្តីអ្នកទាំងអស់គ្នា។"));
        assert!(srt.contains("2\n00:00:03,000 --> 00:00:04,100\nតើសុខសប្បាយទេ?"));

        let vtt = format_vtt(&units, SubtitleConfig::default());
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:00.200 --> 00:00:01.800\nសួស្តីអ្នកទាំងអស់គ្នា។"));
        assert!(vtt.contains("00:00:03.000 --> 00:00:04.100\nតើសុខសប្បាយទេ?"));
    }
}
