//! Pet nghe lệnh voice: whisper.cpp local + cpal (micro), tiếng Việt.
//!
//! Thread "naku-audio" sở hữu cpal::Stream (CoreAudio yêu cầu tạo/drop
//! stream trên cùng thread) và chạy transcribe định kỳ 1.5s/lượt.
//! Tauri commands gửi Start/Stop qua mpsc channel.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const SAMPLE_RATE: u32 = 16_000;
/// Từ khóa đánh thức - chấp nhận nhiều biến thể whisper trả về.
const WAKE_WORDS: [&str; 8] = [
    "naku", "na ku", "na cu", "naco", "nako", "na co", "nak", "meo naku",
];

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn strip_wake_words(text: &str) -> String {
    let mut s = text.to_lowercase();
    for w in WAKE_WORDS {
        s = s.replace(w, "");
    }
    s.trim().to_string()
}

/// Keep only the last `keep` samples — buffer audio không được phình vô hạn
/// khi bật chế độ nghe (~64KB/giờ nếu không cắt).
fn trim_keep_tail(buf: &mut Vec<f32>, keep: usize) {
    if buf.len() > keep {
        buf.drain(..buf.len() - keep);
    }
}

pub fn model_path() -> PathBuf {
    let dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("naku-pet")
        .join("models");
    std::fs::create_dir_all(&dir).ok();
    dir.join("ggml-tiny-q5_1.bin")
}

pub fn model_ready() -> bool {
    let p = model_path();
    p.exists() && std::fs::metadata(&p).map(|m| m.len() > 1_000_000).unwrap_or(false)
}

/// Tải model whisper tiny multilingual (quantized, ~31 MB).
pub async fn download_model(app: &AppHandle) -> Result<(), String> {
    if model_ready() {
        return Ok(());
    }
    let url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny-q5_1.bin";
    eprintln!("[naku] downloading STT model...");
    let resp = reqwest::get(url)
        .await
        .map_err(|e| format!("Model download failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Model download HTTP: {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    let bytes = resp.bytes().await
        .map_err(|e| format!("Model download failed: {}", e))?;

    let tmp = model_path().with_extension("part");
    use std::io::Write;
    let mut file = std::fs::File::create(&tmp)
        .map_err(|e| format!("Cannot create model file: {}", e))?;
    for (i, chunk) in bytes.chunks(1_048_576).enumerate() {
        file.write_all(chunk).map_err(|e| format!("Write failed: {}", e))?;
        let written = ((i + 1) * 1_048_576) as u64;
        if total > 0 && written % (16 * 1_048_576) < 1_048_576 {
            let _ = app.emit("stt-download", (written.min(total), total));
        }
    }
    drop(file);
    std::fs::rename(&tmp, model_path())
        .map_err(|e| format!("Rename failed: {}", e))?;
    let _ = app.emit("stt-download", (total, total));
    eprintln!("[naku] STT model ready");
    Ok(())
}

static CTX: OnceLock<whisper_rs::WhisperContext> = OnceLock::new();

fn ensure_ctx() -> Result<&'static whisper_rs::WhisperContext, String> {
    if CTX.get().is_none() {
        let path = model_path();
        let params = whisper_rs::WhisperContextParameters::default();
        let ctx = whisper_rs::WhisperContext::new_with_params(
            path.to_string_lossy().as_ref(),
            params,
        )
        .map_err(|e| format!("Model load failed: {}", e))?;
        let _ = CTX.set(ctx);
    }
    Ok(CTX.get().unwrap())
}

fn transcribe(samples: &[f32]) -> Result<String, String> {
    let t0 = Instant::now();
    let ctx = ensure_ctx()?;
    let mut state = ctx.create_state()
        .map_err(|e| format!("Whisper state failed: {}", e))?;
    let mut params = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("vi"));
    params.set_no_context(true);
    params.set_suppress_blank(true);
    params.set_print_progress(false);
    params.set_print_special(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    state.full(params, samples)
        .map_err(|e| format!("Transcribe failed: {}", e))?;
    let mut text = String::new();
    for seg in 0..state.full_n_segments().map_err(|e| e.to_string())? {
        if let Ok(s) = state.full_get_segment_text(seg) {
            text.push_str(&s);
            text.push(' ');
        }
    }
    let text = text.trim().to_lowercase();
    eprintln!("[naku] STT {:?} -> {:?}", t0.elapsed(), text);
    Ok(text)
}

enum Msg {
    Start,
    Stop,
}

pub struct VoiceEngine {
    tx: Mutex<Sender<Msg>>,
    alive: Arc<AtomicBool>,
}

impl VoiceEngine {
    fn send(&self, msg: Msg) -> bool {
        self.tx.lock().unwrap().send(msg).is_ok()
    }
    pub fn start(&self) -> bool { self.send(Msg::Start) }
    pub fn stop(&self) -> bool { self.send(Msg::Stop) }
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }
}

/// Set `alive=false` trên MỌI đường thoát của audio thread (no-mic return,
/// Disconnected break, hết loop) — Drop chạy khi closure của thread kết thúc.
struct AliveGuard(Arc<AtomicBool>);
impl Drop for AliveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn pet_reply(app: &AppHandle, text: &str) {
    let s = naku_core::AppSettings::load().unwrap_or_default();
    if s.tts_enabled {
        if let Err(e) = naku_core::voice::speak(text, &s.tts_voice) {
            eprintln!("[naku] TTS: {e}");
        }
    }
    if let Some(win) = app.get_webview_window("pet") {
        let _ = win.emit("pet-said", text.to_string());
    }
}

enum Command {
    ShowPanel,
    Stop,
    Web { url: String, label: String },
}

/// Bảng site phổ biến: (keywords, url, tên để pet nói)
const SITES: &[(&[&str], &str, &str)] = &[
    (&["facebook", "face"], "https://www.facebook.com/", "Facebook"),
    (&["tiktok", "ti toan"], "https://www.tiktok.com/", "TikTok"),
    (&["youtube"], "https://www.youtube.com/", "YouTube"),
    (&["google"], "https://www.google.com/", "Google"),
    (&["gmail"], "https://mail.google.com/", "Gmail"),
    (&["zalo"], "https://chat.zalo.me/", "Zalo"),
    (&["messenger"], "https://www.messenger.com/", "Messenger"),
    (&["instagram"], "https://www.instagram.com/", "Instagram"),
    (&["github"], "https://github.com/", "GitHub"),
    (&["shopee"], "https://shopee.vn/", "Shopee"),
    (&["lazada"], "https://www.lazada.vn/", "Lazada"),
    (&["discord"], "https://discord.com/app", "Discord"),
    (&["spotify"], "https://open.spotify.com/", "Spotify"),
    (&["netflix"], "https://www.netflix.com/", "Netflix"),
    (&["tinder"], "https://tinder.com/", "Tinder"),
];

/// Mở trang web bất kỳ: "mở X" hoặc "tìm X trên google".
/// Không biết X -> tìm Google (kết quả sẽ chứa site cần mở).
fn parse_web(text: &str) -> Option<Command> {
    // "tìm ... trên google" / "search ..."
    if text.contains("google") || text.contains("search") || text.contains("tìm") {
        let q = extract_search_query(text);
        if !q.is_empty() {
            let u = format!("https://www.google.com/search?q={}", percent_encode(&q));
            return Some(Command::Web { url: u, label: format!("Google: {}", q) });
        }
    }

    // "mở <tên web>"
    let idx = text.find("mở").or_else(|| text.find("mo "))?;
    let tail = text[idx..].trim_start_matches("mở").trim();
    let tail = tail.replace("cho tôi", "")
        .replace("cho minh", "")
        .trim()
        .to_string();
    if tail.is_empty() {
        return None;
    }

    for (keys, url, label) in SITES {
        if keys.iter().any(|k| tail.contains(k)) {
            return Some(Command::Web { url: url.to_string(), label: label.to_string() });
        }
    }

    // Không trong bảng -> Google search theo tên (percent-encode)
    let q = tail.chars().take(80).collect::<String>();
    let u = format!("https://www.google.com/search?q={}", percent_encode(&q));
    Some(Command::Web { url: u, label: format!("Google: {}", q) })
}

fn extract_search_query(text: &str) -> String {
    let t = text.replace("cho tôi", "").replace("search", "").trim().to_string();
    // Bỏ cụm "trên google"/"on google"/"google" ở đuôi
    let cut_positions = ["trên google", "tren google", "on google", "google"];
    let mut q = t.clone();
    for c in cut_positions {
        if let Some(i) = q.find(c) {
            q = q[..i].trim_end().to_string();
        }
    }
    // Bỏ "tìm"/"tim" ở đầu
    q = q.trim_start_matches("tìm").trim_start_matches("tim").trim().to_string();
    q.chars()
        .filter(|ch| !ch.is_whitespace() || ch.is_whitespace())
        .collect::<String>()
        .trim()
        .chars()
        .take(60)
        .collect()
}

/// Percent-encode UTF-8 đơn giản (an toàn cho URL query)
fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn parse_command(text: &str) -> Option<Command> {
    if text.contains("dừng") || text.contains("ngừng") || text.contains("dung nghe")
        || text.contains("dừng nghe") || text.contains("stop")
    {
        return Some(Command::Stop);
    }
    if text.contains("email") || text.contains("em ail") || text.contains("mail")
        || text.contains("thông") || text.contains("thong")
    {
        return Some(Command::ShowPanel);
    }
    parse_web(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_percent_encode() {
        assert_eq!(percent_encode("a b"), "a+b");
        assert_eq!(percent_encode("naku.pet~ok"), "naku.pet~ok");
        // "è" = C3 A8
        assert_eq!(percent_encode("èx"), "%C3%A8x");
    }

    #[test]
    fn test_parse_web_known_site() {
        if let Some(Command::Web { url, label }) = parse_web("naku mở youtube cho tôi") {
            assert!(url.contains("youtube.com"));
            assert_eq!(label, "YouTube");
        } else {
            panic!("expect web command");
        }
    }

    #[test]
    fn test_parse_web_unknown_goes_google() {
        if let Some(Command::Web { url, .. }) = parse_web("mở nhà hàng pizza 4licks") {
            assert!(url.starts_with("https://www.google.com/search?q="));
        } else {
            panic!("expect google fallback");
        }
    }

    #[test]
    fn test_parse_stop_keyword() {
        assert!(matches!(parse_command("naku dừng nghe đi"), Some(Command::Stop)));
        assert!(matches!(parse_command("naku mở email nha"), Some(Command::ShowPanel)));
        assert!(parse_command("xin chào buổi sáng an lành đi nha").is_none());
    }

    #[test]
    fn test_trim_keep_tail() {
        let mut v: Vec<f32> = (0..10).map(|i| i as f32).collect();
        trim_keep_tail(&mut v, 4);
        assert_eq!(v, vec![6.0, 7.0, 8.0, 9.0]);
        let mut v2: Vec<f32> = (0..3).map(|i| i as f32).collect();
        trim_keep_tail(&mut v2, 4);
        assert_eq!(v2, vec![0.0, 1.0, 2.0]);
        let mut v3: Vec<f32> = (0..4).map(|i| i as f32).collect();
        trim_keep_tail(&mut v3, 4);
        assert_eq!(v3, vec![0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn test_voice_engine_start_fails_when_worker_gone() {
        use std::sync::mpsc::channel;
        let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
        drop(rx); // worker biến mất
        let engine = VoiceEngine {
            tx: Mutex::new(tx),
            alive: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        };
        assert!(!engine.start());
        assert!(!engine.stop());
    }
}

/// Mở URL đa nền tảng: macOS `open`, Windows `start`, Linux `xdg-open`
fn open_url(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn().map(|_| ())
    }
    #[cfg(windows)]
    {
        // `start` cần một window title rỗng [] đứng trước URL khi URL là chuỗi trích dẫn
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn().map(|_| ())
    }
}

fn execute_command(app: &AppHandle, tx: &Sender<Msg>, cmd: Command) {
    match cmd {
        Command::ShowPanel => {
            if let Some(win) = app.get_webview_window("pet") {
                let _ = win.emit("pet-command", "show_panel");
            }
            pet_reply(app, "Dạ, em mở thông báo đây.");
        }
        Command::Web { url, label } => {
            match open_url(&url) {
                Ok(_) => pet_reply(app, &format!("Dạ, em mở {} đây.", label)),
                Err(e) => {
                    eprintln!("[naku] open url failed: {e}");
                    pet_reply(app, "Dạ, em không mở được trang đó.");
                }
            }
        }
        Command::Stop => {
            pet_reply(app, "Dạ, em dừng nghe ở đây nha.");
            let _ = tx.send(Msg::Stop);
        }
    }
}

/// Khởi audio thread lúc setup. Trả engine cho state.
pub fn spawn_worker(app: AppHandle) -> VoiceEngine {
    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
    // State machine riêng của thread (đọc trong loop, ghi ở Start/Stop).
    let listening2 = Arc::new(Mutex::new(false));
    let last_transcript: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let last2 = last_transcript.clone();
    let alive = Arc::new(AtomicBool::new(true));
    let alive2 = alive.clone();

    std::thread::Builder::new()
        .name("naku-audio".into())
        .spawn({
            // Clone cho audio thread; bản gốc giữ lại cho VoiceEngine
            let tx = tx.clone();
            move || {
                let _guard = AliveGuard(alive2);
                use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

                let host = cpal::default_host();
                let device = match host.default_input_device() {
                    Some(d) => d,
                    None => {
                        eprintln!("[naku] no microphone (default_input_device) found");
                        return;
                    }
                };

                // Bộ đếm decimate: khi stream 16k trực tiếp -> step = 1;
                // khi fallback dùng default-rate -> step = rate/16000.
                let step1: Arc<AtomicUsize> = Arc::new(AtomicUsize::new(0));
                let step_holder = step1.clone();

                let buffer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
                let counter: Arc<AtomicUsize> = Arc::new(AtomicUsize::new(0));

                let make_stream = || -> Result<cpal::Stream, String> {
                    let want16k = cpal::StreamConfig {
                        channels: 1,
                        sample_rate: cpal::SampleRate(SAMPLE_RATE),
                        buffer_size: cpal::BufferSize::Default,
                    };
                    step_holder.store(1, Ordering::Relaxed);
                    counter.store(0, Ordering::Relaxed);
                    let buf = buffer.clone();
                    let cnt = counter.clone();
                    let stp = step_holder.clone();
                    let data_cb = move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        let st = stp.load(Ordering::Relaxed);
                        if st <= 1 {
                            buf.lock().unwrap().extend_from_slice(data);
                            return;
                        }
                        let mut b = buf.lock().unwrap();
                        let mut c = cnt.load(Ordering::Relaxed);
                        for &s in data {
                            c += 1;
                            if c >= st {
                                c = 0;
                                b.push(s);
                            }
                        }
                        cnt.store(c, Ordering::Relaxed);
                    };
                    let w2 = want16k.clone();
                    match device.build_input_stream(&w2, data_cb, |err| {
                        eprintln!("[naku] capture error: {err}");
                    }, None) {
                        Ok(s) => {
                            eprintln!("[naku] capture @16000Hz OK");
                            return Ok(s);
                        }
                        Err(e) => {
                            eprintln!("[naku] 16kHz build failed ({e}), fallback default-rate");
                        }
                    }
                    // Fallback: default config + decimate
                    let cfg = device.default_input_config()
                        .map_err(|e| format!("No input config: {}", e))?;
                    let st = (cfg.sample_rate().0 / SAMPLE_RATE).max(1) as usize;
                    step_holder.store(st, Ordering::Relaxed);
                    counter.store(0, Ordering::Relaxed);
                    let buf = buffer.clone();
                    let cnt = counter.clone();
                    let stp = step_holder.clone();
                    let data_cb = move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        let stv = stp.load(Ordering::Relaxed);
                        let mut b = buf.lock().unwrap();
                        let mut c = cnt.load(Ordering::Relaxed);
                        for &s in data {
                            c += 1;
                            if c >= stv {
                                c = 0;
                                b.push(s);
                            }
                        }
                        cnt.store(c, Ordering::Relaxed);
                    };
                    device
                        .build_input_stream(&cfg.clone().into(), data_cb, |err| {
                            eprintln!("[naku] capture error: {err}");
                        }, None)
                        .map_err(|e| format!("Stream build failed: {e}"))
                };

                let mut stream: Option<cpal::Stream> = None;
                let mut woke_at: Option<Instant> = None;
                let window_secs = 4usize;

                loop {
                    match rx.try_recv() {
                        Ok(Msg::Start) => {
                            if stream.is_none() {
                                match make_stream() {
                                    Ok(s) => {
                                        if s.play().is_ok() {
                                            // Phiên nghe mới: bỏ âm thanh cũ của phiên trước.
                                            buffer.lock().unwrap().clear();
                                            *listening2.lock().unwrap() = true;
                                            stream = Some(s);
                                            eprintln!("[naku] listening mode ON");
                                            if let Some(win) = app.get_webview_window("pet") {
                                                let _ = win.emit("listening-mode", true);
                                            }
                                            pet_reply(&app, "Dạ, em nghe đây!");
                                        }
                                    }
                                    Err(e) => {
                                        eprintln!("[naku] make_stream: {e}");
                                        if let Some(win) = app.get_webview_window("pet") {
                                            let _ = win.emit("pet-said", format!("Không mở được micro: {e}"));
                                        }
                                    }
                                }
                            }
                        }
                        Ok(Msg::Stop) => {
                            if let Some(s) = stream.take() {
                                drop(s);
                            }
                            *listening2.lock().unwrap() = false;
                            woke_at = None;
                            eprintln!("[naku] listening mode OFF");
                            if let Some(win) = app.get_webview_window("pet") {
                                let _ = win.emit("listening-mode", false);
                            }
                        }
                        Err(TryRecvError::Disconnected) => break,
                        Err(TryRecvError::Empty) => {}
                    }

                    if !*listening2.lock().unwrap() {
                        std::thread::sleep(Duration::from_millis(200));
                        continue;
                    }

                    // Đang nghe: transcribe window 4s mỗi ~2s
                    std::thread::sleep(Duration::from_millis(1500));
                    let window: Vec<f32> = {
                        let mut b = buffer.lock().unwrap();
                        let w: Vec<f32> = b
                            .iter()
                            .rev()
                            .take(SAMPLE_RATE as usize * window_secs)
                            .rev()
                            .cloned()
                            .collect();
                        // Trim NGAY SAU khi extract: buffer giữ tối đa ~window_secs mẫu,
                        // âm đã transcribe không còn góp phần vào window sau.
                        trim_keep_tail(&mut b, SAMPLE_RATE as usize * window_secs);
                        w
                    };
                    if window.len() < SAMPLE_RATE as usize * 2 {
                        eprintln!("[naku] buffer nhỏ ({}) - chưa đủ 2s", window.len());
                        continue;
                    }

                    // Echo-guard động: im mic đến hết ~thời lượng phát TTS + đuôi
                    let guard = naku_core::voice::tts_guard_until();
                    if now_ms() < guard {
                        eprintln!("[naku] echo-guard: im mic thêm {}ms", guard - now_ms());
                        continue;
                    }

                    match transcribe(&window) {
                        Ok(text) => {
                            if text.len() < 2 {
                                continue;
                            }
                            *last2.lock().unwrap() = text.clone();
                            if let Some(win) = app.get_webview_window("pet") {
                                let _ = win.emit("user-said", text.clone());
                            }

                            // Hết thời hạn chờ lệnh (9s)
                            if let Some(t) = woke_at {
                                if t.elapsed() > Duration::from_secs(9) {
                                    woke_at = None;
                                }
                            }
                            let waiting = woke_at.is_some();
                            if !waiting {
                                // Idle: dò wake word
                                if WAKE_WORDS.iter().any(|w| text.contains(w)) {
                                    eprintln!("[naku] wake word detected!");
                                    if let Some(cmd) = parse_command(&text) {
                                        execute_command(&app, &tx, cmd);
                                    } else {
                                        let stripped = strip_wake_words(&text);
                                        if stripped.chars().count() >= 4 {
                                            let _ = app.emit("voice-agent-query", stripped);
                                        } else {
                                            pet_reply(&app, "Dạ, em nghe rồi!");
                                        }
                                    }
                                    woke_at = Some(Instant::now());
                                }
                            } else if let Some(cmd) = parse_command(&text) {
                                // Đang chờ lệnh sau wake
                                woke_at = None;
                                execute_command(&app, &tx, cmd);
                            } else if text.chars().count() >= 4 {
                                // Lệnh tự nhiên -> gửi sang AI Agent
                                woke_at = None;
                                let _ = app.emit("voice-agent-query", text.clone());
                            }
                        }
                        Err(e) => eprintln!("[naku] STT: {e}"),
                    }
                }
            }
        })
        .expect("audio thread spawn");

    VoiceEngine {
        tx: Mutex::new(tx),
        alive,
    }
}
