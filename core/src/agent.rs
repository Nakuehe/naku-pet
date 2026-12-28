//! Naku Agent Loop: ReAct + Tool-Calling + Human-in-the-Loop (HITL) Approval.

use crate::llm::{chat_completion, ChatMessage, LlmConfig, ToolCall};
use crate::memory::{format_unix_utc, now_unix, AgentMemory};
use crate::tools::{all_tool_definitions, describe_tool_action, execute_tool, tool_safety, SafetyLevel};
use crate::AppSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApproval {
    pub approval_id: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub arguments: Value,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PausedAgentRun {
    pub messages: Vec<ChatMessage>,
    pub remaining_tool_calls: Vec<ToolCall>,
    pub pending: PendingApproval,
    pub step: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Thinking { step: usize },
    ToolStarted { name: String, summary: String },
    ToolFinished { name: String, ok: bool, preview: String },
    ApprovalRequired { approval: PendingApproval },
    AssistantMessage { content: String },
    Error { message: String },
}

#[derive(Debug, Clone)]
pub enum AgentRunOutcome {
    Completed {
        reply: String,
    },
    NeedsApproval {
        approval: PendingApproval,
        state: PausedAgentRun,
    },
}

fn build_system_prompt(settings: &AppSettings, memory: &AgentMemory) -> String {
    let custom = settings.agent_persona.trim();
    let base = if custom.is_empty() {
        "Bạn là Naku, một AI Desktop Agent thông minh, thân thiện và thực tế sống trên màn hình máy tính của người dùng. \
         Bạn có thể đọc/ghi file, chạy lệnh shell, tìm kiếm web, đọc clipboard, quản lý Gmail, ghi chú, nhắc việc và ghi nhớ sở thích người dùng. \
         Hãy trả lời ngắn gọn, rõ ràng bằng tiếng Việt (hoặc theo ngôn ngữ người dùng). \
         Luôn dùng tool khi cần dữ liệu thật thay vì đoán mò. Không bịa kết quả tool."
    } else {
        custom
    };

    let mut prompt = format!(
        "{}\n\nThời gian hiện tại (UTC): {}\nHệ điều hành: {}",
        base,
        format_unix_utc(now_unix()),
        std::env::consts::OS
    );

    if !memory.facts.is_empty() {
        prompt.push_str("\n\n[Ký ức dài hạn về người dùng]:");
        for f in memory.facts.iter().rev().take(12).rev() {
            prompt.push_str(&format!("\n- {}", f.content));
        }
    }

    let pending_reminders: Vec<_> = memory.reminders.iter().filter(|r| !r.fired).collect();
    if !pending_reminders.is_empty() {
        prompt.push_str("\n\n[Nhắc việc đang chờ]:");
        for r in pending_reminders.iter().take(5) {
            prompt.push_str(&format!("\n- {} ({})", r.message, format_unix_utc(r.due_at)));
        }
    }

    prompt
}

/// Start a new agent turn for a user prompt.
pub async fn run_agent_turn<F>(
    user_input: &str,
    settings: &AppSettings,
    memory: &Arc<Mutex<AgentMemory>>,
    on_event: F,
) -> Result<AgentRunOutcome, String>
where
    F: Fn(AgentEvent) + Send + Sync,
{
    let config = LlmConfig::from_settings(settings)?;
    let system_prompt;
    let mut messages = Vec::new();
    {
        let mem = memory.lock().unwrap();
        system_prompt = build_system_prompt(settings, &mem);
        messages.push(ChatMessage::system(system_prompt));
        for m in &mem.history {
            messages.push(m.clone());
        }
    }
    let user_msg = ChatMessage::user(user_input);
    messages.push(user_msg.clone());

    {
        let mut mem = memory.lock().unwrap();
        mem.push_history(user_msg);
        let _ = mem.save();
    }

    continue_agent_loop(config, messages, Vec::new(), 0, settings, memory, &on_event).await
}

/// Resume a paused agent turn after the user approves or denies the pending tool call.
pub async fn resume_agent_turn<F>(
    mut paused: PausedAgentRun,
    approved: bool,
    settings: &AppSettings,
    memory: &Arc<Mutex<AgentMemory>>,
    on_event: F,
) -> Result<AgentRunOutcome, String>
where
    F: Fn(AgentEvent) + Send + Sync,
{
    let config = LlmConfig::from_settings(settings)?;
    let pending = paused.pending.clone();

    let tool_output = if approved {
        on_event(AgentEvent::ToolStarted {
            name: pending.tool_name.clone(),
            summary: pending.description.clone(),
        });
        match execute_tool(&pending.tool_name, &pending.arguments, settings, memory).await {
            Ok(out) => {
                on_event(AgentEvent::ToolFinished {
                    name: pending.tool_name.clone(),
                    ok: true,
                    preview: preview_text(&out),
                });
                out
            }
            Err(err) => {
                on_event(AgentEvent::ToolFinished {
                    name: pending.tool_name.clone(),
                    ok: false,
                    preview: preview_text(&err),
                });
                format!("Error: {}", err)
            }
        }
    } else {
        on_event(AgentEvent::ToolFinished {
            name: pending.tool_name.clone(),
            ok: false,
            preview: "Người dùng từ chối cấp quyền".to_string(),
        });
        "User denied permission to execute this tool. Do not retry the same action without asking; explain or suggest an alternative.".to_string()
    };

    paused.messages.push(ChatMessage::tool_result(
        pending.tool_call_id,
        pending.tool_name,
        tool_output,
    ));

    continue_agent_loop(
        config,
        paused.messages,
        paused.remaining_tool_calls,
        paused.step,
        settings,
        memory,
        &on_event,
    )
    .await
}

async fn continue_agent_loop<F>(
    config: LlmConfig,
    mut messages: Vec<ChatMessage>,
    mut pending_calls: Vec<ToolCall>,
    start_step: usize,
    settings: &AppSettings,
    memory: &Arc<Mutex<AgentMemory>>,
    on_event: &F,
) -> Result<AgentRunOutcome, String>
where
    F: Fn(AgentEvent) + Send + Sync,
{
    let tools = all_tool_definitions();
    let max_steps = settings.max_agent_steps.clamp(1, 16);

    let mut step = start_step;
    loop {
        // First process any remaining tool calls from a resumed turn.
        while !pending_calls.is_empty() {
            let call = pending_calls.remove(0);
            let args: Value = serde_json::from_str(&call.function.arguments)
                .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));

            if tool_safety(&call.function.name) == SafetyLevel::RequiresApproval {
                let approval = PendingApproval {
                    approval_id: format!("apr-{}-{}", now_unix(), call.id),
                    tool_call_id: call.id.clone(),
                    tool_name: call.function.name.clone(),
                    description: describe_tool_action(&call.function.name, &args),
                    arguments: args,
                };
                on_event(AgentEvent::ApprovalRequired {
                    approval: approval.clone(),
                });
                return Ok(AgentRunOutcome::NeedsApproval {
                    approval: approval.clone(),
                    state: PausedAgentRun {
                        messages,
                        remaining_tool_calls: pending_calls,
                        pending: approval,
                        step,
                    },
                });
            }

            on_event(AgentEvent::ToolStarted {
                name: call.function.name.clone(),
                summary: format!("{}({})", call.function.name, preview_text(&call.function.arguments)),
            });
            let result = match execute_tool(&call.function.name, &args, settings, memory).await {
                Ok(out) => {
                    on_event(AgentEvent::ToolFinished {
                        name: call.function.name.clone(),
                        ok: true,
                        preview: preview_text(&out),
                    });
                    out
                }
                Err(err) => {
                    on_event(AgentEvent::ToolFinished {
                        name: call.function.name.clone(),
                        ok: false,
                        preview: preview_text(&err),
                    });
                    format!("Error: {}", err)
                }
            };
            messages.push(ChatMessage::tool_result(call.id, call.function.name, result));
        }

        if step >= max_steps {
            let reply = "Mình đã đạt giới hạn số bước xử lý cho lượt này. Bạn có thể hỏi tiếp nếu muốn mình làm thêm nhé!".to_string();
            save_assistant_reply(memory, &reply);
            on_event(AgentEvent::AssistantMessage {
                content: reply.clone(),
            });
            return Ok(AgentRunOutcome::Completed { reply });
        }

        step += 1;
        on_event(AgentEvent::Thinking { step });

        let assistant_msg = chat_completion(&config, &messages, &tools).await?;
        messages.push(assistant_msg.clone());

        if let Some(calls) = assistant_msg.tool_calls.clone().filter(|c| !c.is_empty()) {
            pending_calls = calls;
            continue;
        }

        let reply = assistant_msg
            .content
            .unwrap_or_else(|| "(Không có phản hồi)".to_string());
        save_assistant_reply(memory, &reply);
        on_event(AgentEvent::AssistantMessage {
            content: reply.clone(),
        });
        return Ok(AgentRunOutcome::Completed { reply });
    }
}

fn save_assistant_reply(memory: &Arc<Mutex<AgentMemory>>, reply: &str) {
    let mut mem = memory.lock().unwrap();
    mem.push_history(ChatMessage::assistant(reply));
    let _ = mem.save();
}

fn preview_text(s: &str) -> String {
    let trimmed = s.trim().replace('\n', " ");
    if trimmed.chars().count() <= 100 {
        trimmed
    } else {
        let mut p: String = trimmed.chars().take(100).collect();
        p.push_str("...");
        p
    }
}
