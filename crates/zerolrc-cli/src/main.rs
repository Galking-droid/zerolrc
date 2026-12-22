//! Command-line tools for zerolrc: parse, inspect and match `.lrc` files.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use zerolrc_core::{LyricsIndex, WarningKind, decode, parse};

const USAGE: &str = "\
Usage: zerolrc-cli <command>

Commands:
  parse <file>              Parse one .lrc file and print a summary
  scan <dir>                Parse every .lrc/.txt file in a directory and print stats
  match <dir> <artist> <title>  Find candidate lyrics files for a song
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "parse" => run_parse(Path::new(path)),
        [cmd, path] if cmd == "scan" => run_scan(Path::new(path)),
        [cmd, dir, artist, title] if cmd == "match" => run_match(Path::new(dir), artist, title),
        _ => {
            eprint!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn run_match(dir: &Path, artist: &str, title: &str) -> ExitCode {
    let index = match LyricsIndex::scan(dir) {
        Ok(index) => index,
        Err(error) => {
            eprintln!("{}: {error}", dir.display());
            return ExitCode::FAILURE;
        }
    };

    println!("Indexed {} files in {}", index.len(), dir.display());
    let matches = index.find_all(title, artist);
    if matches.is_empty() {
        println!("No candidates for \"{artist} - {title}\"");
        return ExitCode::SUCCESS;
    }
    for candidate in matches.iter().take(5) {
        println!(
            "  [{:3}] {}",
            candidate.score,
            candidate.entry.path.display()
        );
    }
    ExitCode::SUCCESS
}

fn run_parse(path: &Path) -> ExitCode {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let (text, encoding) = decode(&bytes);
    let result = parse(&text);
    let file = &result.file;

    println!("{}", path.display());
    println!("  encoding: {}", encoding.name());
    if let Some(title) = &file.metadata.title {
        println!("  title:    {title}");
    }
    if let Some(artist) = &file.metadata.artist {
        println!("  artist:   {artist}");
    }
    println!("  offset:   {} ms", file.metadata.offset_ms);
    println!("  lines:    {}", file.lines.len());
    if !result.warnings.is_empty() {
        println!("  warnings: {}", result.warnings.len());
        for warning in &result.warnings {
            println!(
                "    line {}: {:?}  {}",
                warning.line, warning.kind, warning.raw
            );
        }
    }
    ExitCode::SUCCESS
}

fn run_scan(dir: &Path) -> ExitCode {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("{}: {error}", dir.display());
            return ExitCode::FAILURE;
        }
    };

    let mut files = 0usize;
    let mut lines = 0usize;
    let mut total_warnings = 0usize;
    let mut files_with_warnings = 0usize;
    let mut encodings: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut report = String::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_lyrics = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lrc") || ext.eq_ignore_ascii_case("txt"));
        if !is_lyrics {
            continue;
        }

        let Ok(bytes) = fs::read(&path) else {
            eprintln!("{}: could not read file", path.display());
            continue;
        };
        let (text, encoding) = decode(&bytes);
        let result = parse(&text);

        files += 1;
        lines += result.file.lines.len();
        *encodings.entry(encoding.name()).or_default() += 1;

        if !result.warnings.is_empty() {
            files_with_warnings += 1;
            total_warnings += result.warnings.len();
            let _ = writeln!(
                report,
                "  {}: {} warning(s)",
                path.display(),
                result.warnings.len()
            );
            for warning in result.warnings.iter().take(3) {
                let kind = match warning.kind {
                    WarningKind::InvalidBracket => "InvalidBracket",
                    WarningKind::InvalidOffset => "InvalidOffset",
                    WarningKind::UntimedText => "UntimedText",
                };
                let _ = writeln!(report, "    line {}: {kind}  {}", warning.line, warning.raw);
            }
        }
    }

    println!("Scanned {files} files");
    println!("  parsed lines: {lines}");
    println!("  warnings:     {total_warnings} in {files_with_warnings} file(s)");
    println!("  encodings:");
    for (name, count) in &encodings {
        println!("    {name}: {count}");
    }
    if !report.is_empty() {
        println!("  files with warnings:");
        print!("{report}");
    }
    ExitCode::SUCCESS
}
