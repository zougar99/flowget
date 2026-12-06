//! Writes the version in every place the project carries one, so a release is
//! a tag and nothing else.
//!
//!     cargo run --bin bump -- 0.8.0
//!     cargo run --bin bump -- 0.8.0 --check   # says what would change
//!
//! The places: `Cargo.toml` (the app), `Cargo.lock` (the `flowget` package
//! only), the README badge, the default of `release --version` in the note the
//! portable copy ships... and `src/whats_new.rs`, which is the one place a
//! machine cannot write for a person: the notes are read by the test
//! `the_notes_of_the_current_version_are_there`, so a bump without a sheet
//! fails in CI, not in a red YAML line three steps later.
//!
//! `release.ps1` did this with three regex replaces and a tag. The tag is the
//! only part that needs git, and `git tag` is a line, not a script.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(version) = args.iter().find(|a| !a.starts_with('-')).cloned() else {
        eprintln!("usage: bump <version> [--check]");
        eprintln!("   e.g. bump 0.8.0");
        return ExitCode::FAILURE;
    };
    let check = args.iter().any(|a| a == "--check");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    match run(root, &version, check) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(root: &Path, version: &str, check: bool) -> Result<ExitCode, String> {
    let mut changes: Vec<String> = Vec::new();

    // Cargo.toml: the first `version = "..."` is the package's.
    let cargo = root.join("Cargo.toml");
    let text = fs::read_to_string(&cargo).map_err(|e| format!("{}: {e}", cargo.display()))?;
    let current =
        package_version(&text).ok_or_else(|| format!("{}: no package version", cargo.display()))?;
    if current == version {
        println!("already {version}");
    } else {
        let replaced = replace_first(
            &text,
            &format!("version = \"{current}\""),
            &format!("version = \"{version}\""),
        )?;
        changes.push(format!("Cargo.toml: {current} -> {version}"));
        if !check {
            fs::write(&cargo, replaced).map_err(|e| e.to_string())?;
        }
    }

    // Cargo.lock: the `flowget` package only (the dependencies have their own
    // numbers and none of them is ours).
    let lock = root.join("Cargo.lock");
    let text = fs::read_to_string(&lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    if let Some(replaced) = replace_lock_version(&text, version) {
        changes.push("Cargo.lock: the flowget package".to_string());
        if !check {
            fs::write(&lock, replaced).map_err(|e| e.to_string())?;
        }
    }

    // The README badge: a stale one is seen by everyone.
    let readme = root.join("README.md");
    let text = fs::read_to_string(&readme).map_err(|e| format!("{}: {e}", readme.display()))?;
    if let Some(replaced) = replace_badge(&text, version) {
        changes.push("README.md: the badge".to_string());
        if !check {
            fs::write(&readme, replaced).map_err(|e| e.to_string())?;
        }
    }

    // The note of a portable copy says the version it was built as.
    let release = root.join("src").join("bin").join("release.rs");
    let text = fs::read_to_string(&release).map_err(|e| format!("{}: {e}", release.display()))?;
    let note_version = note_version(&text);
    if let Some(found) = note_version {
        if found != version {
            let replaced = text.replace(
                &format!("FlowGet portable {found}"),
                &format!("FlowGet portable {version}"),
            );
            changes.push(format!("src/bin/release.rs: the note {found} -> {version}"));
            if !check {
                fs::write(&release, replaced).map_err(|e| e.to_string())?;
            }
        }
    }

    // The sheet: the test refuses a version without notes, so this says it
    // here instead of in CI.
    let whats_new = root.join("src").join("whats_new.rs");
    let text =
        fs::read_to_string(&whats_new).map_err(|e| format!("{}: {e}", whats_new.display()))?;
    if !text.contains(&format!("version: \"{version}\"")) {
        changes.push(format!(
            "src/whats_new.rs: NO NOTES for {version} (add a Release before tagging)"
        ));
    }

    if changes.is_empty() {
        println!("nothing to change");
    } else {
        for change in &changes {
            println!("{} {change}", if check { "would:" } else { "changed:" });
        }
    }
    if check {
        return Ok(ExitCode::SUCCESS);
    }
    // A version without a sheet is the one thing this tool refuses to leave
    // half done: the release would build and the app would have nothing to say.
    if changes.iter().any(|c| c.contains("NO NOTES")) {
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

fn package_version(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.split('"').next())
        .map(str::to_string)
}

fn note_version(text: &str) -> Option<String> {
    let start = text.find("FlowGet portable ")? + "FlowGet portable ".len();
    let rest = &text[start..];
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    Some(rest[..end].to_string())
}

fn replace_first(text: &str, from: &str, to: &str) -> Result<String, String> {
    match text.find(from) {
        Some(at) => {
            let mut out = String::with_capacity(text.len() + to.len());
            out.push_str(&text[..at]);
            out.push_str(to);
            out.push_str(&text[at + from.len()..]);
            Ok(out)
        }
        None => Err(format!("cannot find {from}")),
    }
}

fn replace_lock_version(text: &str, version: &str) -> Option<String> {
    let marker = "name = \"flowget\"\nversion = \"";
    let at = text.find(marker)? + marker.len();
    let end = text[at..].find('"')? + at;
    if &text[at..end] == version {
        return None;
    }
    Some(format!("{}{}{}", &text[..at], version, &text[end..]))
}

fn replace_badge(text: &str, version: &str) -> Option<String> {
    let marker = "badge/version-";
    let at = text.find(marker)? + marker.len();
    let end = text[at..].find('-')? + at;
    if &text[at..end] == version {
        return None;
    }
    Some(format!("{}{}{}", &text[..at], version, &text[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_version_is_the_first_one() {
        let text = "[package]\nname = \"flowget\"\nversion = \"0.7.2\"\n\n[dependencies]\nversion = \"9\"\n";
        assert_eq!(package_version(text).as_deref(), Some("0.7.2"));
    }

    #[test]
    fn the_lock_line_of_the_flowget_package_moves_and_nothing_else() {
        let text = "[[package]]\nname = \"flowget\"\nversion = \"0.7.2\"\n\n[[package]]\nname = \"zip\"\nversion = \"9.0.0\"\n";
        let replaced = replace_lock_version(text, "0.8.0").expect("the package is there");
        assert!(replaced.contains("name = \"flowget\"\nversion = \"0.8.0\""));
        assert!(replaced.contains("name = \"zip\"\nversion = \"9.0.0\""));
    }

    #[test]
    fn a_lock_already_at_the_version_is_left_alone() {
        let text = "[[package]]\nname = \"flowget\"\nversion = \"0.8.0\"\n";
        assert!(replace_lock_version(text, "0.8.0").is_none());
    }

    #[test]
    fn the_badge_moves_and_nothing_else_on_the_line() {
        let text = "src=\"https://img.shields.io/badge/version-0.7.2-4F46E5\">";
        let replaced = replace_badge(text, "0.8.0").expect("the badge");
        assert!(replaced.contains("badge/version-0.8.0-4F46E5"));
    }

    #[test]
    fn the_note_version_is_read_from_the_release_tool() {
        let text = "FlowGet portable 0.7.2\n===================\n";
        assert_eq!(note_version(text).as_deref(), Some("0.7.2"));
        assert!(note_version("nothing here").is_none());
    }
}
