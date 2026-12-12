//! Release automation: version bump + next-tag computation.
//! Port of the tested logic in the old Python `scripts/build_exe.py`.
//!
//! Usage:
//!   cargo run -q -p xtask -- bump patch|minor|major   (writes Cargo.toml, prints new)
//!   cargo run -q -p xtask -- next-tag [tags...]       (prints next release version)
//!   cargo run -q -p xtask -- set-version X.Y.Z[-sfx]  (writes Cargo.toml, prints it)

use std::path::PathBuf;
use std::process::ExitCode;

fn workspace_root() -> PathBuf {
    // xtask lives at <root>/xtask; CARGO_MANIFEST_DIR is <root>/xtask.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask dir has a parent")
        .to_path_buf()
}

fn cargo_toml_path() -> PathBuf {
    workspace_root().join("Cargo.toml")
}

/// Parse `v?X.Y.Z[-suffix]` → ((major, minor, patch), suffix).
pub fn parse_version(version: &str) -> Result<((u32, u32, u32), String), String> {
    let v = version.trim().strip_prefix('v').unwrap_or(version.trim());
    let (core, suffix) = match v.split_once('-') {
        Some((c, s)) => (c, format!("-{s}")),
        None => (v, String::new()),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return Err(format!(
            "invalid version: {version:?} (expected X.Y.Z[-suffix])"
        ));
    }
    let mut nums = [0u32; 3];
    for (i, part) in parts.iter().enumerate() {
        nums[i] = part
            .parse()
            .map_err(|_| format!("invalid version component in {version:?}"))?;
    }
    Ok(((nums[0], nums[1], nums[2]), suffix))
}

pub fn format_version(numbers: (u32, u32, u32), suffix: &str) -> String {
    format!("{}.{}.{}{}", numbers.0, numbers.1, numbers.2, suffix)
}

pub fn bump_version(version: &str, part: &str) -> Result<String, String> {
    let ((mut major, mut minor, mut patch), suffix) = parse_version(version)?;
    match part {
        "patch" => patch += 1,
        "minor" => {
            minor += 1;
            patch = 0;
        }
        "major" => {
            major += 1;
            minor = 0;
            patch = 0;
        }
        other => return Err(format!("invalid bump part: {other:?}")),
    }
    Ok(format_version((major, minor, patch), &suffix))
}

/// Highest semver among tag names (leading `v` optional), if any parse.
pub fn latest_version<'a>(tags: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut best: Option<((u32, u32, u32), String)> = None;
    for tag in tags {
        let Ok((numbers, suffix)) = parse_version(tag) else {
            continue;
        };
        let replace = match &best {
            None => true,
            Some((best_numbers, _)) => numbers > *best_numbers,
        };
        if replace {
            best = Some((numbers, suffix));
        }
    }
    best.map(|(numbers, suffix)| format_version(numbers, &suffix))
}

/// Next release version: the auto-increment rule.
/// No tags → current unchanged; file ahead of tags → file unchanged;
/// otherwise latest tag bumped by one patch (suffix preserved).
pub fn next_release_version(current: &str, tags: &[String]) -> Result<String, String> {
    let (current_numbers, current_suffix) = parse_version(current)?;
    let Some(latest) = latest_version(tags.iter().map(|s| s.as_str())) else {
        return Ok(format_version(current_numbers, &current_suffix));
    };
    let (latest_numbers, _) = parse_version(&latest)?;
    if latest_numbers < current_numbers {
        Ok(format_version(current_numbers, &current_suffix))
    } else {
        bump_version(&latest, "patch")
    }
}

fn read_workspace_version(toml_path: &std::path::Path) -> Result<String, String> {
    let text = std::fs::read_to_string(toml_path)
        .map_err(|e| format!("reading {}: {e}", toml_path.display()))?;
    let mut in_package = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[workspace.package]";
            continue;
        }
        if in_package {
            if let Some(rest) = trimmed.strip_prefix("version") {
                let rest = rest.trim_start_matches([' ', '=']);
                let value = rest.trim().trim_matches('"');
                if !value.is_empty() {
                    return Ok(value.to_string());
                }
            }
        }
    }
    Err(format!(
        "no version found under [workspace.package] in {}",
        toml_path.display()
    ))
}

fn write_workspace_version(
    toml_path: &std::path::Path,
    new_version: &str,
) -> Result<String, String> {
    let (numbers, suffix) = parse_version(new_version)?;
    let clean = format_version(numbers, &suffix);
    let text = std::fs::read_to_string(toml_path)
        .map_err(|e| format!("reading {}: {e}", toml_path.display()))?;
    let mut out_lines: Vec<String> = Vec::new();
    let mut in_package = false;
    let mut replaced = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[workspace.package]";
        }
        if in_package && !replaced && trimmed.starts_with("version") {
            out_lines.push(format!("version = \"{clean}\""));
            replaced = true;
        } else {
            out_lines.push(line.to_string());
        }
    }
    if !replaced {
        return Err("no [workspace.package] version line to replace".into());
    }
    let mut out = out_lines.join("\n");
    out.push('\n');
    std::fs::write(toml_path, out).map_err(|e| format!("writing {}: {e}", toml_path.display()))?;
    Ok(clean)
}

fn run(args: &[String]) -> Result<String, String> {
    let toml = cargo_toml_path();
    match args.first().map(|s| s.as_str()) {
        Some("bump") => {
            let part = args.get(1).map(|s| s.as_str()).unwrap_or("patch");
            let current = read_workspace_version(&toml)?;
            write_workspace_version(&toml, &bump_version(&current, part)?)
        }
        Some("set-version") => {
            let version = args
                .get(1)
                .ok_or("set-version requires a version argument")?;
            write_workspace_version(&toml, version)
        }
        Some("next-tag") => {
            let current = read_workspace_version(&toml)?;
            next_release_version(&current, &args[1..])
        }
        Some(cmd) => Err(format!(
            "unknown command: {cmd} (expected bump | next-tag | set-version)"
        )),
        None => Err("usage: xtask <bump|next-tag|set-version> ...".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(version) => {
            println!("{version}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bump_rules() {
        assert_eq!(bump_version("0.0.1-alpha", "patch").unwrap(), "0.0.2-alpha");
        assert_eq!(bump_version("0.0.1-alpha", "minor").unwrap(), "0.1.0-alpha");
        assert_eq!(bump_version("0.0.1-alpha", "major").unwrap(), "1.0.0-alpha");
        assert_eq!(bump_version("v1.2.3", "patch").unwrap(), "1.2.4");
        assert!(bump_version("1.2", "patch").is_err());
    }

    #[test]
    fn next_release_rules() {
        assert_eq!(
            next_release_version("0.0.1-alpha", &[]).unwrap(),
            "0.0.1-alpha"
        );
        assert_eq!(
            next_release_version("0.0.1-alpha", &["v0.0.1-alpha".into()]).unwrap(),
            "0.0.2-alpha"
        );
        assert_eq!(
            next_release_version("0.0.9-alpha", &["v0.0.1-alpha".into(), "junk".into()]).unwrap(),
            "0.0.9-alpha"
        );
    }

    #[test]
    fn write_and_read_workspace_version() {
        let dir = std::env::temp_dir().join(format!("winset-xtask-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Cargo.toml");
        std::fs::write(
            &path,
            "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.0.1-alpha\"\nedition = \"2021\"\n",
        )
        .unwrap();
        assert_eq!(read_workspace_version(&path).unwrap(), "0.0.1-alpha");
        assert_eq!(
            write_workspace_version(&path, "v0.0.2-alpha").unwrap(),
            "0.0.2-alpha"
        );
        assert_eq!(read_workspace_version(&path).unwrap(), "0.0.2-alpha");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
