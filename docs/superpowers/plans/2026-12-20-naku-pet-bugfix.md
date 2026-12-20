# Naku Pet Bug-Fix Batch Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Sửa 18 lỗi đã audit (2026-12-20) trong app Naku Pet (Tauri v2 desktop pet), mỗi lỗi một task, mỗi task một commit.

**Architecture:** Workspace 2 crate: `core/` (naku-core: Gmail/OpenRouter/TTS logic thuần) và `app/src-tauri/` (naku-pet: Tauri commands + audio thread + 2 file HTML webview). Nguyên tắc: logic thuần tách vào `core/` để unit-test được; UI sửa tối thiểu trong `index.html`/`settings.html`; không thêm dependency mới.

**Tech Stack:** Rust edition 2021 (rust-version 1.77), Tauri v2, cpal + whisper-rs (STT), macOS `say` / Windows SAPI (TTS), HTML/JS không framework, GitHub Actions (Windows CI).

**Spec:** Không có spec doc riêng — Spec là danh sách lỗi audit ngày 2026-12-20 nhúng bên dưới (mục "Bug list"). Kế hoạch này luận từ danh sách đó.

## Bug list (Spec)

| # | Lỗi | Vị trí | Fix decision |
|---|-----|--------|--------------|
| 1 | Nút Dismiss không hiệu lực: email còn UNREAD nên bị fetch lại, hiện lại ngay + sau mỗi poll 60s | `main.rs` deny_email, `index.html` | Dismiss = thêm id vào dismissed set (in-memory) + lọc trong get_emails; đồng thời best-effort đánh dấu đã đọc trên Gmail (`mark_email_read`) |
| 2 | Click đầu tiên vào pet không mở panel: `panel.style.display` lúc mới là `''` khác `'none'` | `index.html:281` | Init inline `display:none` khi script chạy |
| 3 | Status trong Settings chỉ hiện lần đầu: inline `display:none` từ lần trước override class | `settings.html:291` | showStatus: clearTimeout timer cũ + xóa inline display trước khi set className |
| 4 | Bộ đếm TTS "email mới" sai: `count_state` chỉ update khi nói; tắt TTS thì prev=0 vĩnh viễn; số giảm thì kẹt đỉnh cũ | `main.rs:26-40` | Tách `should_announce(prev, current, tts_enabled)`; LUÔN cập nhật `count_state = emails.len()` sau mỗi lần get |
| 5 | Tốn API: poll 60s summarize lại toàn bộ thư unread bằng OpenRouter; filter chạy sau summarize nên vẫn trả tiền email FB/TikTok | `core/lib.rs` fetch_emails, `main.rs:23` | Tách core: `fetch_raw_emails` + `summarize_emails` + `merge_summaries`; main.rs: filter trước, cache summary theo id (chỉ gọi AI cho id mới), prune cache theo tập hiện tại |
| 6 | Leak bộ nhớ khi bật nghe: buffer audio không bao giờ cắt (~230MB/giờ); Stop→Start giữ âm cũ | `stt.rs:374,498` | Sau khi extract window: `trim_keep_tail` giữ đúng `window_secs`; khi Start: clear buffer |
| 7 | `set_listening` báo "Đang nghe" sai khi thread audio chết/không có micro (start() trả false bị bỏ qua) | `main.rs:141`, `stt.rs` | VoiceEngine thêm `alive: Arc<AtomicBool>` (guard khi thread exit); set_listening check alive + kết quả start(); fail → emit `listening-mode false` + Err |
| 8 | Một message lỗi làm fail cả đợt quét Gmail/summarize | `core/lib.rs:265,347` | vòng lặp per-message/per-email: log + skip (Gmail) / fallback snippet (summarize), không return Err cả batch |
| 9 | Approve gửi được draft rỗng (chưa cấu hình OpenRouter) | `main.rs` approve_email | `validate_draft(draft)` trong core; approve_email chặn draft rỗng; UI disable nút Approve khi draft rỗng |
| 10 | Windows CI: release body hardcode `0.1.0`; tag đã tồn tại → 422 | `build-windows.yml` | Step `gh release delete --cleanup-tag` (continue-on-error) trước khi tạo release; body dùng `steps.ver.outputs.version` |
| 11 | BUILD_STATUS.md lỗi thời (ghi Windows glob chưa fix, devUrl chưa fix) | `BUILD_STATUS.md` | Refresh sau khi các task fix xong |
| 12 | Version lệch: Cargo 0.1.0 / tauri.conf 0.1.3 | các Cargo.toml, tauri.conf.json | Đồng bộ 0.1.4; app crate dùng `version.workspace = true` |
| 13 | File chết: `src/main.rs` (hello world), `installer.nsi` (không tham chiếu, version sai, đòi LICENSE không tồn tại), `assets/avatar.jpg` gốc (bản dùng thật ở src-tauri/src/assets/) | repo root | Xóa cả ba (đã verify không tham chiếu) |
| 14 | Voice TTS sai tên → `say` im lặng, Test Voice vẫn báo ✓ | `core/voice.rs` | `voice_available(name)` (parse `say -v '?'`, so trim + eq_ignore_ascii_case); voice không tồn tại → fallback giọng mặc định + log warning; Windows giữ nguyên (SAPI đã tự fallback) |
| 15 | Repo phình: `builds/` (app 16MB + DMG) và `builds/.DS_Store` được track | `.gitignore`, git index | `.gitignore` += `builds/`; `git rm -r --cached builds/`; README chỉ dẫn build/local thay vì mở từ repo |
| 16 | Clippy 3 warnings | `voice.rs:107`, `main.rs:4`, `stt.rs:240` | Fix từng cái; CẨN THẬN `voice.rs` — xem task 11 (cfg-block false positive, có test hồi quy) |
| 17 | Dead code: `let _ = listening2.clone()`; `LAST_TTS_MS` chỉ ghi không đọc; 4 command không nơi nào gọi (get_config_status, ensure_model, listening_status, get_voices) | `stt.rs`, `voice.rs`, `main.rs` | Xóa hết (đã grep verify HTML không gọi). `get_voices` sau này có thể dùng lại cho dropdown voice — ghi chú, không giữ |
| 18 | `cargo tauri dev` blank page vì `devUrl` trỏ localhost:1420 không tồn tại | `tauri.conf.json` | Xóa dòng `devUrl` |

## Global Constraints

- Không thêm dependency mới (chỉ std + deps hiện có).
- Giữ Rust edition 2021, `rust-version = "1.77"`.
- Không phá vỡ đường TTS Windows (SAPI + fallback) và macOS (`say`).
- Ngôn ngữ UI hiện hữu: câu nói của pet bằng tiếng Việt, settings UI tiếng Anh — giữ convention từng file.
- Commit message tiếng Anh, conventional style (`fix:`/`feat:`/`chore:`), đúng 1 commit/task, chạy trên branch hiện tại của repo.
- Mọi thay đổi Rust phải giữ `cargo test --workspace` xanh; sau task 11, `cargo clippy --workspace` phải 0 warning.
- Không đổi hợp đồng Gmail/OpenRouter API (scope, endpoint, payload).
- Test cho logic thuần đặt trong cùng file (unit test inline, theo pattern hiện có của repo); UI không có test harness → bước QA thủ công ghi rõ click/kỳ vọng.

## Review Focus

1. Email đã dismiss hiện lại sau khi restart app (dismiss lúc offline → mark-as-read fail) → `apply_dismissed` lọc mọi lần fetch (test task 1); mark-as-read là best-effort, log lỗi.
2. Cache summary serving nội dung cũ hoặc sai thứ tự sau merge → `merge_summaries` ưu tiên fresh > cache > shown, giữ nguyên thứ tự `shown` (test task 5); cache prune về tập id đang hiện mỗi chu kỳ.
3. Trim audio cắt mất phần âm thanh cần transcribe → trim chạy SAU khi extract window, giữ đúng `window_secs` mẫu; test biên len>keep / len==keep / len<keep (task 6).
4. Tên voice TTS sai chính tả/chính tả hoa-thường → fallback giọng mặc định + log, không im lặng; test `parse_say_voices` + `voice_available` tên giả (task 10).
5. CI release lỗi 422 khi tag `v<version>` đã tồn tại → step `gh release delete --cleanup-tag --yes` trước khi tạo release; actionlint sạch (task 13).

---

### Task 1: Dismiss email hoạt động thật (Bug #1)

**Files:**
- Modify: `core/src/lib.rs` (thêm `mark_email_read`, `apply_dismissed`; refactor cuối `send_email`)
- Modify: `app/src-tauri/src/main.rs` (DismissedState, `deny_email` async, lọc trong `get_emails`)

**Interfaces:**
- Produces: `core::mark_email_read(settings: &AppSettings, email_id: &str) -> Result<(), String>` (async)
- Produces: `core::apply_dismissed(emails: Vec<EmailSummary>, dismissed: &[String]) -> Vec<EmailSummary>`
- Produces: `type DismissedState = Mutex<Vec<String>>` (manage trong `main`)

- [ ] **Step 1: Test fail cho `apply_dismissed`** — thêm vào `mod tests` trong `core/src/lib.rs`:

```rust
#[test]
fn test_apply_dismissed() {
    let make = |id: &str| EmailSummary {
        id: id.into(), subject: "".into(), sender: "".into(),
        snippet: "".into(), summary: "".into(), draft_reply: "".into(),
    };
    let emails = vec![make("1"), make("2"), make("3")];
    let got = apply_dismissed(emails, &["2".to_string()]);
    assert_eq!(got.len(), 2);
    assert!(got.iter().all(|e| e.id != "2"));
}
```

- [ ] **Step 2: Chạy test thấy fail** — Run: `cargo test -p naku-core test_apply_dismissed`. Expected: lỗi biên dịch "cannot find function apply_dismissed".
- [ ] **Step 3: Implement** trong `core/src/lib.rs`:
  - `pub fn apply_dismissed(emails: Vec<EmailSummary>, dismissed: &[String]) -> Vec<EmailSummary>` — retain giữ email có `id` KHÔNG nằm trong `dismissed`.
  - `pub async fn mark_email_read(settings: &AppSettings, email_id: &str) -> Result<(), String>` — trích nguyên khối code "mark as read" từ cuối `send_email` (lines 476-494): exchange token + POST `/modify` với `{"removeLabelIds": ["UNREAD"]}`. `send_email` gọi lại hàm này ở cuối (khử trùng lặp), hành vi không đổi.
- [ ] **Step 4: Test pass** — Run: `cargo test -p naku-core`. Expected: PASS (5 tests).
- [ ] **Step 5: Nối vào `main.rs`**:
  - Thêm `type DismissedState = Mutex<Vec<String>>;` + `.manage(Mutex::new(Vec::<String>::new()))` trong `main()`.
  - `deny_email` → `async`, nhận thêm `dismissed: State<'_, DismissedState>`: push id vào vec (clone ra ngoài lock trước khi await), rồi `let _ = mark_email_read(&settings, &email_id).await;` (best-effort, lỗi chỉ `eprintln!`), trả `"Email <id> dismissed"`.
  - `get_emails`: sau `filter_emails(...)` chuỗi `apply_dismissed(emails, &dismissed)` (clone dismissed ra ngoài lock, không giữ lock qua await).
- [ ] **Step 6: Verify** — Run: `cargo test --workspace && cargo check --workspace`. Expected: xanh.
- [ ] **Step 7: QA thủ công** — Chạy app: mở panel, bấm Dismiss 1 email → email biến mất; bấm lại pet (mở panel) → email KHÔNG hiện lại; chờ >60s (poll) → không hiện lại. Restart app với mạng tắt → dismiss vẫn lọc trong phiên (mark-as-read fail chỉ log).
- [ ] **Step 8: Commit**

```bash
git add core/src/lib.rs app/src-tauri/src/main.rs
git commit -m "fix: dismiss actually hides email (local dismissed set + best-effort mark-as-read)"
```

---

### Task 2: Click đầu tiên mở được panel (Bug #2)

**Files:**
- Modify: `app/src-tauri/src/index.html` (script init, gần `const pet = ...`)

**Interfaces:** không đổi API nào.

- [ ] **Step 1: Sửa** — thêm 1 dòng ngay sau các `getElementById`:

```js
panel.style.display = 'none'; // init inline style khớp CSS để click đầu hoạt động
```

- [ ] **Step 2: QA thủ công** — Chạy app: click pet LẦN ĐẦU → panel mở (kèm loading rồi danh sách thư); click lần 2 → đóng; click lần 3 → mở lại. Kéo pet (drag) không mở panel.
- [ ] **Step 3: Commit**

```bash
git add app/src-tauri/src/index.html
git commit -m "fix: first pet click opens email panel (init inline display)"
```

---

### Task 3: Status message Settings hiện lại được (Bug #3)

**Files:**
- Modify: `app/src-tauri/src/settings.html` (hàm `showStatus`)

**Interfaces:** không đổi.

- [ ] **Step 1: Viết lại `showStatus`** — thay toàn bộ hàm hiện tại bằng:

```js
let statusTimer = null;
function showStatus(message, type) {
    const status = document.getElementById('status');
    clearTimeout(statusTimer);
    status.style.display = ''; // bỏ inline none của lần trước, để CSS class quyết định
    status.textContent = message;
    status.className = 'status ' + type;
    statusTimer = setTimeout(() => { status.style.display = 'none'; }, 3000);
}
```

- [ ] **Step 2: QA thủ công** — Mở Settings: bấm Save → thấy "Settings saved successfully!"; đợi 3s (ẩn); bấm Test Connection / Test Voice tiếp → message MỚI phải hiện lại (trước fix: vô hình). Bấm liên tiếp 2 lần nhanh → message sau không bị tắt sớm bởi timer lần trước.
- [ ] **Step 3: Commit**

```bash
git add app/src-tauri/src/settings.html
git commit -m "fix: settings status message re-appears after auto-hide (clear inline display + timer)"
```

---

### Task 4: Bộ đếm TTS "email mới" đúng (Bug #4)

**Files:**
- Modify: `app/src-tauri/src/main.rs` (`get_emails` + `mod tests` mới)

**Interfaces:**
- Produces: `fn should_announce(prev: usize, current: usize, tts_enabled: bool) -> bool` (private trong main.rs, test được)

- [ ] **Step 1: Test fail** — thêm `mod tests` cuối `main.rs`:

```rust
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
```

- [ ] **Step 2: Chạy test thấy fail** — Run: `cargo test -p naku-pet test_should_announce`. Expected: "cannot find function should_announce".
- [ ] **Step 3: Implement** — trong `main.rs`:

```rust
fn should_announce(prev: usize, current: usize, tts_enabled: bool) -> bool {
    tts_enabled && current > prev
}
```

Đổi khối TTS trong `get_emails` thành: đọc `prev` từ count_state (như cũ); phát giọng khi `should_announce(prev, emails.len(), settings.tts_enabled)` (giữ nguyên nội dung câu tiếng Việt + phân loại FB/TikTok như cũ); VÀ **luôn** `*count_state.lock().unwrap() = emails.len();` sau đó, độc lập với việc có nói hay không.
- [ ] **Step 4: Test pass** — Run: `cargo test -p naku-pet`. Expected: PASS.
- [ ] **Step 5: QA thủ công** — Với TTS bật: có thư mới → pet nói; đọc hết thư chỗ khác → poll sau không nói nữa; thư mới trở lại → nói. Tắt TTS trong Settings → không bao giờ phát.
- [ ] **Step 6: Commit**

```bash
git add app/src-tauri/src/main.rs
git commit -m "fix: TTS new-mail counter always syncs (no stale prev when count drops or TTS off)"
```

---

### Task 5: Hết summarize lại mỗi poll + filter trước AI (Bug #5)

**Files:**
- Modify: `core/src/lib.rs` (bỏ `fetch_emails`; đổi tên `fetch_gmail_emails` → pub `fetch_raw_emails`; thêm `merge_summaries`)
- Modify: `app/src-tauri/src/main.rs` (`get_emails` viết lại phần fetch/summarize; thêm SummaryCacheState)

**Interfaces:**
- Consumes: `filter_emails` (có sẵn), `apply_dismissed` (task 1)
- Produces: `core::fetch_raw_emails(settings: &AppSettings) -> Result<Vec<EmailSummary>, String>` (async; summary fallback = snippet như cũ)
- Produces: `core::summarize_emails(emails: &[EmailSummary], settings: &AppSettings) -> Result<Vec<EmailSummary>, String>` (đã pub, giữ nguyên)
- Produces: `core::merge_summaries(shown: &[EmailSummary], cache: &HashMap<String, EmailSummary>, fresh: &[EmailSummary]) -> Vec<EmailSummary>`
- Produces: `type SummaryCacheState = Mutex<HashMap<String, EmailSummary>>`

- [ ] **Step 1: Test fail cho `merge_summaries`** — thêm vào `mod tests` core:

```rust
#[test]
fn test_merge_summaries_prefers_fresh_then_cache_keeps_order() {
    use std::collections::HashMap;
    let mk = |id: &str, summary: &str| EmailSummary {
        id: id.into(), subject: "".into(), sender: "".into(),
        snippet: "".into(), summary: summary.into(), draft_reply: "".into(),
    };
    let shown = vec![mk("1", "raw1"), mk("2", "raw2"), mk("3", "raw3")];
    let mut cache = HashMap::new();
    cache.insert("2".to_string(), mk("2", "cached2"));
    let fresh = vec![mk("3", "ai3")];
    let got = merge_summaries(&shown, &cache, &fresh);
    assert_eq!(got.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["1", "2", "3"]);
    assert_eq!(got[0].summary, "raw1");   // không cache, không fresh -> giữ nguyên (đã fallback snippet)
    assert_eq!(got[1].summary, "cached2");
    assert_eq!(got[2].summary, "ai3");
}
```

- [ ] **Step 2: Chạy test thấy fail** — Run: `cargo test -p naku-core test_merge_summaries`.
- [ ] **Step 3: Implement core**:
  - Xóa `pub async fn fetch_emails` (caller duy nhất là main.rs — sẽ viết lại ở step 4).
  - Đổi `async fn fetch_gmail_emails` thành `pub async fn fetch_raw_emails` (thân hàm giữ nguyên, gồm fallback summary=snippet).
  - `pub fn merge_summaries(shown: &[EmailSummary], cache: &HashMap<String, EmailSummary>, fresh: &[EmailSummary]) -> Vec<EmailSummary>` — duyệt `shown` theo thứ tự; với mỗi email: nếu `fresh` có id khớp thì lấy bản fresh, else nếu `cache` có thì lấy bản cache, else giữ nguyên bản `shown`.
- [ ] **Step 4: Test pass core** — Run: `cargo test -p naku-core`. Expected: PASS (6 tests).
- [ ] **Step 5: Viết lại `get_emails` trong `main.rs`** theo trình tự (giữ nguyên phần TTS đã sửa ở task 4 và dismissed từ task 1):

```rust
let settings = settings.lock().unwrap().clone();
let dismissed = dismissed_state.lock().unwrap().clone();
let raw = fetch_raw_emails(&settings).await?;
let shown = apply_dismissed(filter_emails(raw, &settings), &dismissed);

// cache: reuse summary theo id, chỉ gọi AI cho id chưa có
let cache_snapshot: HashMap<String, EmailSummary> = cache_state.lock().unwrap().clone();
let mut need_ai: Vec<EmailSummary> = Vec::new();
for e in &shown {
    if !cache_snapshot.contains_key(&e.id) { need_ai.push(e.clone()); }
}
let fresh = if !settings.openrouter_key.is_empty() && !need_ai.is_empty() {
    summarize_emails(&need_ai, &settings).await?
} else { Vec::new() };
{
    let mut cache = cache_state.lock().unwrap();
    for s in &fresh { cache.insert(s.id.clone(), s.clone()); }
    let ids: std::collections::HashSet<String> = shown.iter().map(|e| e.id.clone()).collect();
    cache.retain(|id, _| ids.contains(id)); // prune: chỉ giữ email còn trong tập hiện tại
}
let emails = merge_summaries(&shown, &cache_snapshot, &fresh);
```

(Thứ tự: fetch → filter → dismiss → cache/AI → merge → phần TTS task 4 → lưu EmailsState → trả JSON. Thêm `type SummaryCacheState = Mutex<HashMap<String, EmailSummary>>;` + `.manage(...)` trong `main()`; cập nhật `use naku_core::{...}`: bỏ `fetch_emails`, thêm `fetch_raw_emails, summarize_emails, merge_summaries, apply_dismissed, mark_email_read`.)
- [ ] **Step 6: Verify** — Run: `cargo test --workspace && cargo check --workspace`. Expected: xanh, không warning unused import.
- [ ] **Step 7: QA thủ công** — Cấu hình Gmail+OpenRouter thật: mở panel 2 lần liên tiếp → lần 2 không gọi AI lại (quan sát log/độ nhanh; cùng nội dung summary). Tắt toggle Facebook nhưng vẫn có mail FB → mail FB không xuất hiện VÀ không tốn lời gọi AI (chỉ email được filter mới vào `need_ai`).
- [ ] **Step 8: Commit**

```bash
git add core/src/lib.rs app/src-tauri/src/main.rs
git commit -m "feat: filter before summarize + per-id summary cache (no repeated AI calls per poll)"
```

---

### Task 6: Hết leak bộ nhớ audio buffer (Bug #6)

**Files:**
- Modify: `app/src-tauri/src/stt.rs` (thread `naku-audio`: khối Start + vòng lặp transcribe)

**Interfaces:**
- Produces: `fn trim_keep_tail(buf: &mut Vec<f32>, keep: usize)` (private, test được)

- [ ] **Step 1: Test fail** — thêm vào `mod tests` trong `stt.rs` (gọi trực tiếp hàm sẽ đặt ở module scope — test fail bằng lỗi biên dịch "cannot find function"):

```rust
#[test]
fn test_trim_keep_tail() {
    let mut v: Vec<f32> = (0..10).collect();
    trim_keep_tail(&mut v, 4);
    assert_eq!(v, vec![6.0, 7.0, 8.0, 9.0]);
    let mut v2: Vec<f32> = (0..3).collect();
    trim_keep_tail(&mut v2, 4);
    assert_eq!(v2, vec![0.0, 1.0, 2.0]);
    let mut v3: Vec<f32> = (0..4).collect();
    trim_keep_tail(&mut v3, 4);
    assert_eq!(v3, vec![0.0, 1.0, 2.0, 3.0]);
}
```
- [ ] **Step 2: Chạy test thấy fail** — Run: `cargo test -p naku-pet test_trim_keep_tail`.
- [ ] **Step 3: Implement** trong `stt.rs`:
  - `fn trim_keep_tail(buf: &mut Vec<f32>, keep: usize)` ở module scope (thân như trong test).
  - Trong vòng lặp audio, NGAY SAU khi extract `window` (không trước — xem Review Focus #3): lock buffer, `trim_keep_tail(&mut b, SAMPLE_RATE as usize * window_secs)`.
  - Trong nhánh `Ok(Msg::Start)` khi stream play thành công: `buffer.lock().unwrap().clear();` trước khi set `listening = true` (phiên nghe mới không còn âm thanh cũ — sửa luôn phần "Stop→Start giữ âm cũ").
- [ ] **Step 4: Test pass** — Run: `cargo test -p naku-pet`. Expected: PASS.
- [ ] **Step 5: QA thủ công** — Bật nghe (nút mic), để nguyên 3-5 phút nói chuyện/lẳng lặng → dùng Activity Monitor xem RAM tiến trình naku-pet không tăng vô hạn (sau trim: buffer ổn định ~256KB). Tắt/bật nghe nhiều lần → lệnh đầu sau khi bật lại không bị nhiễu bởi âm cũ.
- [ ] **Step 6: Commit**

```bash
git add app/src-tauri/src/stt.rs
git commit -m "fix: trim audio buffer after each transcribe window + clear on start (no unbounded growth)"
```

---

### Task 7: `set_listening` không báo "Đang nghe" khi audio thread chết (Bug #7)

**Files:**
- Modify: `app/src-tauri/src/stt.rs` (`VoiceEngine`, `spawn_worker`)
- Modify: `app/src-tauri/src/main.rs` (`set_listening`)

**Interfaces:**
- Consumes: `VoiceEngine { tx, listening }` hiện có
- Produces: `VoiceEngine` thêm field `alive: Arc<AtomicBool>`; method `pub fn is_alive(&self) -> bool`

- [ ] **Step 1: Test fail** — thêm vào `mod tests` trong `stt.rs`:

```rust
#[test]
fn test_voice_engine_start_fails_when_worker_gone() {
    use std::sync::mpsc::channel;
    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
    drop(rx); // worker biến mất
    let engine = VoiceEngine {
        tx: Mutex::new(tx),
        listening: Arc::new(Mutex::new(false)),
        alive: Arc::new(AtomicBool::new(true)),
    };
    assert!(!engine.start());
    assert!(!engine.stop());
}
```

- [ ] **Step 2: Chạy test thấy fail** — Run: `cargo test -p naku-pet test_voice_engine_start_fails_when_worker_gone`. Expected: thiếu field `alive`.
- [ ] **Step 3: Implement**:
  - `stt.rs`: thêm `alive: Arc<AtomicBool>` vào `VoiceEngine` + `pub fn is_alive(&self) -> bool { self.alive.load(Ordering::Relaxed) }`.
  - `spawn_worker`: tạo `let alive = Arc::new(AtomicBool::new(true));` clone vào thread; dùng guard nhỏ để đảm bảo MỌI đường thoát thread set `alive=false`:

```rust
struct AliveGuard(Arc<AtomicBool>);
impl Drop for AliveGuard {
    fn drop(&mut self) { self.0.store(false, Ordering::Relaxed); }
}
```

  đặt `_guard` đầu closure thread (covers cả nhánh no-micro return lẫn Disconnected break).
  - `main.rs` `set_listening`: khi `enabled`: (1) `if !voice.is_alive() { return Err("Audio thread không chạy — hãy khởi động lại app".into()); }` trước khi check model; (2) sau `download_model`: `if !voice.lock().unwrap().start() { emit "listening-mode" false tới window pet; return Err("Không bật được chế độ nghe (micro không tồn tại hoặc audio thread đã chết)".into()); }`. Nhánh `else` (tắt) giữ nguyên.
- [ ] **Step 4: Test pass** — Run: `cargo test -p naku-pet`. Expected: PASS.
- [ ] **Step 5: QA thủ công** — Bật nghe hoạt động bình thường (có micro). Cases khó reproduce tự động: tạm tắt micro trong System Settings rồi bật nghe → nhận thông báo lỗi (bubble ❌), nút mic không kẹt trạng thái "đang nghe".
- [ ] **Step 6: Commit**

```bash
git add app/src-tauri/src/stt.rs app/src-tauri/src/main.rs
git commit -m "fix: set_listening reports failure when audio thread is dead or mic missing"
```

---

### Task 8: Một email lỗi không giết cả đợt quét (Bug #8)

**Files:**
- Modify: `core/src/lib.rs` (`fetch_raw_emails` vòng lặp message; `summarize_emails` vòng lặp email)

**Interfaces:** không đổi signature (chỉ đổi hành vi lỗi bên trong).

- [ ] **Step 1: Implement `fetch_raw_emails`** — trong vòng lặp `for listed in list.messages`: thay 2 đoạn `if !msg_response.status().is_success() { return Err(...) }` và `map_err(|e| ...)?` bằng: gom lỗi vào 1 biến; nếu có lỗi → `eprintln!("[naku] skip message {}: {}", listed.id, e); continue;` (bỏ qua message đó, giữ các message còn lại).
- [ ] **Step 2: Implement `summarize_emails`** — tương tự: khi 1 email lỗi (HTTP hoặc parse) → `eprintln!("[naku] AI failed for {}: {}", email.id, e);` rồi push bản thân email vào kết quả với `summary = email.snippet.clone()` (nếu rỗng thì giữ rỗng), `draft_reply = String::new()` — không `return Err` cả batch.
- [ ] **Step 3: Verify** — Run: `cargo test --workspace`. Expected: xanh (8+ tests). Compile sạch.
- [ ] **Step 4: QA thủ công** — Với tài khoản Gmail thật (nhiều thư unread): quét bình thường không lỗi. Mô phỏng lỗi: tạm sửa model OpenRouter thành tên sai trong Settings → quét vẫn trả về danh sách email (summary=snippet, draft trống) thay vì nguyên trang Error; sửa lại model → AI hoạt động bình thường.
- [ ] **Step 5: Commit**

```bash
git add core/src/lib.rs
git commit -m "fix: skip individual failed Gmail messages / AI calls instead of failing whole batch"
```

---

### Task 9: Chặn Approve khi draft rỗng (Bug #9)

**Files:**
- Modify: `core/src/lib.rs` (thêm `validate_draft`)
- Modify: `app/src-tauri/src/main.rs` (`approve_email`)
- Modify: `app/src-tauri/src/index.html` (disable nút Approve khi draft rỗng)

**Interfaces:**
- Produces: `core::validate_draft(draft: &str) -> Result<(), String>`

- [ ] **Step 1: Test fail** — thêm vào `mod tests` core:

```rust
#[test]
fn test_validate_draft() {
    assert!(validate_draft("Hello!").is_ok());
    assert!(validate_draft("").is_err());
    assert!(validate_draft("   \n ").is_err());
}
```

- [ ] **Step 2: Chạy test thấy fail** — Run: `cargo test -p naku-core test_validate_draft`.
- [ ] **Step 3: Implement** —
  - core: `pub fn validate_draft(draft: &str) -> Result<(), String> { if draft.trim().is_empty() { Err("Draft is empty - configure OpenRouter or dismiss this email".to_string()) } else { Ok(()) } }`
  - `main.rs` `approve_email`: gọi `validate_draft(&email.draft_reply)?` ngay sau khi tìm thấy email, trước `send_email`.
  - `index.html` trong vòng lặp render email: sau khi tạo nút approve thêm

```js
if (!email.draft_reply) {
    approve.disabled = true;
    approve.style.opacity = '0.4';
    approve.title = 'No draft reply available';
}
```

- [ ] **Step 4: Test pass** — Run: `cargo test -p naku-core`. Expected: PASS.
- [ ] **Step 5: QA thủ công** — Không cấu hình OpenRouter (draft rỗng): panel hiện email, nút Approve mờ + không bấm được; Dismiss vẫn chạy bình thường.
- [ ] **Step 6: Commit**

```bash
git add core/src/lib.rs app/src-tauri/src/main.rs app/src-tauri/src/index.html
git commit -m "fix: block approving emails with empty draft (core guard + disabled button)"
```

---

### Task 10: Voice TTS không tồn tại → fallback, không im lặng (Bug #14)

**Files:**
- Modify: `core/src/voice.rs` (trích `parse_say_voices`; thêm `voice_available`; sửa nhánh macOS của `speak`)

**Interfaces:**
- Produces: `fn parse_say_voices(text: &str) -> Vec<(String, String)>` (private, test được)
- Produces: `pub fn voice_available(name: &str) -> bool`

- [ ] **Step 1: Test fail** — thêm vào `core/src/lib.rs` hoặc `voice.rs` (đặt test cạnh code trong `voice.rs`, thêm `#[cfg(test)] mod tests`):

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_say_voices() {
        let text = "Linh              vi_VN    # Hello, my name is Linh.\n\
                    Albert             en_US    # Hello, my name is Albert.\n";
        let voices = parse_say_voices(text);
        assert_eq!(voices.len(), 2);
        assert_eq!(voices[0], ("Linh".to_string(), "vi_VN".to_string()));
        assert_eq!(voices[1], ("Albert".to_string(), "en_US".to_string()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_voice_available() {
        assert!(!voice_available("FakeVoice12345"));
        if let Some((first, _)) = list_voices().unwrap().first() {
            assert!(voice_available(first)); // voice thật đầu tiên trên máy phải được nhận
        }
    }
}
```

- [ ] **Step 2: Chạy test thấy fail** — Run: `cargo test -p naku-core`. Expected: "cannot find parse_say_voices/voice_available".
- [ ] **Step 3: Implement** trong `voice.rs`:
  - `fn parse_say_voices(text: &str) -> Vec<(String, String)>` — chính là logic parse hiện có trong nhánh macos của `list_voices` (split_whitespace, lấy 2 token đầu); `list_voices` gọi lại hàm này (khử trùng lặp).
  - `pub fn voice_available(name: &str) -> bool` — macOS: chạy `say -v ?` (output()), parse bằng `parse_say_voices`, so khớp `name.trim()` với `eq_ignore_ascii_case`; nền tảng khác: `true` (Windows SAPI đã tự fallback trong `speak`).
  - Nhánh macOS của `speak`: nếu `!voice_available(voice)` → `eprintln!("[naku] voice '{}' not found, falling back to system default", voice);` và spawn `say` KHÔNG có `-v voice` (chỉ `say <text>`); ngược lại giữ nguyên `-v`.
- [ ] **Step 4: Test pass** — Run: `cargo test -p naku-core`. Expected: PASS.
- [ ] **Step 5: QA thủ công** — Settings → gõ voice bậy (vd "XinhDep99") → Test Voice: vẫn nghe tiếng (giọng mặc định) + log `cargo`/console có warning; voice đúng "Linh" → nói giọng Linh như cũ.
- [ ] **Step 6: Commit**

```bash
git add core/src/voice.rs
git commit -m "feat: validate TTS voice name, fall back to system default instead of silence"
```

---

### Task 11: Clippy sạch + xóa dead code (Bugs #16, #17, #13-một-phần)

**Files:**
- Modify: `core/src/voice.rs` (warning `needless_return` dòng 107; xóa `LAST_TTS_MS`)
- Modify: `app/src-tauri/src/main.rs` (xóa `use serde_json;`; xóa 4 command chết khỏi handler + định nghĩa)
- Modify: `app/src-tauri/src/stt.rs` (xóa `let _ = listening2.clone();` dòng ~460; `push_str("+")` → `push('+')` dòng ~240)

**Interfaces:** không đổi API công khai (4 command bị xóa đều không nơi nào gọi — đã grep verify HTML).

- [ ] **Step 1: Xóa dead code**:
  - `voice.rs`: xóa static `LAST_TTS_MS` + 2 chỗ `.store(...)` của nó trong `speak` (đã verify: không nơi nào đọc).
  - `stt.rs`: xóa dòng `let _ = listening2.clone();`.
  - `main.rs`: xóa `use serde_json;`; xóa các fn `get_config_status`, `ensure_model`, `listening_status`, `get_voices` và tên chúng trong `generate_handler![...]`.
- [ ] **Step 2: Fix clippy warnings từng cái** — Run: `cargo clippy --workspace 2>&1 | grep -A6 warning:` để xem danh sách hiện hành.
  - `stt.rs:240`: `b' ' => out.push('+')`.
  - `main.rs:4`: xóa import.
  - `voice.rs:107` (`needless_return` trong `list_voices`): **KHÔNG chạy `cargo clippy --fix` mù cho cái này.** Lý do: các nhánh `#[cfg]` là các statement trong thân hàm; xóa `return` sẽ làm nhánh macOS rơi xuống cuối hàm và trả `()`/giá trị sai (hoặc không compile). Cách đúng: chạy `cargo clippy --fix` cho 2 warning còn lại, rồi với warning này thử `--fix`; SAU ĐÓ bắt buộc chạy test hồi quy ở step 3. Nếu test fail hoặc clippy không tự xử lý được: giữ nguyên `return` + thêm `#[allow(clippy::needless_return)]` phía trên hàm kèm comment lý do cfg-block.
- [ ] **Step 3: Test hồi quy `list_voices`** — thêm vào `mod tests` trong `voice.rs`:

```rust
#[cfg(target_os = "macos")]
#[test]
fn test_list_voices_nonempty() {
    let voices = list_voices().unwrap();
    assert!(!voices.is_empty(), "say -v '?' phải trả về ít nhất 1 voice");
}
```

Run: `cargo test -p naku-core`. Expected: PASS (bao gồm cả test voice_available task 10).
- [ ] **Step 4: Clippy 0 warning** — Run: `cargo clippy --workspace`. Expected: không còn warning nào (chỉ dòng "Finished").
- [ ] **Step 5: Verify toàn tập** — Run: `cargo test --workspace && cargo check --workspace`. Expected: xanh.
- [ ] **Step 6: Commit**

```bash
git add core/src/voice.rs app/src-tauri/src/main.rs app/src-tauri/src/stt.rs
git commit -m "chore: remove dead code (LAST_TTS_MS, unused commands) and fix clippy warnings"
```

---

### Task 12: Đồng bộ version + xóa file chết + bỏ devUrl (Bugs #12, #18, #13)

**Files:**
- Modify: `Cargo.toml` (workspace: `version = "0.1.4"`), `app/src-tauri/Cargo.toml` (`version.workspace = true`), `app/src-tauri/tauri.conf.json` (`version: "0.1.4"`, xóa dòng `devUrl`)
- Delete: `src/main.rs` (cả thư mục `src/`), `app/src-tauri/installer.nsi`, `assets/avatar.jpg` (cả thư mục `assets/` gốc)
- Modify: `README-WINDOWS.md` (tên file installer)

**Interfaces:** không đổi code.

- [ ] **Step 1: Verify lại không tham chiếu trước khi xóa** — Run:

```bash
grep -rn "installer.nsi\|assets/avatar" --include="*.json" --include="*.html" --include="*.rs" --include="*.md" . | grep -v target | grep -v docs/
```

Expected: `index.html` chỉ tham chiếu `assets/avatar.jpg` TƯƠNG ĐỐI với frontendDist `./src` (tức `src-tauri/src/assets/avatar.jpg` — KHÔNG phải thư mục gốc); không ai tham chiếu `installer.nsi`. Nếu khác kỳ vọng → dừng, báo lại.
- [ ] **Step 2: Version** — `Cargo.toml`: `version = "0.1.4"` trong `[workspace.package]`; `app/src-tauri/Cargo.toml`: `version = "0.1.0"` → `version.workspace = true`; `tauri.conf.json`: `"version": "0.1.4"`.
- [ ] **Step 3: Xóa devUrl** — trong `tauri.conf.json` xóa dòng `"devUrl": "http://localhost:1420"` (còn lại `"build": { "frontendDist": "./src" }`).
- [ ] **Step 4: Xóa file chết** — `rm src/main.rs && rmdir src && rm app/src-tauri/installer.nsi && rm assets/avatar.jpg && rmdir assets`.
- [ ] **Step 5: README-WINDOWS.md** — thay 2 chỗ nhắc `NakuPet_0.1.0_x64-setup.exe` bằng tên thật Tauri NSIS sinh ra: `Naku Pet_<version>_x64-setup.exe` (vd `Naku Pet_0.1.4_x64-setup.exe`), ghi rõ version theo Release hiện hành.
- [ ] **Step 6: Verify** — Run: `cargo check --workspace && cargo test --workspace`. Expected: xanh; `Cargo.lock` tự cập nhật version (commit kèm). Run: `grep -rn "0\.1\.0\|0\.1\.3" Cargo.toml app/src-tauri/Cargo.toml app/src-tauri/tauri.conf.json` → không còn kết quả.
- [ ] **Step 7: QA thủ công (dev mode)** — Run: `cargo tauri dev` (background, chờ ~60s) → cửa sổ pet hiện avatar bình thường (trước fix: blank page); tắt tiến trình sau khi verify.
- [ ] **Step 8: Commit**

```bash
git add -A
git commit -m "chore: sync versions to 0.1.4, remove dead files (src/main.rs, installer.nsi, root assets), drop stale devUrl"
```

---

### Task 13: Windows CI idempotent + đúng tên file (Bug #10)

**Files:**
- Modify: `.github/workflows/build-windows.yml`

**Interfaces:** không đổi code app.

- [ ] **Step 1: Thêm step xóa release cũ** — ngay TRƯỚC step "Create GitHub Release" (sau step "Read app version"):

```yaml
      - name: Remove previous release for this version (idempotent re-runs)
        shell: pwsh
        env:
          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: gh release delete "v${{ steps.ver.outputs.version }}" --cleanup-tag --yes
        continue-on-error: true
```

- [ ] **Step 2: Sửa release body** — thay `Naku Pet_0.1.0_x64-setup.exe` hardcode trong `body:` bằng `Naku Pet_${{ steps.ver.outputs.version }}_x64-setup.exe`.
- [ ] **Step 3: Lint YAML** — Run: `brew list actionlint >/dev/null 2>&1 || brew install actionlint` rồi `actionlint .github/workflows/build-windows.yml`. Expected: không lỗi. (Nếu không cài được actionlint: review thủ công indentation + `steps.ver.outputs.version` hiện có sẵn từ step trước.)
- [ ] **Step 4: Verify glob artifact (đọc kỹ, không chạy Windows ở đây)** — đảm bảo step build không dùng `--target` (hiện đã đúng, có comment giải thích) để artifact nằm ở `target/release/bundle/nsis/` khớp glob `files:`. Ghi chú: verification thực sự (runner Windows + Release thật) chỉ xảy ra khi push lên GitHub — để user quyết định push (task cuối).
- [ ] **Step 5: Commit**

```bash
git add .github/workflows/build-windows.yml
git commit -m "fix(ci): idempotent Windows release (delete stale tag) + dynamic installer filename in body"
```

---

### Task 14: Repo không còn track binary build (Bug #15)

**Files:**
- Modify: `.gitignore` (thêm `builds/`)
- Modify: `README.md` (phần "Production (from build)" + cây kiến trúc)
- Git index: `git rm -r --cached builds/`

**Interfaces:** không đổi code.

- [ ] **Step 1: .gitignore** — thêm dòng `builds/` (giữ `/target`, `.DS_Store` hiện có).
- [ ] **Step 2: Untrack** — Run: `git rm -r --cached builds/` (file VẪN còn trên đĩa — chỉ bỏ khỏi git; kiểm tra `ls builds/macOS/` vẫn thấy app + dmg).
- [ ] **Step 3: README.md** — thay hướng dẫn "Production (from build): `open builds/macOS/Naku Pet.app` # from the repo root" bằng: sau `cargo tauri build`, bundle nằm ở `target/release/bundle/` (`.app` trong `macOS/`, `.dmg` trong `dmg/`); Windows: tải từ GitHub Releases. Trong cây kiến trúc, ghi `builds/` là "(local only, không track git)".
- [ ] **Step 4: Verify** — Run: `git ls-files | grep -c builds` → `0`; `git status --short` chỉ còn các thay đổi dự kiến; `ls builds/macOS/` vẫn đủ file.
- [ ] **Step 5: Commit**

```bash
git add .gitignore README.md
git commit -m "chore: stop tracking builds/ binaries (local-only), README points to build output"
```

---

### Task 15: Refresh docs + verify toàn tập (Bug #11)

**Files:**
- Modify: `BUILD_STATUS.md`

**Interfaces:** không đổi code.

- [ ] **Step 1: Viết lại BUILD_STATUS.md** theo hiện trạng sau batch fix:
  - macOS Build: version 0.1.4, ngày build lại (nếu chạy step optional dưới), ghi "includes bug-fix batch 2026-12-20: dismiss persistence, first-click panel, settings status, TTS counter, summary cache, audio buffer trim, listening honesty, batch resilience, empty-draft guard, voice fallback".
  - Known limitations: XÓA mục devUrl (đã fix task 12) và mục Windows glob (đã fix task 13 — ghi "verify at next CI run"); GIỮ mục "Test Connection chỉ check non-empty" (chưa fix, ghi rõ) và mục Facebook/TikTok announce-only.
  - Next Steps: giữ beta feedback + code signing; thêm option "voice dropdown trong Settings (dùng lại `list_voices`)"; thêm "macOS CI/release workflow (hiện chỉ có Windows)".
- [ ] **Step 2: Verify toàn tập** — Run lần lượt, tất cả phải xanh:

```bash
cargo test --workspace
cargo clippy --workspace   # 0 warning
cargo check --workspace
git log --oneline -16      # đủ 15 commit fix + xem lại diff tổng: git diff HEAD~15 --stat
```

- [ ] **Step 3 (OPTIONAL — hỏi user trước): Build lại bundle macOS** — Run: `cargo tauri build` (~5-10 phút). Expected: `target/release/bundle/macos/Naku Pet.app` + `target/release/bundle/dmg/*.dmg` version 0.1.4. Bỏ qua nếu user chưa cần phát hành.
- [ ] **Step 4: Commit**

```bash
git add BUILD_STATUS.md
git commit -m "docs: refresh BUILD_STATUS after bug-fix batch"
```

- [ ] **Step 5: Báo user** — tổng kết: 15 commit, danh sách lỗi đã sửa, các mục QA thủ công đã chạy, và 2 việc cần user quyết: (a) push lên GitHub để chạy Windows CI thật (verify task 13 end-to-end), (b) có build lại DMG/app 0.1.4 không.

---

## Self-review (đã chạy)

1. **Spec coverage:** 18/18 bug có task phụ trách (#1→T1, #2→T2, #3→T3, #4→T4, #5→T5, #6→T6, #7→T7, #8→T8, #9→T9, #10→T13, #11→T15, #12→T12, #13→T11+T12, #14→T10, #15→T14, #16→T11, #17→T11, #18→T12). Không gap.
2. **Step scan:** các bước quyết định đúng 1 việc; chỗ nào để implementer tự do (thân hàm `get_emails`, guard AliveGuard) đã ghi rõ ràng buộc + lý do. Warning clippy `voice.rs` có cảnh báo false-positive cfg-block + test hồi quy bắt buộc — đây là chỗ duy nhất `--fix` mù có thể phá.
3. **Type consistency:** `mark_email_read`, `apply_dismissed`, `fetch_raw_emails`, `summarize_emails`, `merge_summaries`, `validate_draft`, `parse_say_voices`, `voice_available`, `trim_keep_tail`, `should_announce`, `is_alive`, `alive: Arc<AtomicBool>` — tên + signature thống nhất giữa các task (T5 dùng `apply_dismissed`/`mark_email_read` của T1; T8 sửa hàm đã đổi tên ở T5; T10 test dùng `list_voices` có sẵn).
4. **Review Focus:** 5 mục đều gắn với test trong task sở hữu (T1, T5, T6, T10, T13).
5. **Proportion:** plan dài gấp ~3 lần spec (danh sách bug) — chấp nhận được vì spec là bảng 18 dòng, còn plan phải mang quyết định fix chi tiết; code blocks chỉ xuất hiện cho test + đoạn thuật toán merge/trim, phần còn lại là signature + hành vi.
