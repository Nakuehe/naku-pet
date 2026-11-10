//! Naku Core: Gmail & AI Logic

use base64::Engine;
use serde::{Deserialize, Serialize};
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
}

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
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailMessage {
    id: String,
    snippet: String,
    payload: GmailPayload,
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailPayload {
    headers: Vec<GmailHeader>,
    body: GmailBody,
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailHeader {
    name: String,
    value: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailBody {
    data: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct GmailResponse {
    messages: Vec<GmailMessage>,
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

pub async fn fetch_emails(settings: &AppSettings) -> Result<Vec<EmailSummary>, String> {
    if !settings.gmail_client_id.is_empty() && !settings.gmail_refresh_token.is_empty() {
        // Fetch from Gmail API
        let gmail_emails = fetch_gmail_emails(settings).await;
        match gmail_emails {
            Ok(emails) => {
                // Summarize with OpenRouter
                if !settings.openrouter_key.is_empty() {
                    return summarize_emails(&emails, settings).await;
                }
                return Ok(emails);
            }
            Err(e) => {
                return Err(format!("Gmail fetch failed: {}", e));
            }
        }
    }
    Ok(vec![])
}

async fn fetch_gmail_emails(settings: &AppSettings) -> Result<Vec<EmailSummary>, String> {
    let client = reqwest::Client::new();
    
    // Exchange refresh token for access token
    let token_url = "https://oauth2.googleapis.com/token";
    let token_response = client.post(token_url)
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &settings.gmail_refresh_token),
            ("client_id", &settings.gmail_client_id),
            ("client_secret", &settings.gmail_client_secret),
        ])
        .send()
        .await
        .map_err(|e| format!("Token exchange failed: {}", e))?;
    
    let token_data: serde_json::Value = token_response.json()
        .await
        .map_err(|e| format!("Failed to parse token response: {}", e))?;
    
    let access_token = token_data["access_token"]
        .as_str()
        .ok_or("No access token in response")?
        .to_string();
    
    // Fetch emails
    let gmail_url = "https://gmail.googleapis.com/gmail/v1/users/me/messages?q=is:unread&maxResults=10";
    let response = client.get(gmail_url)
        .header("Authorization", format!("Bearer {}", access_token))
        .send()
        .await
        .map_err(|e| format!("Gmail API request failed: {}", e))?;
    
    if !response.status().is_success() {
        let error_text = response.text().await.unwrap_or_default();
        return Err(format!("Gmail API error: {}", error_text));
    }
    
    let gmail_response: GmailResponse = response.json()
        .await
        .map_err(|e| format!("Failed to parse Gmail response: {}", e))?;
    
    let mut emails = Vec::new();
    
    for msg in gmail_response.messages {
        let subject = msg.payload.headers.iter()
            .find(|h| h.name.to_lowercase() == "subject")
            .map(|h| h.value.clone())
            .unwrap_or_default();
        
        let sender = msg.payload.headers.iter()
            .find(|h| h.name.to_lowercase() == "from")
            .map(|h| h.value.clone())
            .unwrap_or_default();
        
        let body_data = msg.payload.body.data.unwrap_or_default();
        let decoded_bytes = base64::engine::general_purpose::STANDARD.decode(&body_data)
            .unwrap_or_default();
        let decoded_body = String::from_utf8(decoded_bytes)
            .unwrap_or_default();
        
        emails.push(EmailSummary {
            id: msg.id,
            subject,
            sender,
            snippet: msg.snippet,
            summary: decoded_body.chars().take(200).collect(),
            draft_reply: String::new(),
        });
    }
    
    Ok(emails)
}

async fn summarize_emails(emails: &[EmailSummary], settings: &AppSettings) -> Result<Vec<EmailSummary>, String> {
    if settings.openrouter_key.is_empty() {
        return Ok(emails.to_vec());
    }
    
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
                    content: "You summarize emails and write draft replies. Always respond in valid JSON.".to_string(),
                },
                OpenRouterMessage {
                    role: "user".to_string(),
                    content: prompt,
                },
            ],
        };
        
        let response = client.post("https://openrouter.ai/api/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", settings.openrouter_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("OpenRouter request failed: {}", e))?;
        
        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(format!("OpenRouter error: {}", error_text));
        }
        
        let ai_response: OpenRouterResponse = response.json()
            .await
            .map_err(|e| format!("Failed to parse AI response: {}", e))?;
        
        let content = ai_response.choices.first()
            .map(|c| c.message.content.clone())
            .unwrap_or_default();
        
        // Extract JSON from response
        let json_start = content.find('{').unwrap_or(0);
        let json_end = content.rfind('}').map(|i| i + 1).unwrap_or(content.len());
        let json_str = &content[json_start..json_end];
        
        let summary_data: serde_json::Value = serde_json::from_str(json_str)
            .unwrap_or(serde_json::json!({
                "summary": "Unable to summarize",
                "draft_reply": "No draft available"
            }));
        
        summarized.push(EmailSummary {
            id: email.id.clone(),
            subject: email.subject.clone(),
            sender: email.sender.clone(),
            snippet: email.snippet.clone(),
            summary: summary_data["summary"].as_str().unwrap_or("No summary").to_string(),
            draft_reply: summary_data["draft_reply"].as_str().unwrap_or("No draft").to_string(),
        });
    }
    
    Ok(summarized)
}

pub async fn send_email(settings: &AppSettings, email_id: &str, body: &str) -> Result<(), String> {
    if settings.gmail_client_id.is_empty() || settings.gmail_refresh_token.is_empty() {
        return Err("Gmail credentials not configured".to_string());
    }
    
    let client = reqwest::Client::new();
    
    // Get access token
    let token_url = "https://oauth2.googleapis.com/token";
    let token_response = client.post(token_url)
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &settings.gmail_refresh_token),
            ("client_id", &settings.gmail_client_id),
            ("client_secret", &settings.gmail_client_secret),
        ])
        .send()
        .await
        .map_err(|e| format!("Token exchange failed: {}", e))?;
    
    let token_data: serde_json::Value = token_response.json()
        .await
        .map_err(|e| format!("Failed to parse token response: {}", e))?;
    
    let access_token = token_data["access_token"]
        .as_str()
        .ok_or("No access token")?
        .to_string();
    
    // Get email details
    let gmail_url = format!("https://gmail.googleapis.com/gmail/v1/users/me/messages/{}", email_id);
    let msg_response = client.get(&gmail_url)
        .header("Authorization", format!("Bearer {}", access_token))
        .send()
        .await
        .map_err(|e| format!("Gmail API request failed: {}", e))?;
    
    let msg: GmailMessage = msg_response.json()
        .await
        .map_err(|e| format!("Failed to parse email: {}", e))?;
    
    let to = msg.payload.headers.iter()
        .find(|h| h.name.to_lowercase() == "to")
        .map(|h| h.value.clone())
        .unwrap_or_default();
    
    let subject = msg.payload.headers.iter()
        .find(|h| h.name.to_lowercase() == "subject")
        .map(|h| h.value.clone())
        .unwrap_or_default();
    
    // Create reply message
    let reply_body = format!(
        "----- Original Message -----\nSubject: {}\nFrom: {}\n\n{}",
        subject, to, body
    );
    
    let raw_message = format!(
        "To: {}\r\nSubject: Re: {}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}",
        to, subject, reply_body
    );
    
    // Send reply
    let send_url = "https://gmail.googleapis.com/gmail/v1/users/me/messages/send";
    client.post(send_url)
        .header("Authorization", format!("Bearer {}", access_token))
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({
            "raw": base64::engine::general_purpose::STANDARD.encode(&raw_message)
        }))
        .send()
        .await
        .map_err(|e| format!("Failed to send email: {}", e))?;
    
    // Mark as read
    let mark_url = format!("https://gmail.googleapis.com/gmail/v1/users/me/messages/{}/modify", email_id);
    client.post(&mark_url)
        .header("Authorization", format!("Bearer {}", access_token))
        .json(&serde_json::json!({
            "removeLabelIds": ["UNREAD"]
        }))
        .send()
        .await
        .map_err(|e| format!("Failed to mark as read: {}", e))?;
    
    Ok(())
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
}
