//! Unified OpenAI-compatible LLM client supporting OpenRouter and local Ollama
//! with native function/tool calling.

use crate::AppSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type", default = "default_function_type")]
    pub kind: String,
    pub function: FunctionCall,
}

fn default_function_type() -> String {
    "function".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
            name: Some(name.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionDefinition,
}

impl ToolDefinition {
    pub fn function(name: impl Into<String>, description: impl Into<String>, parameters: Value) -> Self {
        Self {
            kind: "function".to_string(),
            function: FunctionDefinition {
                name: name.into(),
                description: description.into(),
                parameters,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub provider: String,
    pub endpoint: String,
    pub api_key: Option<String>,
    pub model: String,
}

impl LlmConfig {
    pub fn from_settings(settings: &AppSettings) -> Result<Self, String> {
        let provider = settings.llm_provider.trim().to_lowercase();
        if provider == "ollama" {
            let base = settings.ollama_url.trim().trim_end_matches('/');
            let base = if base.is_empty() {
                "http://localhost:11434/v1"
            } else {
                base
            };
            let endpoint = if base.ends_with("/chat/completions") {
                base.to_string()
            } else {
                format!("{}/chat/completions", base)
            };
            let model = if settings.ollama_model.trim().is_empty() {
                "qwen2.5:7b".to_string()
            } else {
                settings.ollama_model.trim().to_string()
            };
            Ok(Self {
                provider: "ollama".to_string(),
                endpoint,
                api_key: None,
                model,
            })
        } else {
            if settings.openrouter_key.trim().is_empty() {
                return Err("Chưa cấu hình OpenRouter API key (hoặc hãy chuyển sang Ollama trong Settings)".to_string());
            }
            let model = if settings.openrouter_model.trim().is_empty() {
                "qwen/qwen3-32b".to_string()
            } else {
                settings.openrouter_model.trim().to_string()
            };
            Ok(Self {
                provider: "openrouter".to_string(),
                endpoint: "https://openrouter.ai/api/v1/chat/completions".to_string(),
                api_key: Some(settings.openrouter_key.trim().to_string()),
                model,
            })
        }
    }
}

#[derive(Debug, Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<&'a ToolDefinition>,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

/// Call OpenRouter or Ollama Chat Completions API with optional tool definitions.
pub async fn chat_completion(
    config: &LlmConfig,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
) -> Result<ChatMessage, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let payload = ChatCompletionRequest {
        model: &config.model,
        messages,
        tools: tools.iter().collect(),
    };

    let mut req = client
        .post(&config.endpoint)
        .header("Content-Type", "application/json");

    if let Some(key) = &config.api_key {
        req = req.bearer_auth(key);
    }
    if config.provider == "openrouter" {
        req = req
            .header("HTTP-Referer", "https://github.com/Nakuehe/naku-pet")
            .header("X-Title", "Naku Pet Agent");
    }

    let resp = req
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("LLM request failed ({}): {}", config.provider, e))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("LLM API error ({}): {}", status, body));
    }

    let parsed: ChatCompletionResponse = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse LLM response: {}", e))?;

    parsed
        .choices
        .into_iter()
        .next()
        .map(|c| c.message)
        .ok_or_else(|| "LLM returned no choices".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_llm_config_openrouter_requires_key() {
        let mut s = AppSettings::default();
        assert!(LlmConfig::from_settings(&s).is_err());

        s.openrouter_key = "sk-or-test".to_string();
        let cfg = LlmConfig::from_settings(&s).unwrap();
        assert_eq!(cfg.provider, "openrouter");
        assert_eq!(cfg.api_key.as_deref(), Some("sk-or-test"));
        assert!(cfg.endpoint.contains("openrouter.ai"));
    }

    #[test]
    fn test_llm_config_ollama() {
        let mut s = AppSettings::default();
        s.llm_provider = "ollama".to_string();
        s.ollama_url = "http://127.0.0.1:11434/v1/".to_string();
        s.ollama_model = "llama3.1".to_string();
        let cfg = LlmConfig::from_settings(&s).unwrap();
        assert_eq!(cfg.provider, "ollama");
        assert_eq!(cfg.endpoint, "http://127.0.0.1:11434/v1/chat/completions");
        assert_eq!(cfg.model, "llama3.1");
        assert!(cfg.api_key.is_none());
    }
}
