mod stt;

use naku_core::agent::{resume_agent_turn, run_agent_turn, AgentEvent, AgentRunOutcome, PausedAgentRun, PendingApproval};
use naku_core::llm::ChatMessage;
use naku_core::memory::{now_unix, AgentMemory};
use naku_core::{apply_dismissed, fetch_raw_emails, filter_emails, mark_email_read, merge_summaries, summarize_emails, validate_draft, AppSettings, EmailSummary, send_email, speak};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

type SettingsState = Mutex<AppSettings>;
type EmailsState = Mutex<Vec<EmailSummary>>;
type VoiceState = Mutex<stt::VoiceEngine>;
type EmailCountState = Mutex<usize>;
type DismissedState = Mutex<Vec<String>>;
type SummaryCacheState = Mutex<HashMap<String, EmailSummary>>;
type MemoryState = Arc<Mutex<AgentMemory>>;
type PausedRunState = Mutex<Option<PausedAgentRun>>;

/// Chỉ nói khi số lượng email TĂNG so với lần poll trước và TTS đang bật.
fn should_announce(prev: usize, current: usize, tts_enabled: bool) -> bool {
    tts_enabled && current > prev
}

#[tauri::command]
async fn get_emails(
    settings: State<'_, SettingsState>,
    emails_state: State<'_, EmailsState>,
    count_state: State<'_, EmailCountState>,
    dismissed: State<'_, DismissedState>,
    summary_cache: State<'_, SummaryCacheState>,
) -> Result<String, String> {
    // Clone settings so we don't hold the lock across an await point.
    let settings = settings.lock().unwrap().clone();
    let dismissed = dismissed.lock().unwrap().clone();

    // Fetch raw (no AI) and respect toggles + dismissals BEFORE any AI spend.
    let raw = fetch_raw_emails(&settings).await?;
    let shown = apply_dismissed(filter_emails(raw, &settings), &dismissed);

    // Cache: reuse summaries by id; only call AI for ids we haven't seen.
    let cache_snapshot = summary_cache.lock().unwrap().clone();
    let mut need_ai: Vec<EmailSummary> = Vec::new();
    for e in &shown {
        if !cache_snapshot.contains_key(&e.id) {
            need_ai.push(e.clone());
        }
    }
    let fresh = if !settings.openrouter_key.is_empty() && !need_ai.is_empty() {
        summarize_emails(&need_ai, &settings).await?
    } else {
        Vec::new()
    };
    {
        let mut cache = summary_cache.lock().unwrap();
        for s in &fresh {
            cache.insert(s.id.clone(), s.clone());
        }
        let ids: std::collections::HashSet<String> = shown.iter().map(|e| e.id.clone()).collect();
        cache.retain(|id, _| ids.contains(id)); // prune: only keep currently shown ids
    }
    let emails = merge_summaries(&shown, &cache_snapshot, &fresh);

    // Nói khi có email MỚI (số lượng tăng so với lần poll trước).
    // count_state LUÔN sync sau mỗi lần get, độc lập với việc có nói hay
    // không — trước đây prev kẹt lại khi TTS tắt hoặc khi số lượng giảm.
    let prev = *count_state.lock().unwrap();
    if should_announce(prev, emails.len(), settings.tts_enabled) {
        let from_fb = emails.iter().any(|e| e.sender.to_lowercase().contains("facebook"));
        let from_tt = emails.iter().any(|e| e.sender.to_lowercase().contains("tiktok"));
        let line = match (from_fb, from_tt) {
            (true, false) => format!("Có {} email mới, có thông báo từ Facebook!", emails.len()),
            (false, true) => format!("Có {} email mới, có thông báo từ TikTok!", emails.len()),
            (true, true) => format!("Có {} email mới từ Facebook và TikTok!", emails.len()),
            _ => format!("Có {} email mới nha!", emails.len()),
        };
        let _ = speak(&line, &settings.tts_voice);
    }
    *count_state.lock().unwrap() = emails.len();

    // Remember what we showed the user so approve_email can find the drafts.
    let mut latest = emails_state.lock().unwrap();
    *latest = emails.clone();
    drop(latest);

    Ok(serde_json::to_string(&emails).unwrap_or_default())
}

#[tauri::command]
async fn approve_email(
    app_state: State<'_, EmailsState>,
    settings: State<'_, SettingsState>,
    email_id: String,
) -> Result<String, String> {
    let email = app_state.lock().unwrap()
        .iter()
        .find(|e| e.id == email_id)
        .cloned();

    match email {
        Some(email) => {
            validate_draft(&email.draft_reply)?;
            let settings = settings.lock().unwrap().clone();
            send_email(&settings, &email_id, &email.draft_reply).await
                .map(|_| "Email sent successfully".to_string())
        }
        None => Err("Email not found. Open the pet panel first, then approve.".to_string()),
    }
}

#[tauri::command]
async fn deny_email(
    app_state: State<'_, EmailsState>,
    dismissed: State<'_, DismissedState>,
    settings: State<'_, SettingsState>,
    email_id: String,
) -> Result<String, String> {
    // Drop the draft from state so the pet stops offering this email.
    app_state.lock().unwrap().retain(|e| e.id != email_id);
    // Remember the dismissal for this session even if the Gmail call below fails.
    dismissed.lock().unwrap().push(email_id.clone());
    // Best effort: also mark it read on Gmail so it stays gone across restarts.
    let settings = settings.lock().unwrap().clone();
    if let Err(e) = mark_email_read(&settings, &email_id).await {
        eprintln!("[naku] mark-as-read after dismiss failed: {e}");
    }
    Ok(format!("Email {} dismissed", email_id))
}

#[tauri::command]
fn get_settings() -> Result<String, String> {
    let settings = AppSettings::load()
        .map_err(|e| format!("Failed to load settings: {}", e))?;
    Ok(serde_json::to_string(&settings).unwrap_or_default())
}

#[tauri::command]
fn save_settings(settings: String, state: State<'_, SettingsState>) -> Result<(), String> {
    let app_settings: AppSettings = serde_json::from_str(&settings)
        .map_err(|e| format!("Failed to parse settings: {}", e))?;
    app_settings.save()
        .map_err(|e| format!("Failed to save settings: {}", e))?;
    // Apply immediately - the old code kept using startup settings until restart.
    *state.lock().unwrap() = app_settings;
    Ok(())
}

#[tauri::command]
fn test_connection(settings: State<'_, SettingsState>) -> Result<String, String> {
    let settings = settings.lock().unwrap();
    let mut results = Vec::new();

    if !settings.openrouter_key.is_empty() {
        results.push(settings.test_openrouter()?);
    }

    if !settings.gmail_client_id.is_empty() {
        results.push(settings.test_gmail()?);
    }

    if results.is_empty() {
        Ok("No APIs configured to test".to_string())
    } else {
        Ok(results.join("\n"))
    }
}

// ===== Voice commands =====

#[tauri::command]
async fn set_listening(
    enabled: bool,
    voice: State<'_, VoiceState>,
    app: AppHandle,
) -> Result<String, String> {
    if enabled {
        if !voice.lock().unwrap().is_alive() {
            return Err("Audio thread không chạy — hãy khởi động lại app".to_string());
        }
        // Model chưa có -> tải lần đầu (~31 MB) rồi mới bật nghe
        if !stt::model_ready() {
            voice.lock().unwrap().stop();
            stt::download_model(&app).await.map_err(|e| format!("Tải model thất bại: {}", e))?;
        }
        if !voice.lock().unwrap().start() {
            // Thread có thể vừa chết sau khi check alive: reset UI + báo lỗi rõ ràng.
            if let Some(win) = app.get_webview_window("pet") {
                let _ = win.emit("listening-mode", false);
            }
            return Err(
                "Không bật được chế độ nghe (micro không tồn tại hoặc audio thread đã chết)"
                    .to_string(),
            );
        }
        Ok("Đang nghe - nói \"Naku\" để gọi pet".to_string())
    } else {
        voice.lock().unwrap().stop();
        Ok("Đã tắt chế độ nghe".to_string())
    }
}

#[tauri::command]
fn speak_line(settings: State<'_, SettingsState>, text: String, voice: Option<String>) -> Result<(), String> {
    let s = settings.lock().unwrap();
    if s.tts_enabled {
        let v = voice.unwrap_or_else(|| s.tts_voice.clone());
        speak(&text, &v)?;
    }
    Ok(())
}

/// Show (or focus) the settings window. It is defined in tauri.conf.json as a
/// hidden window created at startup, so this cannot fail from window creation.
/// Falls back to creating it at runtime (e.g. if the user closed it).
#[tauri::command]
fn open_settings(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        eprintln!("[naku] open_settings: showing existing settings window");
        win.show().map_err(|e| {
            let msg = format!("Failed to show settings window: {}", e);
            eprintln!("[naku] {}", msg);
            msg
        })?;
        win.set_focus().map_err(|e| {
            let msg = format!("Failed to focus settings window: {}", e);
            eprintln!("[naku] {}", msg);
            msg
        })?;
        return Ok(());
    }
    eprintln!("[naku] open_settings: window not found, creating at runtime");
    let win = WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Naku Settings")
        .inner_size(540.0, 720.0)
        .resizable(true)
        .build()
        .map_err(|e| {
            let msg = format!("Failed to create settings window: {}", e);
            eprintln!("[naku] {}", msg);
            msg
        })?;
    win.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

// ===== AI Agent commands =====

#[tauri::command]
fn open_agent_chat(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("chat") {
        win.show().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
        return Ok(());
    }
    let win = WebviewWindowBuilder::new(&app, "chat", WebviewUrl::App("chat.html".into()))
        .title("Naku Agent")
        .inner_size(440.0, 620.0)
        .resizable(true)
        .build()
        .map_err(|e| format!("Failed to create chat window: {}", e))?;
    win.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(serde::Serialize)]
struct AgentTurnResult {
    status: String,
    reply: Option<String>,
    approval: Option<PendingApproval>,
}

fn handle_agent_outcome(
    outcome: AgentRunOutcome,
    paused_state: &State<'_, PausedRunState>,
    settings: &AppSettings,
    app: &AppHandle,
) -> AgentTurnResult {
    match outcome {
        AgentRunOutcome::Completed { reply } => {
            if settings.tts_enabled && !reply.trim().is_empty() {
                let short: String = reply.chars().take(180).collect();
                let _ = speak(&short, &settings.tts_voice);
            }
            if let Some(win) = app.get_webview_window("pet") {
                let preview: String = reply.chars().take(120).collect();
                let _ = win.emit("pet-said", preview);
            }
            AgentTurnResult {
                status: "completed".to_string(),
                reply: Some(reply),
                approval: None,
            }
        }
        AgentRunOutcome::NeedsApproval { approval, state } => {
            *paused_state.lock().unwrap() = Some(state);
            AgentTurnResult {
                status: "needs_approval".to_string(),
                reply: None,
                approval: Some(approval),
            }
        }
    }
}

#[tauri::command]
async fn agent_send_message(
    message: String,
    settings: State<'_, SettingsState>,
    memory: State<'_, MemoryState>,
    paused_state: State<'_, PausedRunState>,
    app: AppHandle,
) -> Result<AgentTurnResult, String> {
    let message = message.trim().to_string();
    if message.is_empty() {
        return Err("Tin nhắn trống".to_string());
    }
    // Clear any stale paused run when starting a new prompt.
    *paused_state.lock().unwrap() = None;

    let settings_snapshot = settings.lock().unwrap().clone();
    let mem_arc = memory.inner().clone();
    let app_clone = app.clone();

    let res = run_agent_turn(&message, &settings_snapshot, &mem_arc, move |ev| {
        let _ = app_clone.emit("agent-event", &ev);
    })
    .await;

    match res {
        Ok(outcome) => Ok(handle_agent_outcome(outcome, &paused_state, &settings_snapshot, &app)),
        Err(err) => {
            let _ = app.emit("agent-event", AgentEvent::Error { message: err.clone() });
            Err(err)
        }
    }
}

#[tauri::command]
async fn agent_resolve_approval(
    approved: bool,
    settings: State<'_, SettingsState>,
    memory: State<'_, MemoryState>,
    paused_state: State<'_, PausedRunState>,
    app: AppHandle,
) -> Result<AgentTurnResult, String> {
    let paused = paused_state
        .lock()
        .unwrap()
        .take()
        .ok_or_else(|| "Không có yêu cầu nào đang chờ xác nhận".to_string())?;

    let settings_snapshot = settings.lock().unwrap().clone();
    let mem_arc = memory.inner().clone();
    let app_clone = app.clone();

    let res = resume_agent_turn(paused, approved, &settings_snapshot, &mem_arc, move |ev| {
        let _ = app_clone.emit("agent-event", &ev);
    })
    .await;

    match res {
        Ok(outcome) => Ok(handle_agent_outcome(outcome, &paused_state, &settings_snapshot, &app)),
        Err(err) => {
            let _ = app.emit("agent-event", AgentEvent::Error { message: err.clone() });
            Err(err)
        }
    }
}

#[derive(serde::Serialize)]
struct AgentHistoryPayload {
    messages: Vec<ChatMessage>,
    pending_approval: Option<PendingApproval>,
}

#[tauri::command]
fn agent_get_history(
    memory: State<'_, MemoryState>,
    paused_state: State<'_, PausedRunState>,
) -> AgentHistoryPayload {
    let mem = memory.lock().unwrap();
    let pending = paused_state
        .lock()
        .unwrap()
        .as_ref()
        .map(|p| p.pending.clone());
    AgentHistoryPayload {
        messages: mem.history.clone(),
        pending_approval: pending,
    }
}

#[tauri::command]
fn agent_clear_history(
    memory: State<'_, MemoryState>,
    paused_state: State<'_, PausedRunState>,
) -> Result<(), String> {
    *paused_state.lock().unwrap() = None;
    let mut mem = memory.lock().unwrap();
    mem.clear_history();
    mem.save()
}

fn main() {
    let settings = AppSettings::load().unwrap_or_default();
    let memory = Arc::new(Mutex::new(AgentMemory::load()));

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(Mutex::new(settings))
        .manage(Mutex::new(Vec::<EmailSummary>::new()))
        .manage(Mutex::new(0usize)) // EMAIL_COUNT
        .manage(Mutex::new(Vec::<String>::new())) // DISMISSED
        .manage(Mutex::new(HashMap::<String, EmailSummary>::new())) // SUMMARY_CACHE
        .manage(memory.clone())
        .manage(Mutex::new(None::<PausedAgentRun>))
        .invoke_handler(tauri::generate_handler![
            get_emails,
            approve_email,
            deny_email,
            get_settings,
            save_settings,
            test_connection,
            open_settings,
            set_listening,
            speak_line,
            open_agent_chat,
            agent_send_message,
            agent_resolve_approval,
            agent_get_history,
            agent_clear_history
        ])
        .setup(move |app| {
            // Khởi động audio worker (thread riêng sở hữu cpal stream)
            let engine = stt::spawn_worker(app.handle().clone());
            app.manage(Mutex::new(engine));

            // Background loop: kiểm tra nhắc việc (reminders) mỗi 15 giây
            let app_handle = app.handle().clone();
            let mem_bg = memory.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    let due = {
                        let mut m = mem_bg.lock().unwrap();
                        let items = m.pop_due_reminders(now_unix());
                        if !items.is_empty() {
                            let _ = m.save();
                        }
                        items
                    };
                    for r in due {
                        let msg = format!("⏰ Nhắc việc: {}", r.message);
                        let _ = app_handle.emit("reminder-fired", &msg);
                        if let Some(win) = app_handle.get_webview_window("pet") {
                            let _ = win.emit("pet-said", &msg);
                        }
                        if let Some(s) = app_handle.try_state::<SettingsState>() {
                            let cfg = s.lock().unwrap().clone();
                            if cfg.tts_enabled {
                                let _ = speak(&format!("Nhắc bạn: {}", r.message), &cfg.tts_voice);
                            }
                        }
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running naku-pet");
}

#[cfg(test)]
mod tests {
    use super::should_announce;

    #[test]
    fn test_should_announce() {
        assert!(should_announce(0, 2, true));
        assert!(!should_announce(3, 2, true));  // số lượng giảm: không nói
        assert!(!should_announce(0, 2, false)); // TTS tắt: không nói
        assert!(!should_announce(2, 2, true));  // không tăng: không nói
    }
}
