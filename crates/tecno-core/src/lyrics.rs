//! Lyrics: LRC (time-synced) parsing, with plain text as a fallback.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// None for unsynced lyrics.
    pub at_ms: Option<u64>,
    pub text: String,
}

/// Parses LRC (`[mm:ss.xx] text`, several stamps per line allowed) or plain text.
pub fn parse(text: &str) -> Vec<Line> {
    let mut timed: Vec<Line> = Vec::new();
    let mut plain: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            if let Some(ms) = parse_stamp(&stripped[..end]) {
                stamps.push(ms);
            } else if stamps.is_empty() {
                // Metadata tag like [ar:...]: skip the line.
                rest = "";
                break;
            }
            rest = stripped[end + 1..].trim();
        }
        if stamps.is_empty() {
            if !rest.is_empty() || !plain.is_empty() {
                plain.push(Line {
                    at_ms: None,
                    text: rest.to_string(),
                });
            }
        } else {
            for s in stamps {
                timed.push(Line {
                    at_ms: Some(s),
                    text: rest.to_string(),
                });
            }
        }
    }
    if timed.is_empty() {
        while plain.last().map(|l| l.text.is_empty()).unwrap_or(false) {
            plain.pop();
        }
        return plain;
    }
    timed.sort_by_key(|l| l.at_ms);
    timed
}

fn parse_stamp(s: &str) -> Option<u64> {
    let (m, rest) = s.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let secs: f64 = rest.trim().replace(':', ".").parse().ok()?;
    Some(m * 60_000 + (secs * 1000.0).round() as u64)
}

/// Index of the line being sung at `pos_ms`.
pub fn current(lines: &[Line], pos_ms: u64) -> Option<usize> {
    lines.first()?.at_ms?;
    lines
        .iter()
        .rposition(|l| l.at_ms.map(|t| t <= pos_ms).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_with_multiple_stamps_and_metadata() {
        let l = parse("[ar:Someone]\n[00:01.50]Hello\n[00:05.00][00:10.25]Again\n");
        assert_eq!(l.len(), 3);
        assert_eq!(
            l[0],
            Line {
                at_ms: Some(1500),
                text: "Hello".into()
            }
        );
        assert_eq!(l[2].at_ms, Some(10_250));
        assert_eq!(current(&l, 6000), Some(1));
        assert_eq!(current(&l, 0), None);
    }

    #[test]
    fn plain_text_is_unsynced() {
        let l = parse("one\ntwo\n\n");
        assert_eq!(l.len(), 2);
        assert!(l[0].at_ms.is_none());
        assert_eq!(current(&l, 1000), None);
    }
}
