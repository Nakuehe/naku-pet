//! Pet voice: nói (TTS) trên macOS dùng `say`.
//! Windows/fallback: im lặng an toàn (log qua return Err).

pub fn speak(text: &str, voice: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let text = text.trim().chars().take(240).collect::<String>();
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("say")
            .args(["-v", voice, &text])
            .spawn()
            .map_err(|e| format!("Failed to speak: {}", e))?;
        // fire-and-forget: `say` tự phát trong background process
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = voice;
        return Err("TTS chưa hỗ trợ nền tảng này".to_string());
    }
    Ok(())
}

/// Liệt kê voice đã cài trên máy: (name, locale)
pub fn list_voices() -> Result<Vec<(String, String)>, String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("say")
            .args(["-v", "?"])
            .output()
            .map_err(|e| format!("Failed to list voices: {}", e))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut voices = Vec::new();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            if let (Some(name), Some(locale)) = (parts.next(), parts.next()) {
                voices.push((name.to_string(), locale.to_string()));
            }
        }
        Ok(voices)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(vec![])
    }
}
