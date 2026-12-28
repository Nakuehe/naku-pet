//! Naku Core: Gmail, Voice & AI Agent Logic

pub mod agent;
pub mod llm;
pub mod memory;
pub mod tools;
pub mod voice;

pub use voice::{list_voices, speak};

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EmailSummary {
    pub id: String,
    pub subject: String,
    pub sender: String,
    pub snippet: String,
    pub summary: String,
    pub draft_reply: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppSettings {
    pub openrouter_key: String,
    pub openrouter_model: String,
    pub gmail_client_id: String,
    pub gmail_client_secret: String,
    pub gmail_refresh_token: String,
    pub enable_email: bool,
    pub enable_facebook: bool,
    pub enable_tiktok: bool,
    #[serde(default = "default_tts_voice")]
    pub tts_voice: String,
    #[serde(default = "default_true")]
    pub tts_enabled: bool,
    #[serde(default = "default_llm_provider")]
    pub llm_provider: String,
    #[serde(default = "default_ollama_url")]
    pub ollama_url: String,
    #[serde(default = "default_ollama_model")]
    pub ollama_model: String,
    #[serde(default)]
    pub agent_persona: String,
    #[serde(default = "default_max_steps")]
    pub max_agent_steps: usize,
}

fn default_tts_voice() -> String { "Linh".to_string() }
fn default_true() -> bool { true }
fn default_llm_provider() -> String { "openrouter".to_string() }
fn default_ollama_url() -> String { "http://localhost:11434/v1".to_string() }
fn default_ollama_model() -> String { "qwen2.5:7b".to_string() }
fn default_max_steps() -> usize { 8 }

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            openrouter_key: String::new(),
            openrouter_model: "qwen/qwen3-32b".to_string(),
            gmail_client_id: String::new(),
            gmail_client_secret: String::new(),
            gmail_refresh_token: String::new(),
            enable_email: true,
            enable_facebook: false,
            enable_tiktok: false,
            tts_voice: "Linh".to_string(),
            tts_enabled: true,
            llm_provider: default_llm_provider(),
            ollama_url: default_ollama_url(),
            ollama_model: default_ollama_model(),
            agent_persona: String::new(),
            max_agent_steps: default_max_steps(),
        }
    }
}

impl AppSettings {
    pub fn load() -> Result<Self, String> {
        let path = Self::config_path();
        let path_buf = std::path::PathBuf::from(&path);
        if path_buf.exists() {
            let content = fs::read_to_string(&path_buf)
                .map_err(|e| format!("Failed to read config: {}", e))?;
            serde_json::from_str(&content)
                .map_err(|e| format!("Failed to parse config: {}", e))
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        let path_buf = std::path::PathBuf::from(&path);
        if let Some(parent) = path_buf.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {}", e))?;
        }
        let content = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {}", e))?;
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write config: {}", e))?;
        Ok(())
    }

    fn config_path() -> String {
        let dir = dirs::config_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        dir.join("naku-pet").join("config.json").to_str()
            .unwrap_or("").to_string()
    }

    pub fn test_openrouter(&self) -> Result<String, String> {
        if self.openrouter_key.is_empty() {
            return Err("No OpenRouter API key configured".to_string());
        }
        Ok("OpenRouter API key configured".to_string())
    }

    pub fn test_gmail(&self) -> Result<String, String> {
        if self.gmail_client_id.is_empty() || self.gmail_refresh_token.is_empty() {
            return Err("Gmail credentials not fully configured".to_string());
        }
        Ok("Gmail credentials configured".to_string())
    }

    fn gmail_configured(&self) -> bool {
        !self.gmail_client_id.is_empty() && !self.gmail_refresh_token.is_empty()
    }
}

/// Gmail `messages.list` only returns ids, so we must fetch each message separately.
#[derive(Debug, Serialize, Deserialize)]
struct GmailListResponse {
    #[serde(default)]
    messages: Vec<GmailListMessage>,
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailListMessage {
    id: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailMessage {
    id: String,
    #[serde(default)]
    thread_id: Option<String>,
    #[serde(default)]
    snippet: Option<String>,
    #[serde(default)]
    payload: Option<GmailPayload>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct GmailPayload {
    #[serde(default)]
    headers: Vec<GmailHeader>,
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailHeader {
    name: String,
    value: String,
}

impl GmailMessage {
    fn header(&self, name: &str) -> String {
        self.payload.as_ref()
            .map(|p| p.headers.iter()
                .find(|h| h.name.eq_ignore_ascii_case(name))
                .map(|h| h.value.clone())
                .unwrap_or_default())
            .unwrap_or_default()
    }

    fn snippet_or_default(&self) -> String {
        self.snippet.clone().unwrap_or_default()
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenRouterRequest {
    model: String,
    messages: Vec<OpenRouterMessage>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenRouterMessage {
    role: String,
    content: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenRouterResponse {
    choices: Vec<OpenRouterChoice>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenRouterChoice {
    message: OpenRouterMessage,
}

/// Exchange the refresh token for a short-lived access token.
async fn gmail_access_token(settings: &AppSettings) -> Result<String, String> {
    let client = reqwest::Client::new();
    let token_url = "https://oauth2.googleapis.com/token";
    let response = client.post(token_url)
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &settings.gmail_refresh_token),
            ("client_id", &settings.gmail_client_id),
            ("client_secret", &settings.gmail_client_secret),
        ])
        .send()
        .await
        .map_err(|e| format!("Token exchange failed: {}", e))?;

    let status = response.status();
    let token_data: serde_json::Value = response.json()
        .await
        .map_err(|e| format!("Failed to parse token response: {}", e))?;

    if !status.is_success() {
        return Err(format!(
            "Token exchange failed ({}): {}",
            status,
            token_data["error_description"].as_str()
                .or_else(|| token_data["error"].as_str())
                .unwrap_or("unknown error")
        ));
    }

    token_data["access_token"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or("No access token in token response".to_string())
}

/// Fetch unread Gmail messages WITHOUT AI summarization. Returns an empty
/// list when Gmail is not configured (same contract the old fetch_emails had).
pub async fn fetch_raw_emails(settings: &AppSettings) -> Result<Vec<EmailSummary>, String> {
    if !settings.gmail_configured() {
        return Ok(vec![]);
    }
    let access_token = gmail_access_token(settings).await?;
    let client = reqwest::Client::new();

    // Step 1: list unread message ids. NOTE: list responses contain only
    // `{id, threadId}` - payload/snippet are never included here.
    let gmail_url = "https://gmail.googleapis.com/gmail/v1/users/me/messages?q=is:unread&maxResults=10";
    let response = client.get(gmail_url)
        .bearer_auth(&access_token)
        .send()
        .await
        .map_err(|e| format!("Gmail API request failed: {}", e))?;

    if !response.status().is_success() {
        let error_text = response.text().await.unwrap_or_default();
        return Err(format!("Gmail API error: {}", error_text));
    }

    let list: GmailListResponse = response.json()
        .await
        .map_err(|e| format!("Failed to parse Gmail list response: {}", e))?;

    // Step 2: fetch each message. `format=metadata` returns all headers + snippet.
    // Một message lỗi (quyền, Gmail glitch...) chỉ bị skip — không giết cả đợt.
    let mut emails = Vec::new();
    for listed in list.messages {
        // Serial requests keep things simple and avoid hammering the API.
        let detail_url = format!(
            "https://gmail.googleapis.com/gmail/v1/users/me/messages/{}?format=metadata",
            listed.id
        );
        let fetch_result: Result<GmailMessage, String> = async {
            let msg_response = client
                .get(&detail_url)
                .bearer_auth(&access_token)
                .send()
                .await
                .map_err(|e| format!("Gmail API request failed: {}", e))?;

            if !msg_response.status().is_success() {
                let error_text = msg_response.text().await.unwrap_or_default();
                return Err(format!("Gmail API error: {}", error_text));
            }

            msg_response
                .json()
                .await
                .map_err(|e| format!("Failed to parse Gmail message {}: {}", listed.id, e))
        }
        .await;

        let msg = match fetch_result {
            Ok(m) => m,
            Err(e) => {
                eprintln!("[naku] skip message {}: {}", listed.id, e);
                continue;
            }
        };

        emails.push(EmailSummary {
            id: msg.id.clone(),
            subject: msg.header("Subject"),
            sender: msg.header("From"),
            snippet: msg.snippet_or_default(),
            summary: String::new(), // filled by AI summary, else snippet below
            draft_reply: String::new(),
        });
    }

    // Fall back to the snippet as preview when AI is unavailable.
    for email in &mut emails {
        if email.summary.is_empty() {
            email.summary = email.snippet.clone();
        }
    }

    Ok(emails)
}

/// Split scan results into wanted notifications based on toggles.
pub fn filter_emails(emails: Vec<EmailSummary>, settings: &AppSettings) -> Vec<EmailSummary> {
    emails.into_iter()
        .filter(|email| {
            let from = email.sender.to_lowercase();
            // Facebook notifications arrive from facebookmail.com, TikTok from tiktok.com.
            if from.contains("facebookmail.com") || from.contains("facebook.com") {
                return settings.enable_facebook;
            }
            if from.contains("tiktok.com") {
                return settings.enable_tiktok;
            }
            settings.enable_email
        })
        .collect()
}

/// Drop emails the user has dismissed from the list we show.
pub fn apply_dismissed(emails: Vec<EmailSummary>, dismissed: &[String]) -> Vec<EmailSummary> {
    emails
        .into_iter()
        .filter(|e| !dismissed.contains(&e.id))
        .collect()
}

/// Combine the shown list with fresh AI summaries and cached ones, preserving
/// the order of `shown`. Per email priority: fresh > cache > shown itself.
pub fn merge_summaries(
    shown: &[EmailSummary],
    cache: &HashMap<String, EmailSummary>,
    fresh: &[EmailSummary],
) -> Vec<EmailSummary> {
    shown
        .iter()
        .map(|e| {
            fresh
                .iter()
                .find(|f| f.id == e.id)
                .or_else(|| cache.get(&e.id))
                .cloned()
                .unwrap_or_else(|| e.clone())
        })
        .collect()
}

/// AI failed for this email: keep it in the list with the snippet as summary
/// and no draft, instead of failing the whole batch.
fn fallback_summary(email: &EmailSummary) -> EmailSummary {
    let mut e = email.clone();
    if e.summary.is_empty() {
        e.summary = e.snippet.clone();
    }
    e.draft_reply = String::new();
    e
}

/// Approve chỉ được gửi khi có draft thật — chặn gửi email rỗng/lẫn cho người nhận.
pub fn validate_draft(draft: &str) -> Result<(), String> {
    if draft.trim().is_empty() {
        Err("Draft is empty - configure OpenRouter or dismiss this email".to_string())
    } else {
        Ok(())
    }
}

pub async fn summarize_emails(emails: &[EmailSummary], settings: &AppSettings) -> Result<Vec<EmailSummary>, String> {
    let client = reqwest::Client::new();
    let mut summarized = Vec::new();

    for email in emails {
        let prompt = format!(
            "You are a helpful assistant. Summarize this email in one sentence and write a polite draft reply.\n\n\
             Subject: {}\n\
             From: {}\n\
             Content: {}\n\n\
             Respond in JSON format: {{\"summary\": \"one sentence summary\", \"draft_reply\": \"draft reply text\"}}",
            email.subject, email.sender, email.snippet
        );

        let request = OpenRouterRequest {
            model: settings.openrouter_model.clone(),
            messages: vec![
                OpenRouterMessage {
                    role: "system".to_string(),
                    content: "You summarize emails and write draft replies. Respond with only a valid JSON object, no markdown fences or extra text.".to_string(),
                },
                OpenRouterMessage {
                    role: "user".to_string(),
                    content: prompt,
                },
            ],
        };

        // Một email lỗi AI chỉ fallback về snippet — không giết cả batch.
        let ai_result: Result<String, String> = async {
            let response = client
                .post("https://openrouter.ai/api/v1/chat/completions")
                .bearer_auth(&settings.openrouter_key)
                .header("Content-Type", "application/json")
                .json(&request)
                .send()
                .await
                .map_err(|e| format!("OpenRouter request failed: {}", e))?;

            if !response.status().is_success() {
                let error_text = response.text().await.unwrap_or_default();
                return Err(format!("OpenRouter error: {}", error_text));
            }

            let ai_response: OpenRouterResponse = response
                .json()
                .await
                .map_err(|e| format!("Failed to parse AI response: {}", e))?;

            Ok(ai_response
                .choices
                .first()
                .map(|c| c.message.content.clone())
                .unwrap_or_default())
        }
        .await;

        let content = match ai_result {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[naku] AI failed for {}: {}", email.id, e);
                summarized.push(fallback_summary(email));
                continue;
            }
        };

        summarized.push(EmailSummary {
            id: email.id.clone(),
            subject: email.subject.clone(),
            sender: email.sender.clone(),
            snippet: email.snippet.clone(),
            summary: extract_json_field(&content, "summary"),
            draft_reply: extract_json_field(&content, "draft_reply"),
        });
    }

    Ok(summarized)
}

/// Extract a field from a JSON object possibly embedded in AI prose, e.g.
/// reasoning models may emit text around the JSON. Falls back to defaults.
fn extract_json_field(content: &str, field: &str) -> String {
    let default = if field == "summary" { "Unable to summarize" } else { "No draft available" };
    let start = match content.find('{') {
        Some(i) => i,
        None => return default.to_string(),
    };
    let end = content.rfind('}').map(|i| i + 1).unwrap_or(content.len());
    if end <= start {
        return default.to_string();
    }
    serde_json::from_str::<serde_json::Value>(&content[start..end])
        .ok()
        .and_then(|v| v[field].as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| default.to_string())
}

pub async fn send_email(settings: &AppSettings, email_id: &str, body: &str) -> Result<(), String> {
    if !settings.gmail_configured() {
        return Err("Gmail credentials not configured".to_string());
    }

    let access_token = gmail_access_token(settings).await?;
    let client = reqwest::Client::new();

    // Get message details (metadata format includes all headers + thread id).
    let gmail_url = format!(
        "https://gmail.googleapis.com/gmail/v1/users/me/messages/{}?format=metadata",
        email_id
    );
    let msg_response = client.get(&gmail_url)
        .bearer_auth(&access_token)
        .send()
        .await
        .map_err(|e| format!("Gmail API request failed: {}", e))?;

    if !msg_response.status().is_success() {
        let error_text = msg_response.text().await.unwrap_or_default();
        return Err(format!("Gmail API error: {}", error_text));
    }

    let msg: GmailMessage = msg_response.json()
        .await
        .map_err(|e| format!("Failed to parse email: {}", e))?;

    // Reply must go to the original sender, not the "To" header (which is us).
    let to = msg.header("From");
    if to.is_empty() {
        return Err("Original message has no From header".to_string());
    }
    let msg_id = msg.header("Message-Id");
    let subject = msg.header("Subject");
    let thread_id = msg.thread_id.clone();

    let reply_body = format!(
        "Hi {},

{}

----- Original message -----
Subject: {}
From: {}

{}",
        sender_display_name(&to), body, subject, to, msg.snippet_or_default()
    );

    let mut raw_message = format!(
        "From: me\r\nTo: {}\r\nSubject: Re: {}\r\nContent-Type: text/plain; charset=utf-8\r\n",
        to, subject
    );
    if !msg_id.is_empty() {
        // Standard threading headers so the reply lands in the same conversation.
        raw_message.push_str(&format!("In-Reply-To: {}\r\nReferences: {}\r\n", msg_id, msg_id));
    }
    raw_message.push_str("\r\n");
    raw_message.push_str(&reply_body);

    // Gmail send API requires base64url (not standard base64).
    use base64::Engine;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw_message.as_bytes());

    let mut send_body = serde_json::json!({ "raw": raw });
    if let Some(tid) = &thread_id {
        send_body["threadId"] = serde_json::Value::String(tid.clone());
    }

    let send_url = "https://gmail.googleapis.com/gmail/v1/users/me/messages/send";
    let send_response = client.post(send_url)
        .bearer_auth(&access_token)
        .header("Content-Type", "application/json")
        .json(&send_body)
        .send()
        .await
        .map_err(|e| format!("Failed to send email: {}", e))?;

    if !send_response.status().is_success() {
        let status = send_response.status();
        let error_text = send_response.text().await.unwrap_or_default();
        return Err(format!("Failed to send email ({}): {}", status, error_text));
    }

    // Only mark as read once the reply actually went out.
    mark_email_read(settings, email_id).await
}

/// Mark a Gmail message as read by removing the UNREAD label.
pub async fn mark_email_read(settings: &AppSettings, email_id: &str) -> Result<(), String> {
    let access_token = gmail_access_token(settings).await?;
    let client = reqwest::Client::new();
    let mark_url = format!(
        "https://gmail.googleapis.com/gmail/v1/users/me/messages/{}/modify",
        email_id
    );
    let mark_response = client
        .post(&mark_url)
        .bearer_auth(&access_token)
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({ "removeLabelIds": ["UNREAD"] }))
        .send()
        .await
        .map_err(|e| format!("Failed to mark as read: {}", e))?;

    if !mark_response.status().is_success() {
        let status = mark_response.status();
        let error_text = mark_response.text().await.unwrap_or_default();
        return Err(format!(
            "Failed to mark as read ({}): {}",
            status, error_text
        ));
    }

    Ok(())
}

fn sender_display_name(from: &str) -> String {
    let from = from.trim();
    match from.find('<') {
        Some(idx) if from.ends_with('>') => from[..idx].trim().to_string(),
        _ => from.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_default() {
        let settings = AppSettings::default();
        assert!(settings.openrouter_key.is_empty());
        assert_eq!(settings.openrouter_model, "qwen/qwen3-32b");
    }

    #[test]
    fn test_extract_json_field() {
        assert_eq!(extract_json_field("{\"summary\": \"hey\", \"draft_reply\": \"yo\"}", "summary"), "hey");
        assert_eq!(extract_json_field("blah ichter {\"summary\": \"hey\"}#", "summary"), "hey");
        assert_eq!(extract_json_field("no json here", "summary"), "Unable to summarize");
        assert_eq!(extract_json_field("{\"summary\": \"a}", "summary"), "Unable to summarize");
    }

    #[test]
    fn test_sender_display_name() {
        assert_eq!(sender_display_name("John Doe <j@d.com>"), "John Doe");
        assert_eq!(sender_display_name("j@d.com"), "j@d.com");
    }

    #[test]
    fn test_filter_emails() {
        let make = |id: &str, sender: &str| EmailSummary {
            id: id.into(),
            subject: "".into(),
            sender: sender.into(),
            snippet: "".into(),
            summary: "".into(),
            draft_reply: "".into(),
        };
        let all = vec![
            make("1", "no-reply@facebookmail.com"),
            make("2", "no-reply@tiktok.com"),
            make("3", "someone@example.com"),
        ];

        // Default: plain email on, FB/TikTok off -> only normal email kept
        let settings = AppSettings::default();
        let got = filter_emails(all.clone(), &settings);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, "3");

        // All sources on -> everything kept
        let mut settings = AppSettings::default();
        settings.enable_facebook = true;
        settings.enable_tiktok = true;
        assert_eq!(filter_emails(all.clone(), &settings).len(), 3);

        // All sources off -> nothing shown
        let mut settings = AppSettings::default();
        settings.enable_email = false;
        assert!(filter_emails(all, &settings).is_empty());
    }

    #[test]
    fn test_apply_dismissed() {
        let make = |id: &str| EmailSummary {
            id: id.into(), subject: "".into(), sender: "".into(),
            snippet: "".into(), summary: "".into(), draft_reply: "".into(),
        };
        let emails = vec![make("1"), make("2"), make("3")];
        let got = apply_dismissed(emails, &["2".to_string()]);
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|e| e.id != "2"));
    }

    #[test]
    fn test_merge_summaries_prefers_fresh_then_cache_keeps_order() {
        use std::collections::HashMap;
        let mk = |id: &str, summary: &str| EmailSummary {
            id: id.into(), subject: "".into(), sender: "".into(),
            snippet: "".into(), summary: summary.into(), draft_reply: "".into(),
        };
        let shown = vec![mk("1", "raw1"), mk("2", "raw2"), mk("3", "raw3")];
        let mut cache = HashMap::new();
        cache.insert("2".to_string(), mk("2", "cached2"));
        let fresh = vec![mk("3", "ai3")];
        let got = merge_summaries(&shown, &cache, &fresh);
        assert_eq!(got.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["1", "2", "3"]);
        assert_eq!(got[0].summary, "raw1");   // không cache, không fresh -> giữ nguyên (đã fallback snippet)
        assert_eq!(got[1].summary, "cached2");
        assert_eq!(got[2].summary, "ai3");
    }

    #[test]
    fn test_fallback_summary() {
        let email = EmailSummary {
            id: "1".into(), subject: "s".into(), sender: "x".into(),
            snippet: "snip".into(), summary: "".into(), draft_reply: "old draft".into(),
        };
        let got = fallback_summary(&email);
        assert_eq!(got.summary, "snip");     // summary rỗng -> lấy snippet
        assert_eq!(got.draft_reply, "");     // draft cũ bị xóa (AI fail, không gửi gì sai)
        assert_eq!(got.id, "1");

        let email2 = EmailSummary {
            id: "2".into(), subject: "s".into(), sender: "x".into(),
            snippet: "snip".into(), summary: "already".into(), draft_reply: "".into(),
        };
        let got2 = fallback_summary(&email2);
        assert_eq!(got2.summary, "already"); // summary có sẵn thì giữ
    }

    #[test]
    fn test_validate_draft() {
        assert!(validate_draft("Hello!").is_ok());
        assert!(validate_draft("").is_err());
        assert!(validate_draft("   \n ").is_err());
    }
}
