use naku_core::{AppSettings, EmailSummary, fetch_emails, send_email};
use serde_json;
use tauri::State;
use std::ops::Deref;

#[tauri::command]
async fn get_emails(settings: State<'_, AppSettings>) -> Result<String, String> {
    let emails = fetch_emails(&settings).await?;
    Ok(serde_json::to_string(&emails).unwrap_or_default())
}

#[tauri::command]
async fn approve_email(
    app_state: tauri::State<'_, Vec<EmailSummary>>,
    settings: State<'_, AppSettings>,
    email_id: String,
) -> Result<String, String> {
    let email = app_state.deref().iter()
        .find(|e| e.id == email_id)
        .cloned();
    
    match email {
        Some(email) => {
            send_email(&settings, &email_id, &email.draft_reply).await
                .map(|_| "Email sent successfully".to_string())
        }
        None => Err("Email not found".to_string()),
    }
}

#[tauri::command]
async fn deny_email(email_id: String) -> Result<String, String> {
    Ok(format!("Email {} dismissed", email_id))
}

#[tauri::command]
fn get_settings() -> Result<String, String> {
    let settings = AppSettings::load()
        .map_err(|e| format!("Failed to load settings: {}", e))?;
    Ok(serde_json::to_string(&settings).unwrap_or_default())
}

#[tauri::command]
fn save_settings(settings: String) -> Result<(), String> {
    let app_settings: AppSettings = serde_json::from_str(&settings)
        .map_err(|e| format!("Failed to parse settings: {}", e))?;
    app_settings.save()
        .map_err(|e| format!("Failed to save settings: {}", e))?;
    Ok(())
}

#[tauri::command]
fn test_connection(settings: State<'_, AppSettings>) -> Result<String, String> {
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

fn main() {
    let settings = AppSettings::load().unwrap_or_default();
    
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(settings)
        .manage(Vec::<EmailSummary>::new())
        .invoke_handler(tauri::generate_handler![
            get_emails,
            approve_email,
            deny_email,
            get_settings,
            save_settings,
            test_connection,
            get_config_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running naku-pet");
}
