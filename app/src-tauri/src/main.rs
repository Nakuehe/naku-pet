use naku_core::{filter_emails, AppSettings, EmailSummary, fetch_emails, send_email};
use serde_json;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

type SettingsState = Mutex<AppSettings>;
type EmailsState = Mutex<Vec<EmailSummary>>;

#[tauri::command]
async fn get_emails(settings: State<'_, SettingsState>, emails_state: State<'_, EmailsState>) -> Result<String, String> {
    // Clone settings so we don't hold the lock across an await point.
    let settings = settings.lock().unwrap().clone();

    // Respect the notification-source toggles (facebook/tiktok arrive by email).
    let emails = filter_emails(fetch_emails(&settings).await?, &settings);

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
    email_id: String,
) -> Result<String, String> {
    // Drop the draft from state so the pet stops offering this email.
    app_state.lock().unwrap().retain(|e| e.id != email_id);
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

#[tauri::command]
fn get_config_status() -> Result<String, String> {
    let settings = AppSettings::load().unwrap_or_default();
    let has_api = !settings.openrouter_key.is_empty();
    let has_gmail = !settings.gmail_client_id.is_empty();
    Ok(format!("{{\"has_api\": {}, \"has_gmail\": {}}}", has_api, has_gmail))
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

fn main() {
    let settings = AppSettings::load().unwrap_or_default();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(Mutex::new(settings))
        .manage(Mutex::new(Vec::<EmailSummary>::new()))
        .invoke_handler(tauri::generate_handler![
            get_emails,
            approve_email,
            deny_email,
            get_settings,
            save_settings,
            test_connection,
            get_config_status,
            open_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running naku-pet");
}
