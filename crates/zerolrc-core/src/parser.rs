//! Lenient `.lrc` parser and text decoding.

use std::borrow::Cow;
use std::time::Duration;

use encoding_rs::{Encoding, GBK, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

use crate::{LrcFile, LyricLine, LyricWord, Metadata};

/// A note about a part of the input that could not be parsed.
///
/// The parser is lenient: it skips the offending line and keeps everything
/// else, reporting the problem here instead of failing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// 1-based line number in the decoded text.
    pub line: usize,
    /// Trimmed source line.
    pub raw: String,
    pub kind: WarningKind,
}

/// Why a line produced a [`Warning`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningKind {
    /// A bracketed token was neither a tag nor a timestamp.
    InvalidBracket,
    /// `[offset:...]` did not contain an integer.
    InvalidOffset,
    /// Text without any leading timestamp; it was ignored.
    UntimedText,
}

/// Outcome of parsing: the parsed file plus lenient warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseResult {
    pub file: LrcFile,
    pub warnings: Vec<Warning>,
}

/// Decodes raw `.lrc` bytes, returning the text and the encoding used.
///
/// Detection order:
/// 1. BOM (UTF-8, UTF-16 LE/BE).
/// 2. UTF-16 without BOM, detected from the NUL-byte pattern.
/// 3. Valid UTF-8.
/// 4. Legacy candidates, best effort: Shift-JIS (if it yields kana), GBK (if
///    it yields enough CJK ideographs), otherwise Windows-1252.
///
/// The legacy heuristics can misfire on short or mixed-script files; when in
/// doubt the file is decoded as Windows-1252, which never fails.
pub fn decode(bytes: &[u8]) -> (Cow<'_, str>, &'static Encoding) {
    if let Some((encoding, bom_len)) = Encoding::for_bom(bytes) {
        let (text, _) = encoding.decode_without_bom_handling(&bytes[bom_len..]);
        return (text, encoding);
    }

    if let Some(encoding) = sniff_utf16_without_bom(bytes) {
        let (text, _) = encoding.decode_without_bom_handling(bytes);
        return (text, encoding);
    }

    if std::str::from_utf8(bytes).is_ok() {
        let (text, _) = UTF_8.decode_without_bom_handling(bytes);
        return (text, UTF_8);
    }

    let (sjis_text, sjis_errors) = SHIFT_JIS.decode_without_bom_handling(bytes);
    if !sjis_errors && kana_count(&sjis_text) >= 2 {
        return (sjis_text, SHIFT_JIS);
    }

    let (gbk_text, gbk_errors) = GBK.decode_without_bom_handling(bytes);
    if !gbk_errors
        && cjk_count(&gbk_text) >= 2
        && cjk_count(&gbk_text) * 5 >= gbk_text.chars().count()
    {
        return (gbk_text, GBK);
    }

    let (text, _) = WINDOWS_1252.decode_without_bom_handling(bytes);
    (text, WINDOWS_1252)
}

/// Decodes and parses raw bytes in one step.
pub fn parse_bytes(bytes: &[u8]) -> ParseResult {
    let (text, _encoding) = decode(bytes);
    parse(&text)
}

/// Parses already-decoded LRC text.
///
/// Never fails: malformed lines are skipped and reported in
/// [`ParseResult::warnings`]. The `[offset:]` tag is kept in the metadata and
/// applied when querying ([`crate::LrcFile::effective_time`]), not to the raw
/// timestamps.
pub fn parse(text: &str) -> ParseResult {
    let mut metadata = Metadata::default();
    let mut warnings = Vec::new();
    let mut lines: Vec<LyricLine> = Vec::new();

    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        let mut timestamps: Vec<Duration> = Vec::new();
        let mut had_invalid_bracket = false;
        let mut rest = trimmed;

        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(close) = stripped.find(']') else {
                break;
            };
            let bracket = &stripped[..close];

            if let Some(timestamp) = parse_timestamp(bracket) {
                timestamps.push(timestamp);
                rest = &stripped[close + 1..];
                continue;
            }

            // Brackets after a timestamp are annotations (`[02:20.24][Solo]`)
            // and belong to the text, not to the metadata.
            if !timestamps.is_empty() {
                break;
            }

            rest = &stripped[close + 1..];
            if bracket.trim_start().starts_with('#') {
                // `[#...]` is a comment per the LRC convention.
            } else if let Some((key, value)) = split_tag(bracket) {
                apply_tag(&mut metadata, &key, value, number, trimmed, &mut warnings);
            } else {
                had_invalid_bracket = true;
                warnings.push(Warning {
                    line: number,
                    raw: trimmed.to_owned(),
                    kind: WarningKind::InvalidBracket,
                });
            }
        }

        let content = rest.trim();
        if timestamps.is_empty() {
            if !content.is_empty() && !had_invalid_bracket {
                warnings.push(Warning {
                    line: number,
                    raw: trimmed.to_owned(),
                    kind: WarningKind::UntimedText,
                });
            }
            continue;
        }

        let (text, words) = parse_words(content, timestamps[0]);
        if timestamps.len() == 1 {
            lines.push(LyricLine {
                timestamp: timestamps[0],
                text,
                words,
            });
        } else {
            // Word timestamps are absolute and tie to a single line time.
            for timestamp in timestamps {
                lines.push(LyricLine {
                    timestamp,
                    text: text.clone(),
                    words: None,
                });
            }
        }
    }

    lines.sort_by_key(|line| line.timestamp);

    ParseResult {
        file: LrcFile { metadata, lines },
        warnings,
    }
}

/// Parses `mm:ss[.fff]`, `hh:mm:ss[.fff]` or `mm:ss:fff` timestamps.
///
/// One, two or three fraction digits are accepted (tenths, centiseconds,
/// milliseconds). A comma works as a decimal separator too.
fn parse_timestamp(token: &str) -> Option<Duration> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }

    let (main, fraction) = match token.split_once(['.', ',']) {
        Some((main, fraction)) => (main, Some(fraction)),
        None => (token, None),
    };

    let fraction_ms = match fraction {
        None => 0,
        Some(f) if f.len() == 1 => f.parse::<u64>().ok()? * 100,
        Some(f) if f.len() == 2 => f.parse::<u64>().ok()? * 10,
        Some(f) if f.len() == 3 => f.parse::<u64>().ok()?,
        Some(_) => return None,
    };

    let parts: Vec<&str> = main.split(':').collect();
    let (hours, minutes, seconds) = match parts.as_slice() {
        [m, s] => (0u64, m.parse::<u64>().ok()?, s.parse::<u64>().ok()?),
        [h, m, s] => (
            h.parse::<u64>().ok()?,
            m.parse::<u64>().ok()?,
            s.parse::<u64>().ok()?,
        ),
        _ => return None,
    };

    let total_seconds = hours
        .checked_mul(3600)?
        .checked_add(minutes.checked_mul(60)?)?
        .checked_add(seconds)?;
    Some(Duration::from_millis(
        total_seconds.checked_mul(1000)?.checked_add(fraction_ms)?,
    ))
}

/// Splits `key:value` tags. Keys are alphanumeric (LRC tags like `ti`, `ar`,
/// `length`, `offset`...).
fn split_tag(bracket: &str) -> Option<(String, String)> {
    let (key, value) = bracket.split_once(':')?;
    let key = key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some((key.to_owned(), value.trim().to_owned()))
}

fn apply_tag(
    metadata: &mut Metadata,
    key: &str,
    value: String,
    line: usize,
    raw: &str,
    warnings: &mut Vec<Warning>,
) {
    match key.to_ascii_lowercase().as_str() {
        "ti" => metadata.title = Some(value.clone()),
        "ar" => metadata.artist = Some(value.clone()),
        "al" => metadata.album = Some(value.clone()),
        "by" => metadata.author = Some(value.clone()),
        "offset" => match parse_offset(&value) {
            Some(offset) => metadata.offset_ms = offset,
            None => warnings.push(Warning {
                line,
                raw: raw.to_owned(),
                kind: WarningKind::InvalidOffset,
            }),
        },
        _ => {}
    }
    metadata.tags.push((key.to_owned(), value));
}

fn parse_offset(value: &str) -> Option<i64> {
    let value = value.trim();
    let value = value.strip_prefix('+').unwrap_or(value);
    value.parse::<i64>().ok()
}

/// Splits enhanced-LRC word timestamps (`<mm:ss.xx>`) from a line.
///
/// Returns the display text (markup removed) and, only when at least one word
/// timestamp was found, the timed words. Text before the first word timestamp
/// inherits the line timestamp.
fn parse_words(content: &str, line_time: Duration) -> (String, Option<Vec<LyricWord>>) {
    if !content.contains('<') {
        return (content.to_owned(), None);
    }

    let mut words: Vec<LyricWord> = Vec::new();
    let mut display = String::new();
    let mut current_time = line_time;
    let mut buffer = String::new();
    let mut found = false;

    let mut rest = content;
    while let Some(open) = rest.find('<') {
        buffer.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let inner = &rest[open + 1..open + close];
        if let Some(timestamp) = parse_timestamp(inner) {
            found = true;
            push_word(&mut words, &mut display, &buffer, current_time);
            buffer.clear();
            current_time = timestamp;
            rest = &rest[open + close + 1..];
        } else {
            buffer.push('<');
            rest = &rest[open + 1..];
        }
    }
    buffer.push_str(rest);

    if !found {
        return (content.to_owned(), None);
    }

    push_word(&mut words, &mut display, &buffer, current_time);
    (display, Some(words))
}

fn push_word(words: &mut Vec<LyricWord>, display: &mut String, buffer: &str, time: Duration) {
    let text = buffer.trim();
    if text.is_empty() {
        return;
    }
    words.push(LyricWord {
        timestamp: time,
        text: text.to_owned(),
    });
    if !display.is_empty() {
        display.push(' ');
    }
    display.push_str(text);
}

/// Sniffs UTF-16 without BOM from the NUL-byte pattern of ASCII-heavy text.
fn sniff_utf16_without_bom(bytes: &[u8]) -> Option<&'static Encoding> {
    let sample = &bytes[..bytes.len().min(4096)];
    if sample.len() < 4 || !sample.len().is_multiple_of(2) {
        return None;
    }
    let units = sample.len() / 2;
    let even_nuls = sample.iter().step_by(2).filter(|&&b| b == 0).count();
    let odd_nuls = sample
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|&&b| b == 0)
        .count();

    if odd_nuls * 2 > units && even_nuls * 10 < units {
        Some(UTF_16LE)
    } else if even_nuls * 2 > units && odd_nuls * 10 < units {
        Some(UTF_16BE)
    } else {
        None
    }
}

fn cjk_count(text: &str) -> usize {
    text.chars()
        .filter(|c| matches!(*c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF))
        .count()
}

fn kana_count(text: &str) -> usize {
    text.chars()
        .filter(|c| matches!(*c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF))
        .count()
}
