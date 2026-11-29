//! Workspace automation for a daimon app.
//!
//! Tasks:
//! - `cargo xtask fmt [--check]` — run (or check) `cargo fmt`.
//! - `cargo xtask layers` — enforce that `daimon-a2a` stays pure: no IO, no
//!   runtime, no storage.
//! - `cargo xtask secrets` — scan the workspace for credential-shaped strings.
//!
//! Secret patterns are assembled from fragments and the scanner's own
//! implementation files are excluded, so the scanner does not flag itself.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Entry point: dispatches the first argument as the task name.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(task) = args.first().map(String::as_str) else {
        print_usage();
        return ExitCode::from(2);
    };
    let rest = &args[1..];
    let result = match task {
        "fmt" => run_fmt(rest),
        "layers" => run_layers(),
        "secrets" => run_secrets(),
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        other => {
            eprintln!("unknown xtask task: {other}");
            print_usage();
            Err(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(()) => ExitCode::FAILURE,
    }
}

/// Prints xtask usage.
fn print_usage() {
    eprintln!(
        "Usage: cargo xtask <task>\n\nTasks:\n  \
         fmt [--check]  Format the workspace (or only check with --check)\n  \
         layers         Check crate layering rules\n  \
         secrets        Scan the workspace for credential-shaped strings"
    );
}

/// Workspace root: the parent of this crate's manifest directory.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Runs `cargo fmt --all`, adding `-- --check` in check mode.
fn run_fmt(args: &[String]) -> Result<(), ()> {
    let check = args.iter().any(|arg| arg.as_str() == "--check");
    let mut command = Command::new("cargo");
    command.arg("fmt").arg("--all");
    if check {
        command.arg("--").arg("--check");
    }
    command.current_dir(workspace_root());
    let status = command.status().map_err(|err| {
        eprintln!("failed to run cargo fmt: {err}");
    })?;
    if status.success() {
        Ok(())
    } else {
        eprintln!("cargo fmt failed with status: {status}");
        Err(())
    }
}

/// Checks the layering rules described in the crate docs.
fn run_layers() -> Result<(), ()> {
    let root = workspace_root();
    let mut errors: Vec<String> = Vec::new();

    let core_manifest = read_text(&root.join("crates/daimon-a2a/Cargo.toml"), &mut errors);
    for forbidden in ["tokio", "clap", "reqwest", "rusqlite"] {
        if core_manifest.contains(forbidden) {
            errors.push(format!("daimon-a2a must not depend on {forbidden}"));
        }
    }

    let core_source = collect_source(&root.join("crates/daimon-a2a/src"), &mut errors);
    for forbidden in [
        "std::fs",
        "std::net",
        "std::process",
        "println!",
        "eprintln!",
    ] {
        if core_source.contains(forbidden) {
            errors.push(format!(
                "daimon-a2a source must not contain {forbidden} (no IO in core)"
            ));
        }
    }

    if errors.is_empty() {
        println!("layers: ok");
        Ok(())
    } else {
        for error in &errors {
            eprintln!("layers: {error}");
        }
        Err(())
    }
}

/// Scans workspace files for credential-shaped strings.
fn run_secrets() -> Result<(), ()> {
    let root = workspace_root();
    let mut files: Vec<PathBuf> = Vec::new();
    collect_files(&root, &root, &mut files);
    let patterns = secret_patterns();
    let mut findings: Vec<String> = Vec::new();
    for file in &files {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        if text.contains('\0') {
            continue;
        }
        for (index, line) in text.lines().enumerate() {
            for pattern in &patterns {
                if line.contains(pattern.as_str()) {
                    findings.push(format!(
                        "{}:{}: matches a credential pattern",
                        display_path(&root, file),
                        index + 1
                    ));
                }
            }
            if looks_like_credential_assignment(line) {
                findings.push(format!(
                    "{}:{}: looks like a hardcoded credential assignment",
                    display_path(&root, file),
                    index + 1
                ));
            }
        }
    }
    if findings.is_empty() {
        println!("secrets: no findings in {} files", files.len());
        Ok(())
    } else {
        for finding in &findings {
            eprintln!("secrets: {finding}");
        }
        Err(())
    }
}

/// Credential marker substrings, assembled from fragments so this file does
/// not itself contain them literally.
fn secret_patterns() -> Vec<String> {
    vec![
        ["-----BEGIN ", "PRIVATE KEY-----"].concat(),
        ["-----BEGIN ", "RSA PRIVATE KEY-----"].concat(),
        ["-----BEGIN ", "OPENSSH PRIVATE KEY-----"].concat(),
        ["gh", "p_"].concat(),
        ["gh", "o_"].concat(),
        ["gh", "u_"].concat(),
        ["github", "_pat_"].concat(),
        ["AK", "IA"].concat(),
        ["xox", "b-"].concat(),
        ["xox", "p-"].concat(),
        ["sk", "-live-"].concat(),
    ]
}

/// Heuristic: a credential keyword assigned a quoted literal on one line.
fn looks_like_credential_assignment(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let keywords = [
        ["api", "_key"].concat(),
        ["api", "-key"].concat(),
        ["access", "_token"].concat(),
        ["client", "_secret"].concat(),
        ["pass", "word"].concat(),
    ];
    let has_keyword = keywords
        .iter()
        .any(|keyword| lower.contains(keyword.as_str()));
    if !has_keyword {
        return false;
    }
    (lower.contains('=') || lower.contains(':')) && lower.contains('"')
}

/// Recursively collects scannable files under `dir`.
///
/// Skips `.git` and `target`, plus the scanner implementations themselves
/// (`xtask`, the shell fallback and the git hook), which must name the
/// patterns they search for.
fn collect_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name == ".git" || name == "target" {
                continue;
            }
            collect_files(root, &path, out);
        } else if path.is_file() {
            let relative = display_path(root, &path);
            if relative.starts_with("xtask/")
                || relative == "scripts/secret-scan.sh"
                || relative == ".githooks/pre-commit"
            {
                continue;
            }
            out.push(path);
        }
    }
}

/// Recursively concatenates Rust sources under `dir` for layer checks.
fn collect_source(dir: &Path, errors: &mut Vec<String>) -> String {
    let mut combined = String::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        errors.push(format!("cannot read {}", dir.display()));
        return combined;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            combined.push_str(&collect_source(&path, errors));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            match std::fs::read_to_string(&path) {
                Ok(text) => combined.push_str(&text),
                Err(err) => errors.push(format!("cannot read {}: {err}", path.display())),
            }
        }
    }
    combined
}

/// Reads a text file, recording a layer error when it cannot be read.
fn read_text(path: &Path, errors: &mut Vec<String>) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|err| {
        errors.push(format!("cannot read {}: {err}", path.display()));
        String::new()
    })
}

/// Renders `path` relative to the workspace root for messages.
fn display_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_assignment_heuristic_flags_quoted_secret() {
        let line = ["api", "_key = \"abc123\""].concat();
        assert!(looks_like_credential_assignment(&line));
    }

    #[test]
    fn credential_assignment_heuristic_ignores_plain_code() {
        assert!(!looks_like_credential_assignment("let total = 1 + 2;"));
        assert!(!looks_like_credential_assignment(
            "fn ping() -> bool { true }"
        ));
    }

    #[test]
    fn secret_patterns_cover_common_token_shapes() {
        let patterns = secret_patterns();
        assert!(patterns
            .iter()
            .any(|pattern| pattern.contains("PRIVATE KEY")));
        assert!(patterns.len() >= 8);
    }
}
