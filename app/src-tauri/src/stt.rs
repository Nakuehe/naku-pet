//! Pet nghe lệnh voice: whisper.cpp local + cpal (micro), tiếng Việt.
//!
//! Kiến trúc: một thread riêng ("audio thread") sở hữu cpal::Stream
//! (CoreAudio yêu cầu tạo/drop stream trên cùng thread) và chạy transcribe
//! định kỳ. Tauri commands gửi Start/Stop qua mpsc channel.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const SAMPLE_RATE: u32 = 16_000;
/// Từ khóa đánh thức - chấp nhận nhiều biến thể whisper trả về.
const WAKE_WORDS: [&str; 3] = ["naku", "na ku", "na cu"];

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
    let chunk_size = 1024 * 1024;
    let mut written = 0u64;
    for chunk in bytes.chunks(chunk_size) {
        file.write_all(chunk).map_err(|e| format!("Write failed: {}", e))?;
        written += chunk.len() as u64;
        if total > 0 {
            let _ = app.emit("stt-download", (written, total));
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
    Ok(text.trim().to_lowercase())
}

enum Msg {
    Start,
    Stop,
}

pub struct VoiceEngine {
    tx: Mutex<Sender<Msg>>,
    listening: Arc<Mutex<bool>>,
    last_transcript: Arc<Mutex<String>>,
}

impl VoiceEngine {
    fn send(&self, msg: Msg) -> bool {
        self.tx.lock().unwrap().send(msg).is_ok()
    }
    pub fn start(&self) -> bool { self.send(Msg::Start) }
    pub fn stop(&self) -> bool { self.send(Msg::Stop) }
    pub fn is_listening(&self) -> bool {
        *self.listening.lock().unwrap()
    }
    /// Transcript tiếng Việt gần nhất (cho UI/debug)
    pub fn last_transcript(&self) -> String {
        self.last_transcript.lock().unwrap().clone()
    }
}

fn pet_reply(app: &AppHandle, text: &str) {
    let ok = naku_core::AppSettings::load()
        .map(|s| s.tts_enabled)
        .unwrap_or(true);
    if ok {
        let say = naku_core::AppSettings::load()
            .map(|s| s.tts_voice)
            .unwrap_or_else(|_| "Linh".to_string());
        if let Err(e) = naku_core::voice::speak(text, &say) {
            eprintln!("[naku] TTS: {e}");
        }
    }
    if let Some(win) = app.get_webview_window("pet") {
        let _ = win.emit("pet-said", text.to_string());
    }
}

/// Khởi audio thread lúc setup. Trả engine cho state.
pub fn spawn_worker(app: AppHandle) -> VoiceEngine {
    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
    let listening = Arc::new(Mutex::new(false));
    let last_transcript = Arc::new(Mutex::new(String::new()));
    let listening2 = listening.clone();
    let last2 = last_transcript.clone();

    std::thread::Builder::new()
        .name("naku-audio".into())
        .spawn({
            // Clone cho audio thread; bản gốc giữ lại cho VoiceEngine
            let tx = tx.clone();
            move || {
            use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

            let host = cpal::default_host();
            let device = match host.default_input_device() {
                Some(d) => d,
                None => {
                    eprintln!("[naku] no microphone (default_input_device) found");
                    return;
                }
            };
            let src_rate = device
                .default_input_config()
                .map(|c| c.sample_rate().0)
                .unwrap_or(SAMPLE_RATE);
            let step = (src_rate / SAMPLE_RATE).max(1) as usize;

            let buffer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
            let decim: Arc<std::sync::atomic::AtomicUsize> = Arc::new(
                std::sync::atomic::AtomicUsize::new(0)
            );
            let buffer2 = buffer.clone();
            let decim2 = decim.clone();

            let mut stream: Option<cpal::Stream> = None;
            let mut woke_at: Option<Instant> = None;
            let window_secs = 4usize;

            let make_stream = || {
                let cfg = device.default_input_config()
                    .map_err(|e| format!("No input config: {}", e))?;
                let buf2 = buffer2.clone();
                let d2 = decim2.clone();
                device
                    .build_input_stream(
                        &cfg.clone().into(),
                        move |data: &[f32], _: &cpal::InputCallbackInfo| {
                            let mut b = buf2.lock().unwrap();
                            let mut c = d2.load(std::sync::atomic::Ordering::Relaxed);
                            for &s in data {
                                c += 1;
                                if c >= step {
                                    c = 0;
                                    b.push(s);
                                }
                            }
                            d2.store(c, std::sync::atomic::Ordering::Relaxed);
                            let max = SAMPLE_RATE as usize * 10;
                            if b.len() > max {
                                let cut = b.len() - max;
                                b.drain(0..cut);
                            }
                        },
                        |err| eprintln!("[naku] capture error: {err}"),
                        None,
                    )
                    .map_err(|e| format!("Stream build failed: {}", e))
            };

            loop {
                match rx.try_recv() {
                    Ok(Msg::Start) => {
                        if stream.is_none() {
                            match make_stream() {
                                Ok(s) => {
                                    if s.play().is_ok() {
                                        *listening2.lock().unwrap() = true;
                                        stream = Some(s);
                                        if let Some(win) = app.get_webview_window("pet") {
                                            let _ = win.emit("listening-mode", true);
                                        }
                                    }
                                }
                                Err(e) => eprintln!("[naku] {e}"),
                            }
                        }
                    }
                    Ok(Msg::Stop) => {
                        if let Some(s) = stream.take() {
                            drop(s);
                        }
                        *listening2.lock().unwrap() = false;
                        woke_at = None;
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
                    let b = buffer.lock().unwrap();
                    b.iter()
                        .rev()
                        .take(SAMPLE_RATE as usize * window_secs)
                        .rev()
                        .cloned()
                        .collect()
                };
                if window.len() < SAMPLE_RATE as usize * 2 {
                    continue; // chưa đủ tối thiểu 2s tiếng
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

                        // Xử lý wake + lệnh
                        if let Some(t) = woke_at {
                            if t.elapsed() > Duration::from_secs(9) {
                                woke_at = None; // hết thời gian chờ lệnh
                            }
                        }
                        let waiting = woke_at.is_some();
                        if !waiting {
                            // Đang idle: tìm wake word, rồi chờ lệnh sau wake
                            if WAKE_WORDS.iter().any(|w| text.contains(w)) {
                                eprintln!("[naku] wake!");
                                if let Some(cmd) = parse_command(&text) {
                                    execute_command(&app, &tx, cmd);
                                } else {
                                    pet_reply(&app, "Dạ, em nghe rồi!");
                                }
                                woke_at = Some(Instant::now());
                            }
                        } else if let Some(cmd) = parse_command(&text) {
                            // Đang chờ lệnh sau wake
                            woke_at = None;
                            execute_command(&app, &tx, cmd);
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
        listening,
        last_transcript,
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
        Command::Facebook => {
            let _ = std::process::Command::new("open")
                .arg("https://www.facebook.com/")
                .spawn();
            pet_reply(app, "Dạ, em mở Facebook đây.");
        }
        Command::TikTok => {
            let _ = std::process::Command::new("open")
                .arg("https://www.tiktok.com/foryou")
                .spawn();
            pet_reply(app, "Dạ, em mở TikTok đây.");
        }
        Command::Stop => {
            pet_reply(app, "Dạ, em dừng nghe ở đây nha.");
            let _ = tx.send(Msg::Stop);
        }
    }
}

enum Command {
    ShowPanel,
    Facebook,
    TikTok,
    Stop,
}

fn parse_command(text: &str) -> Option<Command> {
    let t = text;
    if t.contains("dừng") || t.contains("ngừng") || t.contains("dung nghe")
        || t.contains("stop")
    {
        return Some(Command::Stop);
    }
    if t.contains("email") || t.contains("em ail") || t.contains("mail") || t.contains("thông")
        || t.contains("thong")
    {
        return Some(Command::ShowPanel);
    }
    if t.contains("facebook") || t.contains("face") {
        return Some(Command::Facebook);
    }
    if t.contains("tiktok") || t.contains("ti can toan") || t.contains("ti toan") {
        return Some(Command::TikTok);
    }
    None
}
