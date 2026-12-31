use serde::{Deserialize, Serialize};

/// Character Error Rate summary on normalized Khmer text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CerReport {
    pub cer_pct: f64,
    pub edits: usize,
    pub ref_chars: usize,
}

/// Normalize Khmer (and mixed English) text for fair CER evaluation.
/// Removes spaces, zero-width characters, and Khmer/Latin punctuation.
pub fn normalize_khmer(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars().flat_map(|c| c.to_lowercase()) {
        if matches!(
            ch,
            ' ' | '\t'
                | '\n'
                | '\r'
                | '\u{200b}'
                | '\u{200c}'
                | '\u{200d}'
                | '\u{feff}'
                | '។'
                | '៕'
                | '៖'
                | 'ៗ'
                | '.'
                | ','
                | '?'
                | '!'
                | ';'
                | ':'
                | '«'
                | '»'
                | '"'
                | '\''
                | '“'
                | '”'
                | '‘'
                | '’'
                | '('
                | ')'
                | '['
                | ']'
                | '-'
                | '–'
                | '—'
        ) {
            continue;
        }
        out.push(ch);
    }
    out
}

pub fn edit_distance(a: &[char], b: &[char]) -> usize {
    let m = a.len();
    let n = b.len();
    let mut dp: Vec<usize> = (0..=n).collect();
    for i in 1..=m {
        let mut prev = dp[0];
        dp[0] = i;
        let ca = a[i - 1];
        for j in 1..=n {
            let cur = dp[j];
            let cost = usize::from(ca != b[j - 1]);
            dp[j] = (dp[j] + 1).min(dp[j - 1] + 1).min(prev + cost);
            prev = cur;
        }
    }
    dp[n]
}

/// Compute normalized CER between a reference and hypothesis string.
/// Returns `None` if the normalized reference is empty.
pub fn compute_cer(reference: &str, hypothesis: &str) -> Option<CerReport> {
    let r: Vec<char> = normalize_khmer(reference).chars().collect();
    if r.is_empty() {
        return None;
    }
    let h: Vec<char> = normalize_khmer(hypothesis).chars().collect();
    let edits = edit_distance(&r, &h);
    let cer_pct = ((edits as f64 / r.len() as f64) * 100.0 * 100.0).round() / 100.0;
    Some(CerReport {
        cer_pct,
        edits,
        ref_chars: r.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_khmer_with_zwsp_and_punctuation_is_zero_cer() {
        let reference = "សួស្តី\u{200b}អ្នក\u{200b}ទាំងអស់គ្នា។";
        let hypothesis = "សួស្តី អ្នកទាំងអស់គ្នា";
        let report = compute_cer(reference, hypothesis).unwrap();
        assert_eq!(report.edits, 0);
        assert_eq!(report.cer_pct, 0.0);
    }

    #[test]
    fn single_char_difference_computes_cer() {
        let report = compute_cer("កម្ពុជា", "កម្ពុជ").unwrap();
        assert_eq!(report.edits, 1);
        assert!(report.cer_pct > 0.0);
    }
}
