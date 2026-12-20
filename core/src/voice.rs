//! Pet voice: nói (TTS) đa nền tảng.
//! - macOS: `say` (fire-and-forget, giọng Linh vi_VN mặc định).
//! - Windows: PowerShell System.Speech (SAPI) — voice cài sẵn trong Win10/11;
//!   nếu voice chỉ định chưa cài thì fallback giọng mặc định (vẫn đọc được).
//! - Fallback khác: im lặng an toàn (return Err để caller log).

/// Loại bỏ ký tự xuống dòng + giới hạn độ dài để an toàn khi nhúng vào lệnh shell.
fn sanitize(text: &str) -> String {
    text.trim()
        .chars()
        .take(240)
        .filter(|c| !c.is_control())
        .collect()
}

/// Parse output của `say -v '?'`: mỗi dòng dạng "Name  locale  # comment".
/// Tên voice CÓ THỂ chứa khoảng trắng ("Bad News", "Eddy (English (US))") —
/// locale luôn là token cuối trước '#', nên name = toàn bộ token trừ token cuối.
#[cfg(target_os = "macos")]
fn parse_say_voices(text: &str) -> Vec<(String, String)> {
    let mut voices = Vec::new();
    for line in text.lines() {
        let before_comment = line.split('#').next().unwrap_or(line);
        let parts: Vec<&str> = before_comment.split_whitespace().collect();
        if parts.len() >= 2 {
            let name = parts[..parts.len() - 1].join(" ");
            let locale = parts[parts.len() - 1];
            voices.push((name.to_string(), locale.to_string()));
        }
    }
    voices
}

/// Voice name có tồn tại trên máy không (macOS: `say -v '?'`, so khớp
/// bỏ qua hoa/thường). Tên rỗng hoặc nền tảng khác -> true (Windows SAPI
/// đã tự fallback trong speak); không chạy được `say` -> không chặn phát tiếng.
pub fn voice_available(name: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let name = name.trim();
        if name.is_empty() {
            return true;
        }
        match std::process::Command::new("say").args(["-v", "?"]).output() {
            Ok(out) => parse_say_voices(&String::from_utf8_lossy(&out.stdout))
                .iter()
                .any(|(v, _)| v.eq_ignore_ascii_case(name)),
            Err(_) => true,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        true
    }
}

/// Mốc kết thúc guard chống echo (xem tts_guard_until).
static TTS_GUARD_UNTIL_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Mốc unix ms mà STT có thể bắt đầu nghe lại an toàn (không còn echo).
/// Ước lượng thời gian phát ~100ms/ký tự + 1.2s đuôi (reverb), tối đa 8s.
pub fn tts_guard_until() -> i64 {
    TTS_GUARD_UNTIL_MS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn speak(text: &str, voice: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let text = sanitize(text);
    #[cfg(target_os = "macos")]
    {
        // Voice không tồn tại (gõ sai, chưa cài) -> không im lặng: fallback
        // giọng mặc định của hệ thống để user vẫn nghe được pet nói.
        let v = voice.trim();
        let use_default = v.is_empty() || !voice_available(v);
        if !v.is_empty() && use_default {
            eprintln!("[naku] voice '{}' not found, falling back to system default", v);
        }
        let mut args: Vec<&str> = Vec::new();
        if !use_default {
            args.push("-v");
            args.push(v);
        }
        args.push(&text);
        std::process::Command::new("say")
            .args(&args)
            .spawn()
            .map_err(|e| format!("Failed to speak: {}", e))?;
        let est = (text.chars().count() as i64 * 100 + 1200).min(8000);
        TTS_GUARD_UNTIL_MS.store(now_ms() + est, std::sync::atomic::Ordering::Relaxed);
        // fire-and-forget: `say` tự phát trong background process
        return Ok(());
    }
    #[cfg(windows)]
    {
        // PowerShell: SelectVoice nếu voice đã cài, Speak. Chưa cài -> catch -> giọng mặc định.
        let voice_line = if voice.trim().is_empty() {
            String::new()
        } else {
            format!(
                "try {{ $s.SelectVoice('{}') }} catch {{ }}",
                voice.trim().replace('\'', "''")
            )
        };
        let script = format!(
            "Add-Type -AssemblyName System.Speech; \
             $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             {} $s.Speak('{}')",
            voice_line,
            text.replace('\'', "''")
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .spawn()
            .map_err(|e| format!("Failed to speak (powershell): {}", e))?;
        let est = (text.chars().count() as i64 * 100 + 1200).min(8000);
        TTS_GUARD_UNTIL_MS.store(now_ms() + est, std::sync::atomic::Ordering::Relaxed);
        // fire-and-forget: process PowerShell tự phát rồi thoát
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = voice;
        let _ = text;
        return Err("TTS chưa hỗ trợ nền tảng này".to_string());
    }
    #[allow(unreachable_code)]
    {
        Ok(())
    }
}

/// Liệt kê voice đã cài trên máy: (name, locale)
// allow(clippy::needless_return): các nhánh #[cfg] là statement trong thân hàm —
// xóa `return` sẽ khiến giá trị bị drop và rơi xuống cuối hàm (không compile
// trên nền tảng liên quan). Đây là false-positive với cfg-block.
#[allow(clippy::needless_return)]
pub fn list_voices() -> Result<Vec<(String, String)>, String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("say")
            .args(["-v", "?"])
            .output()
            .map_err(|e| format!("Failed to list voices: {}", e))?;
        let text = String::from_utf8_lossy(&out.stdout);
        // Dạng: "Linh              vi_VN    # Hello, my name is Linh."
        return Ok(parse_say_voices(&text));
    }
    #[cfg(windows)]
    {
        let script = "Add-Type -AssemblyName System.Speech; \
             (New-Object System.Speech.Synthesis.SpeechSynthesizer) \
             .GetInstalledVoices() | ForEach-Object { \
                 '{0} :: {1}' -f $_.VoiceInfo.Name, $_.VoiceInfo.Culture.Name }";
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .map_err(|e| format!("Failed to list voices: {}", e))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut voices = Vec::new();
        for line in text.lines() {
            // Dạng: "Microsoft An :: vi-VN" (dấu :: phân tách để thoát tên voice chứa khoảng trắng)
            if let Some((name, locale)) = line.split_once(" :: ") {
                voices.push((name.trim().to_string(), locale.trim().to_string()));
            }
        }
        return Ok(voices);
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        return Ok(vec![]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn test_parse_say_voices() {
        let text = "Linh              vi_VN    # Hello, my name is Linh.\n\
                    Albert             en_US    # Hello, my name is Albert.\n\
                    Bad News           en_US    # Hello, my name is Bad News.\n\
                    Eddy (English (US)) en_US   # Hello, my name is Eddy.\n";
        let voices = parse_say_voices(text);
        assert_eq!(voices.len(), 4);
        assert_eq!(voices[0], ("Linh".to_string(), "vi_VN".to_string()));
        assert_eq!(voices[1], ("Albert".to_string(), "en_US".to_string()));
        // Tên voice nhiều từ phải giữ toàn bộ token trừ token cuối (locale) làm name
        assert_eq!(voices[2], ("Bad News".to_string(), "en_US".to_string()));
        assert_eq!(voices[3], ("Eddy (English (US))".to_string(), "en_US".to_string()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_voice_available() {
        assert!(!voice_available("FakeVoice12345"));
        if let Some((first, _)) = list_voices().unwrap().first() {
            assert!(voice_available(first)); // voice thật đầu tiên trên máy phải được nhận
        }
    }

    // Hồi quy: list_voices refactor qua parse_say_voices (task 10) và clippy
    // --fix có thể phá nhánh cfg của list_voices — test này bắt nếu sai.
    #[cfg(target_os = "macos")]
    #[test]
    fn test_list_voices_nonempty() {
        let voices = list_voices().unwrap();
        assert!(!voices.is_empty(), "say -v '?' phải trả về ít nhất 1 voice");
    }
}
