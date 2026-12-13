//! Winget app backup/restore, ported from Python
//! `src/apps/winget_manager.py`: export to winget JSON (+ derived
//! TXT), import via native `winget import` (JSON, optionally a
//! filtered subset via temp file) or per-package installs (TXT)
//! with a reinstall failure log. Latest versions by default.

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const INSTALLED_LIST_FILENAME: &str = "installed_apps_with_ids.txt";
pub const REINSTALL_LOG_FILENAME: &str = "winget_reinstall_log.txt";
const KNOWN_SOURCES: &[&str] = &["winget", "msstore"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WingetPackage {
    #[serde(rename = "PackageIdentifier")]
    pub package_id: String,
    #[serde(rename = "Version", skip_serializing_if = "Option::is_none", default)]
    pub version: Option<String>,
    #[serde(skip)]
    pub source: Option<String>,
}

impl WingetPackage {
    pub fn new(
        package_id: &str,
        version: Option<String>,
        source: Option<String>,
    ) -> Result<Self, String> {
        validate_id(package_id).map_err(|e| e.to_string())?;
        if let Some(v) = &version {
            validate_version(v)?;
        }
        Ok(Self {
            package_id: package_id.trim().to_string(),
            version,
            source: source
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty()),
        })
    }
    fn key(&self) -> (String, Option<String>) {
        (self.package_id.clone(), self.source.clone())
    }
}

fn validate_id(id: &str) -> Result<(), String> {
    let id = id.trim();
    if id.is_empty() || id.len() > 128 {
        return Err(format!("invalid package identifier: {id:?}"));
    }
    // No leading '-' (flag smuggling), no shell metacharacters.
    let valid = id.chars().enumerate().all(|(i, c)| {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-') && !(i == 0 && c == '-')
    });
    // first char must be alphanumeric
    let first_ok = id
        .chars()
        .next()
        .map(|c| c.is_ascii_alphanumeric())
        .unwrap_or(false);
    if !valid || !first_ok {
        return Err(format!("invalid package identifier: {id:?}"));
    }
    Ok(())
}

fn validate_version(version: &str) -> Result<(), String> {
    let valid = !version.is_empty()
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
        && version
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false);
    if !valid || version.len() > 64 {
        return Err(format!("invalid version: {version:?}"));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct ExportDoc {
    #[serde(rename = "Sources")]
    sources: Option<Vec<ExportSource>>,
}
#[derive(Debug, Deserialize)]
struct ExportSource {
    #[serde(rename = "Packages", default)]
    packages: Vec<ExportPackage>,
    #[serde(rename = "SourceDetails", default)]
    source_details: Option<SourceDetails>,
}
#[derive(Debug, Deserialize)]
struct ExportPackage {
    #[serde(rename = "PackageIdentifier")]
    package_identifier: String,
    #[serde(rename = "Version", default)]
    version: Option<String>,
}
#[derive(Debug, Deserialize)]
struct SourceDetails {
    #[serde(rename = "Name", default)]
    name: Option<String>,
}

pub fn parse_export_value(data: &JsonValue) -> Result<Vec<WingetPackage>, String> {
    let doc: ExportDoc =
        serde_json::from_value(data.clone()).map_err(|e| format!("invalid winget export: {e}"))?;
    let sources = doc
        .sources
        .ok_or("No sources found in winget export file.")?;
    if sources.is_empty() {
        return Err("No sources found in winget export file.".into());
    }
    let mut out = Vec::new();
    for source in &sources {
        let source_name = source.source_details.as_ref().and_then(|d| d.name.clone());
        for pkg in &source.packages {
            out.push(WingetPackage::new(
                &pkg.package_identifier,
                pkg.version.clone(),
                source_name.clone(),
            )?);
        }
    }
    Ok(out)
}

pub fn load_export(path: &Path) -> Result<Vec<WingetPackage>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let value: JsonValue = serde_json::from_str(&text)
        .map_err(|e| format!("Invalid JSON in {}: {e}", path.display()))?;
    parse_export_value(&value)
}

pub fn format_installed_list(packages: &[WingetPackage]) -> String {
    let mut out = String::new();
    for pkg in packages {
        out.push_str(&pkg.package_id);
        if let Some(v) = &pkg.version {
            out.push_str(&format!(" --version {v}"));
        }
        if let Some(s) = &pkg.source {
            out.push_str(&format!("  # {s}"));
        }
        out.push('\n');
    }
    out
}

pub fn parse_installed_list(text: &str) -> Result<Vec<WingetPackage>, String> {
    let mut out = Vec::new();
    for (lineno, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (head, comment) = match line.split_once('#') {
            Some((h, c)) => (h, Some(c.trim())),
            None => (line, None),
        };
        let tokens: Vec<&str> = head.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }
        let mut version: Option<String> = None;
        let mut i = 1;
        while i < tokens.len() {
            let tok = tokens[i];
            if tok == "--version" {
                let v = tokens
                    .get(i + 1)
                    .ok_or_else(|| format!("Line {}: --version without value", lineno + 1))?;
                version = Some((*v).to_string());
                i += 2;
            } else if let Some(v) = tok.strip_prefix("--version=") {
                version = Some(v.to_string());
                i += 1;
            } else {
                return Err(format!("Line {}: unexpected token {tok:?}", lineno + 1));
            }
        }
        let source = comment
            .filter(|c| KNOWN_SOURCES.contains(&c.to_lowercase().as_str()))
            .map(|c| c.to_lowercase());
        out.push(
            WingetPackage::new(tokens[0], version, source)
                .map_err(|e| format!("Line {}: {e}", lineno + 1))?,
        );
    }
    Ok(out)
}

pub fn load_installed_list(path: &Path) -> Result<Vec<WingetPackage>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_installed_list(&text)
}

/// Build a filtered export document (subset selection), preserving
/// each source's SourceDetails. Versions stripped when requested.
pub fn build_filtered_export(
    data: &JsonValue,
    selected: &[WingetPackage],
    ignore_versions: bool,
) -> Result<JsonValue, String> {
    let wanted: HashSet<(String, Option<String>)> = selected.iter().map(|p| p.key()).collect();
    let sources = data
        .get("Sources")
        .and_then(|v| v.as_array())
        .ok_or("No sources found in winget export file.")?;
    let mut new_sources = Vec::new();
    for source in sources {
        let source_name = source
            .get("SourceDetails")
            .and_then(|d| d.get("Name"))
            .and_then(|v| v.as_str())
            // Package sources are normalised to lower-case in
            // `WingetPackage::new`; match export casing to that.
            .map(|name| name.trim().to_lowercase());
        let mut kept = Vec::new();
        if let Some(packages) = source.get("Packages").and_then(|v| v.as_array()) {
            for entry in packages {
                let Some(id) = entry.get("PackageIdentifier").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !wanted.contains(&(id.to_string(), source_name.clone())) {
                    continue;
                }
                let mut new_entry = entry.clone();
                if ignore_versions {
                    if let Some(obj) = new_entry.as_object_mut() {
                        obj.remove("Version");
                    }
                }
                kept.push(new_entry);
            }
        }
        if !kept.is_empty() {
            let mut new_source = source.clone();
            if let Some(obj) = new_source.as_object_mut() {
                obj.insert("Packages".into(), JsonValue::Array(kept));
            }
            new_sources.push(new_source);
        }
    }
    let mut result = data.clone();
    if let Some(obj) = result.as_object_mut() {
        obj.insert("Sources".into(), JsonValue::Array(new_sources));
    }
    Ok(result)
}

pub fn find_winget() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in ["winget.exe", "winget"] {
            let candidate = dir.join(name);
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join("AppData/Local"))
                .unwrap_or_default()
        });
    let candidate = local
        .join("Microsoft")
        .join("WindowsApps")
        .join("winget.exe");
    candidate.exists().then_some(candidate)
}

#[derive(Debug, Default)]
#[allow(dead_code)] // packages retained as result API for callers/tests
pub struct ExportResult {
    pub success: bool,
    pub message: String,
    pub packages: Vec<WingetPackage>,
    pub text_path: Option<PathBuf>,
}

#[derive(Debug, Default)]
#[allow(dead_code)] // success retained as result API for callers/tests
pub struct ImportResult {
    pub success: bool,
    pub message: String,
    pub succeeded: Vec<WingetPackage>,
    pub failed: Vec<(WingetPackage, String)>,
    pub log_path: Option<PathBuf>,
}

pub struct WingetRunner {
    exe: PathBuf,
}

impl WingetRunner {
    pub fn new(exe: PathBuf) -> Self {
        Self { exe }
    }

    fn run(&self, args: &[&str], timeout: Duration) -> Result<(i32, String, String), String> {
        let mut cmd = Command::new(&self.exe);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to run winget: {e}"))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or("failed to capture winget stdout")?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or("failed to capture winget stderr")?;
        // Drain both pipes on their own threads while the child runs.
        // A full pipe buffer would otherwise block winget forever while
        // this thread polls `try_wait`. Readers forward chunks over a
        // channel; after the child exits we drain only briefly instead
        // of joining the readers, because a detached grandchild (e.g.
        // winget's installer host) may inherit the pipe write-end and
        // keep it open indefinitely, so EOF may never arrive.
        let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
        let tx_out = tx.clone();
        let tx_err = tx.clone();
        let _stdout_reader = std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match std::io::Read::read(&mut stdout, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx_out.send((true, buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let _stderr_reader = std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match std::io::Read::read(&mut stderr, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx_err.send((false, buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        drop(tx);
        let mut out_buf: Vec<u8> = Vec::new();
        let mut err_buf: Vec<u8> = Vec::new();
        let drain = |rx: &std::sync::mpsc::Receiver<(bool, Vec<u8>)>,
                     out_buf: &mut Vec<u8>,
                     err_buf: &mut Vec<u8>| {
            while let Ok((is_stdout, chunk)) = rx.try_recv() {
                if is_stdout {
                    out_buf.extend_from_slice(&chunk);
                } else {
                    err_buf.extend_from_slice(&chunk);
                }
            }
        };
        let grace_drain = |rx: &std::sync::mpsc::Receiver<(bool, Vec<u8>)>,
                           out_buf: &mut Vec<u8>,
                           err_buf: &mut Vec<u8>| {
            let deadline = Instant::now() + Duration::from_millis(500);
            loop {
                match rx.recv_timeout(Duration::from_millis(25)) {
                    Ok((is_stdout, chunk)) => {
                        if is_stdout {
                            out_buf.extend_from_slice(&chunk);
                        } else {
                            err_buf.extend_from_slice(&chunk);
                        }
                        if Instant::now() >= deadline {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if Instant::now() >= deadline {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        };
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    drain(&rx, &mut out_buf, &mut err_buf);
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        grace_drain(&rx, &mut out_buf, &mut err_buf);
                        return Err(format!("winget timed out after {}s", timeout.as_secs()));
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    grace_drain(&rx, &mut out_buf, &mut err_buf);
                    return Err(format!("waiting on winget failed: {e}"));
                }
            }
        };
        grace_drain(&rx, &mut out_buf, &mut err_buf);
        Ok((
            status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out_buf).into_owned(),
            String::from_utf8_lossy(&err_buf).into_owned(),
        ))
    }

    pub fn export_apps(&self, output_path: &Path, include_versions: bool) -> ExportResult {
        if let Some(parent) = output_path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return ExportResult {
                    success: false,
                    message: format!("Cannot create export folder: {e}"),
                    ..Default::default()
                };
            }
        }
        let out_str = output_path.to_string_lossy().into_owned();
        let mut args: Vec<&str> = vec!["export", "-o", &out_str, "--accept-source-agreements"];
        if include_versions {
            args.push("--include-versions");
        }
        let (code, stdout, stderr) = match self.run(&args, Duration::from_secs(300)) {
            Ok(v) => v,
            Err(e) => {
                return ExportResult {
                    success: false,
                    message: e,
                    ..Default::default()
                }
            }
        };
        if code != 0 {
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                stderr.trim().to_string()
            };
            return ExportResult {
                success: false,
                message: format!("winget export failed (exit code {code}). {detail}"),
                ..Default::default()
            };
        }
        let packages = match load_export(output_path) {
            Ok(p) => p,
            Err(e) => {
                return ExportResult {
                    success: false,
                    message: format!("Export file created but could not be parsed: {e}"),
                    ..Default::default()
                }
            }
        };
        let text_path = output_path
            .parent()
            .map(|p| p.join(INSTALLED_LIST_FILENAME))
            .unwrap_or_else(|| PathBuf::from(INSTALLED_LIST_FILENAME));
        if let Err(e) = std::fs::write(&text_path, format_installed_list(&packages)) {
            return ExportResult {
                success: false,
                message: format!(
                    "Exported JSON to {} but failed to write {INSTALLED_LIST_FILENAME}: {e}",
                    output_path.display()
                ),
                packages,
                ..Default::default()
            };
        }
        ExportResult {
            success: true,
            message: format!("Export complete: {} packages.", packages.len()),
            packages,
            text_path: Some(text_path),
        }
    }

    pub fn import_apps(
        &self,
        import_path: &Path,
        ignore_versions: bool,
        selected: Option<&[WingetPackage]>,
        progress: &mut dyn FnMut(String),
    ) -> ImportResult {
        if let Some(sel) = selected {
            if sel.is_empty() {
                return ImportResult {
                    success: false,
                    message: "No packages selected to install.".into(),
                    ..Default::default()
                };
            }
        }
        let suffix = import_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        match suffix.as_str() {
            "json" => {
                let text = match std::fs::read_to_string(import_path) {
                    Ok(t) => t,
                    Err(e) => return ImportResult { success: false, message: e.to_string(), ..Default::default() },
                };
                let data: JsonValue = match serde_json::from_str(&text) {
                    Ok(v) => v,
                    Err(e) => return ImportResult { success: false, message: format!("Invalid JSON: {e}"), ..Default::default() },
                };
                let file_packages = match parse_export_value(&data) {
                    Ok(p) => p,
                    Err(e) => return ImportResult { success: false, message: e, ..Default::default() },
                };
                let chosen = select_packages(&file_packages, selected);
                if chosen.is_empty() {
                    return ImportResult { success: false, message: "None of the selected packages are in that file.".into(), ..Default::default() };
                }
                let needs_filter = selected.is_some() && chosen.len() < file_packages.len();
                self.import_json(import_path, &data, &chosen, ignore_versions, needs_filter, progress)
            }
            "txt" => {
                let file_packages = match load_installed_list(import_path) {
                    Ok(p) => p,
                    Err(e) => return ImportResult { success: false, message: e, ..Default::default() },
                };
                let chosen = select_packages(&file_packages, selected);
                if chosen.is_empty() {
                    let message = if selected.is_some() {
                        "None of the selected packages are in that file.".to_string()
                    } else {
                        format!("No packages found in {}.", import_path.file_name().unwrap_or_default().to_string_lossy())
                    };
                    return ImportResult { success: false, message, ..Default::default() };
                }
                self.import_list(import_path, &chosen, ignore_versions, progress)
            }
            _ => ImportResult {
                success: false,
                message: format!("Unsupported import file type '.{suffix}'. Choose a winget export .json or an installed-apps .txt list."),
                ..Default::default()
            },
        }
    }

    fn import_json(
        &self,
        import_path: &Path,
        data: &JsonValue,
        packages: &[WingetPackage],
        ignore_versions: bool,
        needs_filter: bool,
        progress: &mut dyn FnMut(String),
    ) -> ImportResult {
        progress(format!("Importing {} app(s)…", packages.len()));
        let mut temp_path: Option<PathBuf> = None;
        let mut effective = import_path.to_path_buf();
        if needs_filter {
            let filtered = match build_filtered_export(data, packages, ignore_versions) {
                Ok(v) => v,
                Err(e) => {
                    return ImportResult {
                        success: false,
                        message: format!("Could not prepare selected import: {e}"),
                        failed: packages.iter().map(|p| (p.clone(), e.clone())).collect(),
                        ..Default::default()
                    }
                }
            };
            let stem = format!("winget_import_{}", std::process::id());
            let candidate = std::env::temp_dir().join(format!("{stem}.json"));
            if let Err(e) = std::fs::write(&candidate, filtered.to_string()) {
                return ImportResult {
                    success: false,
                    message: format!("Could not prepare selected import: {e}"),
                    failed: packages
                        .iter()
                        .map(|p| (p.clone(), e.to_string()))
                        .collect(),
                    ..Default::default()
                };
            }
            temp_path = Some(candidate.clone());
            effective = candidate;
        }
        let effective_str = effective.to_string_lossy().into_owned();
        let mut args: Vec<&str> = vec![
            "import",
            "-i",
            &effective_str,
            "--accept-package-agreements",
            "--accept-source-agreements",
        ];
        if ignore_versions {
            args.push("--ignore-versions");
        }
        let outcome = self.run(&args, Duration::from_secs(1800));
        if let Some(tmp) = temp_path {
            let _ = std::fs::remove_file(tmp);
        }
        match outcome {
            Ok((0, _, _)) => ImportResult {
                success: true,
                message: format!("Imported {} packages.", packages.len()),
                succeeded: packages.to_vec(),
                ..Default::default()
            },
            Ok((code, stdout, stderr)) => {
                let detail = if stderr.trim().is_empty() {
                    stdout.trim().to_string()
                } else {
                    stderr.trim().to_string()
                };
                ImportResult {
                    success: false,
                    message: format!("winget import failed (exit code {code}). {detail}"),
                    failed: packages
                        .iter()
                        .map(|p| (p.clone(), detail.clone()))
                        .collect(),
                    ..Default::default()
                }
            }
            Err(e) => ImportResult {
                success: false,
                message: e.clone(),
                failed: packages.iter().map(|p| (p.clone(), e.clone())).collect(),
                ..Default::default()
            },
        }
    }

    fn import_list(
        &self,
        import_path: &Path,
        packages: &[WingetPackage],
        ignore_versions: bool,
        progress: &mut dyn FnMut(String),
    ) -> ImportResult {
        let mut succeeded = Vec::new();
        let mut failed: Vec<(WingetPackage, String)> = Vec::new();
        for (i, pkg) in packages.iter().enumerate() {
            progress(format!(
                "Installing {} ({}/{})…",
                pkg.package_id,
                i + 1,
                packages.len()
            ));
            let mut args: Vec<String> = vec![
                "install".into(),
                "--id".into(),
                pkg.package_id.clone(),
                "--accept-package-agreements".into(),
                "--accept-source-agreements".into(),
            ];
            if !ignore_versions {
                if let Some(v) = &pkg.version {
                    args.push("--version".into());
                    args.push(v.clone());
                }
            }
            if let Some(source) = &pkg.source {
                if KNOWN_SOURCES.contains(&source.as_str()) {
                    args.push("--source".into());
                    args.push(source.clone());
                }
            }
            let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            match self.run(&arg_refs, Duration::from_secs(1800)) {
                Ok((0, _, _)) => succeeded.push(pkg.clone()),
                Ok((code, stdout, stderr)) => {
                    let detail = if stderr.trim().is_empty() {
                        stdout.trim().to_string()
                    } else {
                        stderr.trim().to_string()
                    };
                    failed.push((
                        pkg.clone(),
                        if detail.is_empty() {
                            format!("exit code {code}")
                        } else {
                            detail
                        },
                    ));
                }
                Err(e) => failed.push((pkg.clone(), e)),
            }
        }
        let log_path = import_path
            .parent()
            .map(|p| p.join(REINSTALL_LOG_FILENAME))
            .unwrap_or_else(|| PathBuf::from(REINSTALL_LOG_FILENAME));
        let log_content = if failed.is_empty() {
            "All packages installed successfully.\n".to_string()
        } else {
            failed
                .iter()
                .map(|(p, d)| {
                    let first = d.lines().next().unwrap_or("");
                    if first.is_empty() {
                        format!("{} -- FAILED", p.package_id)
                    } else {
                        format!("{} -- FAILED: {first}", p.package_id)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        };
        let log_write = std::fs::write(&log_path, log_content);
        let mut message = format!(
            "Installed {} of {} packages.",
            succeeded.len(),
            packages.len()
        );
        if !failed.is_empty() {
            message.push_str(&format!(
                " {} failed -- see {}.",
                failed.len(),
                REINSTALL_LOG_FILENAME
            ));
        }
        let log_path = match log_write {
            Ok(()) => Some(log_path),
            Err(e) => {
                message.push_str(&format!(" Could not write the reinstall log: {e}."));
                None
            }
        };
        ImportResult {
            success: failed.is_empty(),
            message,
            succeeded,
            failed,
            log_path,
        }
    }
}

fn select_packages(
    file_packages: &[WingetPackage],
    selected: Option<&[WingetPackage]>,
) -> Vec<WingetPackage> {
    match selected {
        None => file_packages.to_vec(),
        Some(sel) => {
            let wanted: HashSet<(String, Option<String>)> = sel.iter().map(|p| p.key()).collect();
            file_packages
                .iter()
                .filter(|p| wanted.contains(&p.key()))
                .cloned()
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_txt_both_shapes() {
        let pkgs = parse_installed_list(
            "Git.Git --version 2.56.1.2  # winget\nMicrosoft.Edge # Microsoft Edge\n\n# comment\n",
        )
        .unwrap();
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].version.as_deref(), Some("2.56.1.2"));
        assert_eq!(pkgs[0].source.as_deref(), Some("winget"));
        assert_eq!(pkgs[1].source, None);
    }

    #[test]
    fn parse_txt_rejects_injection() {
        assert!(parse_installed_list("Git.Git & echo pwned\n").is_err());
        assert!(parse_installed_list("--force --version 1\n").is_err());
    }

    #[test]
    fn format_round_trip() {
        let pkgs = parse_installed_list("7zip.7zip --version 26.06  # winget\n").unwrap();
        assert_eq!(
            format_installed_list(&pkgs),
            "7zip.7zip --version 26.06  # winget\n"
        );
    }

    #[test]
    fn filtered_export_matches_source_names_case_insensitively() {
        let data = serde_json::json!({
            "Sources": [{
                "SourceDetails": { "Name": "Winget" },
                "Packages": [
                    { "PackageIdentifier": "Git.Git", "Version": "2.56.1.2" },
                    { "PackageIdentifier": "Other.App", "Version": "1.0" }
                ]
            }]
        });
        let selected = vec![WingetPackage::new(
            "Git.Git",
            Some("2.56.1.2".to_string()),
            Some("winget".to_string()),
        )
        .unwrap()];
        let filtered = build_filtered_export(&data, &selected, true).unwrap();
        let packages = filtered["Sources"][0]["Packages"].as_array().unwrap();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0]["PackageIdentifier"], "Git.Git");
        assert!(packages[0].get("Version").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn runner_drains_more_than_a_pipe_buffer() {
        // Regression test for the try_wait/wait_with_output deadlock:
        // cmd writes ~660 KB of stdout, far past the 64 KB pipe buffer.
        let runner = WingetRunner::new(PathBuf::from("cmd.exe"));
        let (code, stdout, _stderr) = runner
            .run(
                &[
                    "/c",
                    "for /L %i in (1,1,20000) do @echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
                ],
                Duration::from_secs(60),
            )
            .unwrap();
        assert_eq!(code, 0);
        assert!(
            stdout.len() > 64 * 1024,
            "stdout was {} bytes",
            stdout.len()
        );
    }
}
