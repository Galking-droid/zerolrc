use std::time::Duration;

use encoding_rs::{GBK, SHIFT_JIS, UTF_16LE, WINDOWS_1252};
use zerolrc_core::{WarningKind, decode, parse, parse_bytes};

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

const SAMPLE: &str = "\
[ti:Test Song]
[ar:The Fixtures]
[al:Unit Tests]
[by:zerolrc]
[offset:+500]

[00:10.00]First line
[00:12.50]Second line
[00:14]No fraction
";

#[test]
fn parses_metadata_and_lines() {
    let result = parse(SAMPLE);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let file = result.file;

    assert_eq!(file.metadata.title.as_deref(), Some("Test Song"));
    assert_eq!(file.metadata.artist.as_deref(), Some("The Fixtures"));
    assert_eq!(file.metadata.album.as_deref(), Some("Unit Tests"));
    assert_eq!(file.metadata.author.as_deref(), Some("zerolrc"));
    assert_eq!(file.metadata.offset_ms, 500);

    assert_eq!(file.lines.len(), 3);
    assert_eq!(file.lines[0].timestamp, ms(10_000));
    assert_eq!(file.lines[0].text, "First line");
    assert_eq!(file.lines[2].timestamp, ms(14_000));
}

#[test]
fn positive_offset_makes_lyrics_earlier() {
    let file = parse(SAMPLE).file;
    assert_eq!(file.effective_time(&file.lines[0]), ms(9_500));
    assert_eq!(file.line_index_at(ms(9_400)), None);
    assert_eq!(file.line_index_at(ms(9_600)), Some(0));
    assert_eq!(file.line_index_at(ms(12_000)), Some(1));
}

#[test]
fn negative_offset_delays_lyrics() {
    let file = parse("[offset:-1000]\n[00:05.00]Hi\n").file;
    assert_eq!(file.effective_time(&file.lines[0]), ms(6_000));
}

#[test]
fn multiple_timestamps_expand_to_entries() {
    let file = parse("[00:08.39][00:46.35](truly)\n").file;
    assert_eq!(file.lines.len(), 2);
    assert_eq!(file.lines[0].timestamp, ms(8_390));
    assert_eq!(file.lines[1].timestamp, ms(46_350));
    assert_eq!(file.lines[0].text, "(truly)");
    assert_eq!(file.lines[1].text, "(truly)");
}

#[test]
fn enhanced_lrc_words() {
    let file = parse("[00:10.00]<00:10.00>Hello <00:10.50>world\n").file;
    let line = &file.lines[0];
    assert_eq!(line.text, "Hello world");
    let words = line.words.as_ref().expect("word timestamps");
    assert_eq!(words.len(), 2);
    assert_eq!(words[0].timestamp, ms(10_000));
    assert_eq!(words[0].text, "Hello");
    assert_eq!(words[1].timestamp, ms(10_500));
    assert_eq!(words[1].text, "world");
}

#[test]
fn lines_are_sorted_by_timestamp() {
    let file = parse("[00:20.00]B\n[00:10.00]A\n").file;
    assert_eq!(file.lines[0].text, "A");
    assert_eq!(file.lines[1].text, "B");
}

#[test]
fn annotations_after_timestamp_become_text() {
    let result = parse("[02:20.24][Solo - Marty]\n");
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    assert_eq!(result.file.lines.len(), 1);
    assert_eq!(result.file.lines[0].text, "[Solo - Marty]");
}

#[test]
fn malformed_lines_warn_but_keep_the_rest() {
    let result = parse("[00:10.00]Good\n[oops]Bad bracket\nfree text\n[00:20.00]Also good\n");
    let texts: Vec<&str> = result.file.lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["Good", "Also good"]);
    assert_eq!(result.warnings.len(), 2);
    assert!(matches!(
        result.warnings[0].kind,
        WarningKind::InvalidBracket
    ));
    assert!(matches!(result.warnings[1].kind, WarningKind::UntimedText));
}

#[test]
fn invalid_offset_warns_and_is_ignored() {
    let result = parse("[offset:abc]\n[00:01.00]Hi\n");
    assert_eq!(result.file.metadata.offset_ms, 0);
    assert!(matches!(
        result.warnings[0].kind,
        WarningKind::InvalidOffset
    ));
}

#[test]
fn unknown_tags_are_kept_verbatim() {
    let file = parse("[re:Some Editor]\n[myTag:custom value]\n").file;
    assert_eq!(file.metadata.tag("re"), Some("Some Editor"));
    assert_eq!(file.metadata.tag("mytag"), Some("custom value"));
}

#[test]
fn fraction_digits() {
    let file = parse("[00:01.5]a\n[00:02.25]b\n[00:03.125]c\n").file;
    assert_eq!(file.lines[0].timestamp, ms(1_500));
    assert_eq!(file.lines[1].timestamp, ms(2_250));
    assert_eq!(file.lines[2].timestamp, ms(3_125));
}

#[test]
fn timestamp_only_lines_are_kept() {
    let file = parse("[00:38.81][02:29.51]\n").file;
    assert_eq!(file.lines.len(), 2);
    assert!(file.lines.iter().all(|l| l.text.is_empty()));
}

#[test]
fn decodes_utf8_bom() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice("[ti:Ñandú]\n[00:01.00]Canción\n".as_bytes());
    let (text, encoding) = decode(&bytes);
    assert_eq!(encoding.name(), "UTF-8");
    assert!(!text.starts_with('\u{FEFF}'));
    assert!(text.contains("Ñandú"));
}

#[test]
fn decodes_utf16le_bom() {
    let source = "[00:01.00]Hola\n";
    let mut bytes = vec![0xFF, 0xFE];
    for unit in source.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let (text, encoding) = decode(&bytes);
    assert_eq!(encoding, UTF_16LE);
    assert_eq!(&*text, source);
}

#[test]
fn decodes_gbk() {
    let source = "[00:01.00]你好世界\n";
    let (bytes, _, had_errors) = GBK.encode(source);
    assert!(!had_errors);
    let result = parse_bytes(&bytes);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    assert_eq!(result.file.lines[0].text, "你好世界");
}

#[test]
fn decodes_shift_jis() {
    let source = "[00:01.00]こんにちは世界\n";
    let (bytes, _, had_errors) = SHIFT_JIS.encode(source);
    assert!(!had_errors);
    let (_, encoding) = decode(&bytes);
    assert_eq!(encoding, SHIFT_JIS);
}

#[test]
fn decodes_windows_1252() {
    let source = "[00:01.00]Canción\n";
    let (bytes, _, had_errors) = WINDOWS_1252.encode(source);
    assert!(!had_errors);
    let (_, encoding) = decode(&bytes);
    assert_eq!(encoding, WINDOWS_1252);
}

#[test]
fn never_panics_on_garbage() {
    let garbage = String::from_utf8_lossy(&[0x00, 0xFF, 0x5B, 0x3A, 0x5D, 0x0A, 0x40]);
    let _ = parse(&garbage);
    let _ = parse_bytes(&[0x5B, 0x39, 0x39, 0x3A, 0xFF, 0x5D]);
    let _ = parse_bytes(&[]);
    let _ = parse("[");
    let _ = parse("[00:00.00]");
}

#[test]
fn huge_timestamps_do_not_overflow() {
    let file = parse("[999999999999999999999:00.00]x\n").file;
    assert!(file.lines.is_empty());
}
