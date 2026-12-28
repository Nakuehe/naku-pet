//! Agent Tool Registry & Execution with Safety Tiers (ReadOnly vs RequiresApproval).

use crate::llm::ToolDefinition;
use crate::memory::{format_unix_utc, now_unix, AgentMemory};
use crate::{fetch_raw_emails, send_email, AppSettings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_READ_CHARS: usize = 16_000;
const MAX_OUTPUT_CHARS: usize = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyLevel {
    ReadOnly,
    RequiresApproval,
}

#[derive(Debug, Clone)]
pub struct ToolMeta {
    pub name: &'static str,
    pub safety: SafetyLevel,
}

/// Expand leading `~` to the user's home directory.
pub fn expand_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
        if let Some(home) = dirs::home_dir() {
            let rest = trimmed.trim_start_matches('~').trim_start_matches(['/', '\\']);
            return if rest.is_empty() { home } else { home.join(rest) };
        }
    }
    PathBuf::from(trimmed)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push_str("\n...[truncated]");
        out
    }
}

/// Return the safety level for a tool name. Unknown tools default to RequiresApproval.
pub fn tool_safety(name: &str) -> SafetyLevel {
    match name {
        "get_current_time"
        | "list_dir"
        | "read_file"
        | "search_files"
        | "read_clipboard"
        | "web_fetch"
        | "web_search"
        | "list_unread_emails"
        | "recall_memory"
        | "remember_fact"
        | "save_note"
        | "list_notes"
        | "add_reminder"
        | "list_reminders" => SafetyLevel::ReadOnly,
        _ => SafetyLevel::RequiresApproval,
    }
}

/// Human-readable description of a pending tool action for the approval UI.
pub fn describe_tool_action(name: &str, args: &Value) -> String {
    match name {
        "run_shell" => format!(
            "Chạy lệnh shell:\n{}",
            args["command"].as_str().unwrap_or("")
        ),
        "write_file" => format!(
            "Ghi file: {}\n({} ký tự)",
            args["path"].as_str().unwrap_or(""),
            args["content"].as_str().map(|s| s.chars().count()).unwrap_or(0)
        ),
        "open_app_or_url" => format!(
            "Mở ứng dụng / URL: {}",
            args["target"].as_str().unwrap_or("")
        ),
        "write_clipboard" => format!(
            "Ghi vào clipboard:\n{}",
            truncate_chars(args["text"].as_str().unwrap_or(""), 200)
        ),
        "send_email_reply" => format!(
            "Gửi email trả lời (ID: {}):\n{}",
            args["email_id"].as_str().unwrap_or(""),
            truncate_chars(args["body"].as_str().unwrap_or(""), 300)
        ),
        _ => format!("Thực thi tool `{}` với tham số: {}", name, args),
    }
}

/// All tool definitions exposed to the LLM.
pub fn all_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition::function(
            "get_current_time",
            "Get the current date, time, OS, and user home directory.",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
        ToolDefinition::function(
            "list_dir",
            "List files and folders in a directory path (supports ~ for home directory).",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory path, e.g. ~/Desktop or C:\\Users" }
                },
                "required": ["path"]
            }),
        ),
        ToolDefinition::function(
            "read_file",
            "Read text content of a file (supports ~, optional 1-based start_line and end_line).",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path to read" },
                    "start_line": { "type": "integer", "description": "Optional 1-based start line" },
                    "end_line": { "type": "integer", "description": "Optional 1-based end line" }
                },
                "required": ["path"]
            }),
        ),
        ToolDefinition::function(
            "search_files",
            "Search for files whose name contains a query string inside a directory (up to depth 4).",
            json!({
                "type": "object",
                "properties": {
                    "dir": { "type": "string", "description": "Root directory to search" },
                    "query": { "type": "string", "description": "Case-insensitive substring to match in filename" }
                },
                "required": ["dir", "query"]
            }),
        ),
        ToolDefinition::function(
            "write_file",
            "Create or overwrite a file with given text content. Requires user approval.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Target file path" },
                    "content": { "type": "string", "description": "Text content to write" }
                },
                "required": ["path", "content"]
            }),
        ),
        ToolDefinition::function(
            "run_shell",
            "Execute a shell command (PowerShell on Windows, sh on macOS/Linux). Requires user approval.",
            json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to execute" }
                },
                "required": ["command"]
            }),
        ),
        ToolDefinition::function(
            "open_app_or_url",
            "Open a website URL, local file, or desktop application. Requires user approval.",
            json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "URL (https://...) or file/app path" }
                },
                "required": ["target"]
            }),
        ),
        ToolDefinition::function(
            "read_clipboard",
            "Read current plain text from the system clipboard.",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
        ToolDefinition::function(
            "write_clipboard",
            "Copy text to the system clipboard. Requires user approval.",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Text to copy" }
                },
                "required": ["text"]
            }),
        ),
        ToolDefinition::function(
            "web_search",
            "Search the web using DuckDuckGo and return top results (title, url, snippet).",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query" }
                },
                "required": ["query"]
            }),
        ),
        ToolDefinition::function(
            "web_fetch",
            "Fetch a webpage URL and extract its readable text content.",
            json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "http:// or https:// URL" }
                },
                "required": ["url"]
            }),
        ),
        ToolDefinition::function(
            "list_unread_emails",
            "Fetch unread Gmail messages (id, subject, sender, snippet).",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
        ToolDefinition::function(
            "send_email_reply",
            "Send a reply to a Gmail message by its email_id. Requires user approval.",
            json!({
                "type": "object",
                "properties": {
                    "email_id": { "type": "string", "description": "Gmail message ID" },
                    "body": { "type": "string", "description": "Reply body text" }
                },
                "required": ["email_id", "body"]
            }),
        ),
        ToolDefinition::function(
            "remember_fact",
            "Save a long-term fact or user preference into Naku's memory.",
            json!({
                "type": "object",
                "properties": {
                    "fact": { "type": "string", "description": "Fact or preference to remember" }
                },
                "required": ["fact"]
            }),
        ),
        ToolDefinition::function(
            "recall_memory",
            "Search Naku's long-term memory facts.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional keyword filter" }
                },
                "required": []
            }),
        ),
        ToolDefinition::function(
            "save_note",
            "Create or update a personal note by title.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Note title" },
                    "content": { "type": "string", "description": "Note content" }
                },
                "required": ["title", "content"]
            }),
        ),
        ToolDefinition::function(
            "list_notes",
            "List all saved personal notes.",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
        ToolDefinition::function(
            "add_reminder",
            "Schedule a proactive reminder that Naku will announce after delay_minutes.",
            json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string", "description": "Reminder message" },
                    "delay_minutes": { "type": "number", "description": "Minutes from now" }
                },
                "required": ["message", "delay_minutes"]
            }),
        ),
        ToolDefinition::function(
            "list_reminders",
            "List pending and recent reminders.",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
    ]
}

/// Execute a tool by name with JSON arguments.
pub async fn execute_tool(
    name: &str,
    args: &Value,
    settings: &AppSettings,
    memory: &Arc<Mutex<AgentMemory>>,
) -> Result<String, String> {
    match name {
        "get_current_time" => {
            let utc = format_unix_utc(now_unix());
            let home = dirs::home_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let local = get_local_time_string();
            Ok(json!({
                "local_time": local,
                "utc_time": utc,
                "os": std::env::consts::OS,
                "home_dir": home
            })
            .to_string())
        }
        "list_dir" => {
            let raw = args["path"].as_str().ok_or("Missing 'path'")?;
            let path = expand_path(raw);
            let entries = fs::read_dir(&path)
                .map_err(|e| format!("Cannot read directory '{}': {}", path.display(), e))?;
            let mut items = Vec::new();
            for entry in entries.flatten().take(100) {
                let name = entry.file_name().to_string_lossy().to_string();
                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                items.push(if is_dir {
                    format!("[DIR]  {}", name)
                } else {
                    format!("[FILE] {} ({} B)", name, size)
                });
            }
            items.sort();
            Ok(if items.is_empty() {
                "(empty directory)".to_string()
            } else {
                items.join("\n")
            })
        }
        "read_file" => {
            let raw = args["path"].as_str().ok_or("Missing 'path'")?;
            let path = expand_path(raw);
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("Cannot read '{}': {}", path.display(), e))?;
            let start = args["start_line"].as_u64().map(|n| n.max(1) as usize);
            let end = args["end_line"].as_u64().map(|n| n.max(1) as usize);
            let sliced = if start.is_some() || end.is_some() {
                let lines: Vec<&str> = content.lines().collect();
                let s = start.unwrap_or(1).saturating_sub(1).min(lines.len());
                let e = end.unwrap_or(lines.len()).min(lines.len());
                if s >= e {
                    String::new()
                } else {
                    lines[s..e].join("\n")
                }
            } else {
                content
            };
            Ok(truncate_chars(&sliced, MAX_READ_CHARS))
        }
        "search_files" => {
            let raw_dir = args["dir"].as_str().ok_or("Missing 'dir'")?;
            let query = args["query"].as_str().ok_or("Missing 'query'")?.to_lowercase();
            let root = expand_path(raw_dir);
            let mut matches = Vec::new();
            walk_search(&root, &query, 0, 4, &mut matches);
            Ok(if matches.is_empty() {
                "No matching files found.".to_string()
            } else {
                matches.join("\n")
            })
        }
        "write_file" => {
            let raw = args["path"].as_str().ok_or("Missing 'path'")?;
            let content = args["content"].as_str().ok_or("Missing 'content'")?;
            let path = expand_path(raw);
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create parent dir: {}", e))?;
                }
            }
            fs::write(&path, content)
                .map_err(|e| format!("Failed to write '{}': {}", path.display(), e))?;
            Ok(format!("Wrote {} bytes to {}", content.len(), path.display()))
        }
        "run_shell" => {
            let cmd = args["command"].as_str().ok_or("Missing 'command'")?;
            run_shell_command(cmd).await
        }
        "open_app_or_url" => {
            let target = args["target"].as_str().ok_or("Missing 'target'")?;
            open_target(target)?;
            Ok(format!("Opened: {}", target))
        }
        "read_clipboard" => read_clipboard(),
        "write_clipboard" => {
            let text = args["text"].as_str().ok_or("Missing 'text'")?;
            write_clipboard(text)?;
            Ok("Copied text to clipboard.".to_string())
        }
        "web_search" => {
            let query = args["query"].as_str().ok_or("Missing 'query'")?;
            web_search_ddg(query).await
        }
        "web_fetch" => {
            let url = args["url"].as_str().ok_or("Missing 'url'")?;
            web_fetch_url(url).await
        }
        "list_unread_emails" => {
            let emails = fetch_raw_emails(settings).await?;
            if emails.is_empty() {
                Ok("No unread emails (or Gmail is not configured).".to_string())
            } else {
                Ok(serde_json::to_string_pretty(&emails).unwrap_or_default())
            }
        }
        "send_email_reply" => {
            let email_id = args["email_id"].as_str().ok_or("Missing 'email_id'")?;
            let body = args["body"].as_str().ok_or("Missing 'body'")?;
            send_email(settings, email_id, body).await?;
            Ok(format!("Sent reply to email {}", email_id))
        }
        "remember_fact" => {
            let fact = args["fact"].as_str().ok_or("Missing 'fact'")?;
            let mut mem = memory.lock().unwrap();
            let id = mem.add_fact(fact);
            mem.save()?;
            Ok(format!("Remembered fact #{}: {}", id, fact))
        }
        "recall_memory" => {
            let query = args["query"].as_str();
            let mem = memory.lock().unwrap();
            let facts = mem.search_facts(query);
            if facts.is_empty() {
                Ok("No matching facts in memory.".to_string())
            } else {
                let lines: Vec<String> = facts
                    .into_iter()
                    .map(|f| format!("#{} [{}]: {}", f.id, format_unix_utc(f.created_at), f.content))
                    .collect();
                Ok(lines.join("\n"))
            }
        }
        "save_note" => {
            let title = args["title"].as_str().ok_or("Missing 'title'")?;
            let content = args["content"].as_str().ok_or("Missing 'content'")?;
            let mut mem = memory.lock().unwrap();
            let id = mem.save_note(title, content);
            mem.save()?;
            Ok(format!("Saved note #{} '{}'", id, title))
        }
        "list_notes" => {
            let mem = memory.lock().unwrap();
            if mem.notes.is_empty() {
                Ok("No saved notes.".to_string())
            } else {
                let lines: Vec<String> = mem
                    .notes
                    .iter()
                    .map(|n| format!("#{} **{}**: {}", n.id, n.title, n.content))
                    .collect();
                Ok(lines.join("\n"))
            }
        }
        "add_reminder" => {
            let message = args["message"].as_str().ok_or("Missing 'message'")?;
            let mins = args["delay_minutes"].as_f64().unwrap_or(5.0).max(0.1);
            let secs = (mins * 60.0).round() as i64;
            let mut mem = memory.lock().unwrap();
            let item = mem.add_reminder(message, secs);
            mem.save()?;
            Ok(format!(
                "Reminder #{} set for {} ({} min): {}",
                item.id,
                format_unix_utc(item.due_at),
                mins,
                item.message
            ))
        }
        "list_reminders" => {
            let mem = memory.lock().unwrap();
            if mem.reminders.is_empty() {
                Ok("No reminders.".to_string())
            } else {
                let lines: Vec<String> = mem
                    .reminders
                    .iter()
                    .map(|r| {
                        let status = if r.fired { "done" } else { "pending" };
                        format!("#{} [{}] {} — {}", r.id, status, format_unix_utc(r.due_at), r.message)
                    })
                    .collect();
                Ok(lines.join("\n"))
            }
        }
        _ => Err(format!("Unknown tool: {}", name)),
    }
}

fn walk_search(dir: &Path, query: &str, depth: usize, max_depth: usize, out: &mut Vec<String>) {
    if depth > max_depth || out.len() >= 50 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= 50 {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if name.to_lowercase().contains(query) {
            out.push(path.display().to_string());
        }
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            walk_search(&path, query, depth + 1, max_depth, out);
        }
    }
}

fn get_local_time_string() -> String {
    #[cfg(windows)]
    {
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", "Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz'"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format_unix_utc(now_unix()))
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("date")
            .args(["+%Y-%m-%d %H:%M:%S %Z"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format_unix_utc(now_unix()))
    }
}

async fn run_shell_command(cmd: &str) -> Result<String, String> {
    let cmd = cmd.to_string();
    let fut = tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
            .output();
        #[cfg(not(windows))]
        let output = std::process::Command::new("sh")
            .args(["-c", &cmd])
            .output();
        output
    });

    let res = tokio::time::timeout(std::time::Duration::from_secs(20), fut)
        .await
        .map_err(|_| "Command timed out after 20s".to_string())?
        .map_err(|e| format!("Failed to join shell task: {}", e))?
        .map_err(|e| format!("Failed to execute shell command: {}", e))?;

    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    let combined = format!(
        "exit_code: {}\nstdout:\n{}\nstderr:\n{}",
        res.status.code().unwrap_or(-1),
        stdout.trim(),
        stderr.trim()
    );
    Ok(truncate_chars(&combined, MAX_OUTPUT_CHARS))
}

fn open_target(target: &str) -> Result<(), String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("Empty target".to_string());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", target])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to open '{}': {}", target, e))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to open '{}': {}", target, e))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to open '{}': {}", target, e))
    }
}

fn read_clipboard() -> Result<String, String> {
    #[cfg(windows)]
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard -Raw"])
        .output()
        .map_err(|e| format!("Clipboard read failed: {}", e))?;
    #[cfg(target_os = "macos")]
    let out = std::process::Command::new("pbpaste")
        .output()
        .map_err(|e| format!("Clipboard read failed: {}", e))?;
    #[cfg(all(unix, not(target_os = "macos")))]
    let out = std::process::Command::new("xclip")
        .args(["-selection", "clipboard", "-o"])
        .output()
        .map_err(|e| format!("Clipboard read failed: {}", e))?;

    let text = String::from_utf8_lossy(&out.stdout).to_string();
    Ok(if text.trim().is_empty() {
        "(clipboard is empty)".to_string()
    } else {
        truncate_chars(&text, MAX_OUTPUT_CHARS)
    })
}

fn write_clipboard(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let escaped = text.replace('\'', "''");
        let script = format!("Set-Clipboard -Value '{}'", escaped);
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map_err(|e| format!("Clipboard write failed: {}", e))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        #[cfg(target_os = "macos")]
        let mut child = std::process::Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("pbcopy failed: {}", e))?;
        #[cfg(not(target_os = "macos"))]
        let mut child = std::process::Command::new("xclip")
            .args(["-selection", "clipboard"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("xclip failed: {}", e))?;
        if let Some(stdin) = child.stdin.as_mut() {
            stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        }
        child.wait().map_err(|e| e.to_string())?;
        Ok(())
    }
}

async fn web_fetch_url(url: &str) -> Result<String, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL must start with http:// or https://".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("NakuPetAgent/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(url).send().await.map_err(|e| format!("Fetch failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    let cleaned = strip_html_tags(&body);
    Ok(truncate_chars(&cleaned, MAX_OUTPUT_CHARS))
}

async fn web_search_ddg(query: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) NakuPet/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get("https://html.duckduckgo.com/html/")
        .query(&[("q", query)])
        .send()
        .await
        .map_err(|e| format!("Web search failed: {}", e))?;
    let html = resp.text().await.map_err(|e| e.to_string())?;
    let results = parse_ddg_results(&html);
    if results.is_empty() {
        Ok("No search results found.".to_string())
    } else {
        Ok(results.join("\n\n"))
    }
}

/// Strip HTML tags and collapse excessive whitespace for readable text extraction.
pub fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut skip_block = false;
    let lower = html.to_lowercase();
    let bytes = html.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if !in_tag && lower_bytes[i..].starts_with(b"<script") {
            skip_block = true;
            in_tag = true;
            i += 7;
            continue;
        }
        if !in_tag && lower_bytes[i..].starts_with(b"<style") {
            skip_block = true;
            in_tag = true;
            i += 6;
            continue;
        }
        if skip_block && lower_bytes[i..].starts_with(b"</script>") {
            skip_block = false;
            in_tag = false;
            i += 9;
            continue;
        }
        if skip_block && lower_bytes[i..].starts_with(b"</style>") {
            skip_block = false;
            in_tag = false;
            i += 8;
            continue;
        }
        if skip_block {
            i += 1;
            continue;
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        let len = ch.len_utf8();
        if ch == '<' {
            in_tag = true;
            out.push(' ');
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
        i += len;
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_ddg_results(html: &str) -> Vec<String> {
    let mut results = Vec::new();
    for chunk in html.split("class=\"result__a\"").skip(1).take(5) {
        let href = chunk
            .split("href=\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .unwrap_or("");
        let title_raw = chunk
            .split('>')
            .nth(1)
            .and_then(|s| s.split("</a>").next())
            .unwrap_or("");
        let snippet_raw = chunk
            .split("class=\"result__snippet\"")
            .nth(1)
            .and_then(|s| s.split('>').nth(1))
            .and_then(|s| s.split("</a>").next())
            .or_else(|| {
                chunk
                    .split("class=\"result__snippet\"")
                    .nth(1)
                    .and_then(|s| s.split('>').nth(1))
                    .and_then(|s| s.split("</div>").next())
            })
            .unwrap_or("");
        let title = strip_html_tags(title_raw);
        let snippet = strip_html_tags(snippet_raw);
        if !title.is_empty() {
            results.push(format!("- {}\n  URL: {}\n  {}", title, href, snippet));
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_safety_classification() {
        assert_eq!(tool_safety("read_file"), SafetyLevel::ReadOnly);
        assert_eq!(tool_safety("list_dir"), SafetyLevel::ReadOnly);
        assert_eq!(tool_safety("web_search"), SafetyLevel::ReadOnly);
        assert_eq!(tool_safety("run_shell"), SafetyLevel::RequiresApproval);
        assert_eq!(tool_safety("write_file"), SafetyLevel::RequiresApproval);
        assert_eq!(tool_safety("send_email_reply"), SafetyLevel::RequiresApproval);
        assert_eq!(tool_safety("unknown_tool"), SafetyLevel::RequiresApproval);
    }

    #[test]
    fn test_strip_html_tags() {
        let html = "<html><head><style>body{}</style></head><body><h1>Hello</h1><script>alert(1)</script><p>World</p></body></html>";
        assert_eq!(strip_html_tags(html), "Hello World");
    }

    #[test]
    fn test_all_tool_definitions_have_names() {
        let defs = all_tool_definitions();
        assert!(defs.len() >= 15);
        for d in defs {
            assert!(!d.function.name.is_empty());
            assert!(!d.function.description.is_empty());
        }
    }
}
