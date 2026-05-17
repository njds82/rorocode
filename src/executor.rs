/// Executor — runs file and terminal operations on behalf of agents.
///
/// In Safe mode every operation is sent as a PermissionRequest and only
/// executes after the user confirms with [y].  In Max mode operations run
/// immediately.  In Plan mode nothing is executed.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

// ─────────────────────────────────────────────
//  Operation types agents can request
// ─────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum Operation {
    /// Read a file and return its contents
    ReadFile  { path: String },
    /// Write (create/overwrite) a file
    WriteFile { path: String, content: String },
    /// Append to a file
    AppendFile { path: String, content: String },
    /// Run a shell command and return stdout+stderr
    RunCommand { cmd: String },
    /// List directory contents
    ListDir   { path: String },
}

impl Operation {
    pub fn description(&self) -> String {
        match self {
            Operation::ReadFile   { path }          => format!("Read file: {}", path),
            Operation::WriteFile  { path, .. }      => format!("Write file: {}", path),
            Operation::AppendFile { path, .. }      => format!("Append to file: {}", path),
            Operation::RunCommand { cmd }            => format!("Run command: {}", cmd),
            Operation::ListDir    { path }          => format!("List directory: {}", path),
        }
    }
}

// ─────────────────────────────────────────────
//  Executor
// ─────────────────────────────────────────────

pub struct Executor {
    /// Working directory — all file paths are relative to this
    pub workdir: PathBuf,
}

impl Executor {
    pub fn new(workdir: PathBuf) -> Self {
        Self { workdir }
    }

    /// Execute an operation, returning a human-readable result string.
    pub async fn execute(&self, op: &Operation) -> Result<String> {
        match op {
            Operation::ReadFile { path } => {
                let full = self.safe_path(path)?;
                let content = tokio::fs::read_to_string(&full)
                    .await
                    .with_context(|| format!("Cannot read {}", path))?;
                Ok(content)
            }

            Operation::WriteFile { path, content } => {
                let full = self.safe_path(path)?;
                if let Some(parent) = full.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                tokio::fs::write(&full, content)
                    .await
                    .with_context(|| format!("Cannot write {}", path))?;
                Ok(format!("✓ Written {} bytes to {}", content.len(), path))
            }

            Operation::AppendFile { path, content } => {
                let full = self.safe_path(path)?;
                if let Some(parent) = full.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                use tokio::io::AsyncWriteExt;
                let mut file = tokio::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(&full)
                    .await
                    .with_context(|| format!("Cannot open {}", path))?;
                file.write_all(content.as_bytes()).await?;
                Ok(format!("✓ Appended {} bytes to {}", content.len(), path))
            }

            Operation::RunCommand { cmd } => {
                let output = Command::new("sh")
                    .arg("-c")
                    .arg(cmd)
                    .current_dir(&self.workdir)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .output()
                    .await
                    .with_context(|| format!("Failed to run: {}", cmd))?;

                let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                let status = output.status.code().unwrap_or(-1);

                let mut result = String::new();
                if !stdout.is_empty() { result.push_str(&stdout); }
                if !stderr.is_empty() { result.push_str(&format!("\n[stderr]\n{}", stderr)); }
                if result.is_empty()  { result = format!("[exit {}]", status); }
                Ok(result)
            }

            Operation::ListDir { path } => {
                let full = self.safe_path(path)?;
                let mut entries = tokio::fs::read_dir(&full)
                    .await
                    .with_context(|| format!("Cannot list {}", path))?;

                let mut names: Vec<String> = Vec::new();
                while let Some(entry) = entries.next_entry().await? {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let is_dir = entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false);
                    names.push(if is_dir { format!("{}/", name) } else { name });
                }
                names.sort();
                Ok(names.join("\n"))
            }
        }
    }

    /// Resolve path relative to workdir and ensure it stays inside workdir (path traversal guard).
    fn safe_path(&self, path: &str) -> Result<PathBuf> {
        let p = Path::new(path);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.workdir.join(p)
        };

        // Canonicalise parent only (file may not exist yet for writes)
        let canonical_wd = self.workdir.canonicalize()
            .unwrap_or_else(|_| self.workdir.clone());

        // For existing paths, check properly
        if full.exists() {
            let canonical_full = full.canonicalize()?;
            if !canonical_full.starts_with(&canonical_wd) {
                anyhow::bail!("Path '{}' is outside the working directory — blocked for safety.", path);
            }
        } else {
            // For new files, check the normalised path
            let normalised = normalise(&full);
            if !normalised.starts_with(&canonical_wd) {
                anyhow::bail!("Path '{}' is outside the working directory — blocked for safety.", path);
            }
        }

        Ok(full)
    }
}

/// Simple path normaliser that resolves `..` without hitting the filesystem.
fn normalise(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in p.components() {
        use std::path::Component::*;
        match component {
            ParentDir => { out.pop(); }
            CurDir    => {}
            c         => out.push(c),
        }
    }
    out
}

// ─────────────────────────────────────────────
//  Parse operations from agent text responses
// ─────────────────────────────────────────────

/// Scan an agent reply for XML-style operation tags and return found operations.
///
/// Agents are prompted to use these tags:
///   <read_file path="..."/>
///   <write_file path="..." content="...">...</write_file>
///   <run_command>...</run_command>
///   <list_dir path="..."/>
pub fn parse_operations(text: &str) -> Vec<Operation> {
    let mut ops = Vec::new();

    // <run_command>cmd</run_command>
    for cap in regex_find_all(text, "<run_command>", "</run_command>") {
        ops.push(Operation::RunCommand { cmd: cap.trim().to_string() });
    }

    // <read_file path="..."/>
    for attr in regex_find_attrs(text, "read_file", "path") {
        ops.push(Operation::ReadFile { path: attr });
    }

    // <list_dir path="..."/>
    for attr in regex_find_attrs(text, "list_dir", "path") {
        ops.push(Operation::ListDir { path: attr });
    }

    // <write_file path="...">content</write_file>
    for (path, content) in regex_find_write(text) {
        ops.push(Operation::WriteFile { path, content });
    }

    ops
}

fn regex_find_all(text: &str, open: &str, close: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        let after = &rest[start + open.len()..];
        if let Some(end) = after.find(close) {
            results.push(after[..end].to_string());
            rest = &after[end + close.len()..];
        } else {
            break;
        }
    }
    results
}

fn regex_find_attrs(text: &str, tag: &str, attr: &str) -> Vec<String> {
    let mut results = Vec::new();
    let search = format!("<{}", tag);
    let mut rest = text;
    while let Some(start) = rest.find(&search) {
        let after = &rest[start..];
        let end = after.find('>').unwrap_or(after.len());
        let tag_text = &after[..end];
        let attr_search = format!("{}=\"", attr);
        if let Some(a) = tag_text.find(&attr_search) {
            let val_start = a + attr_search.len();
            if let Some(val_end) = tag_text[val_start..].find('"') {
                results.push(tag_text[val_start..val_start + val_end].to_string());
            }
        }
        rest = &after[end.min(after.len() - 1) + 1..];
        if rest.is_empty() { break; }
    }
    results
}

fn regex_find_write(text: &str) -> Vec<(String, String)> {
    let mut results = Vec::new();
    let open  = "<write_file";
    let close = "</write_file>";
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        let after = &rest[start..];
        let tag_end = after.find('>').unwrap_or(after.len());
        let tag_text = &after[..tag_end];

        // Extract path attribute
        let path = {
            let search = "path=\"";
            tag_text.find(search).and_then(|a| {
                let vs = a + search.len();
                tag_text[vs..].find('"').map(|ve| tag_text[vs..vs + ve].to_string())
            })
        };

        if let Some(path) = path {
            let body_start = tag_end + 1;
            if let Some(end) = after[body_start..].find(close) {
                let content = after[body_start..body_start + end].to_string();
                results.push((path, content));
                rest = &after[body_start + end + close.len()..];
                continue;
            }
        }

        if after.len() <= 1 { break; }
        rest = &after[1..];
    }
    results
}
