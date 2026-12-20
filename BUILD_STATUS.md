# Naku Pet - Build Status

## Trạng thái hiện tại (2026-12-20)
- Source code: **v0.1.4** — đã xong toàn bộ bug-fix batch từ audit 2026-12-20
  (18 findings: 12 fix code/UI/voice + CI + version + repo cleanup).
  Chi tiết: `docs/superpowers/plans/2026-12-20-naku-pet-bugfix.md` + git log
  (15 commits từ c67d89c) + `BUGFIX_REPORT.txt`.
- Quality gate: 18 unit tests xanh, clippy 0 warning, actionlint sạch.
- `builds/macOS/` nay là **local-only** (không track git nữa). App + DMG hiện
  diện là bundle CŨ 0.1.3 (built Nov 11 2026). Muốn build lại 0.1.4:
  `cargo tauri build` → output ở `target/release/bundle/macos|dmg/`.

## ✅ Đã sửa trong batch 2026-12-20
- **Email**: Dismiss thật sự ẩn email (dismissed set + best-effort mark-as-read);
  một message/email lỗi không còn giết cả đợt quét; chặn Approve draft rỗng.
- **UI**: click đầu tiên vào pet mở panel; status message Settings hiện lại
  sau auto-hide.
- **Chi phí API**: summary cache theo id email + filter chạy trước AI — poll
  60s không còn gọi OpenRouter summarize lại toàn bộ thư unread.
- **Voice/audio**: bộ đếm TTS "email mới" luôn sync; voice không tồn tại fallback
  giọng mặc định thay vì im lặng; buffer audio hết leak (~230MB/giờ khi nghe);
  `set_listening` báo lỗi rõ khi audio thread chết/thiếu micro.
- **Dev mode**: `cargo tauri dev` hết blank page (bỏ `devUrl` trỏ localhost:1420).
- **Windows CI**: release idempotent (xoá tag cũ trước khi tạo), tên installer
  trong release body theo version động, `action-gh-release@v2`.
- **Repo/versions**: đồng bộ 0.1.4 (Cargo workspace + tauri.conf); xoá file chết
  (src/main.rs, installer.nsi, assets/ gốc); untrack `builds/`; clippy 0 warning.

## ⚠️ Known limitations (còn mở)
- "Test Connection" chỉ check fields non-empty (chưa có network call thật).
- Facebook/TikTok: announce-only qua email thông báo; không thể reply trực tiếp
  FB/TikTok qua API chính thức.
- macOS bundle ad-hoc signed (unsigned): mở local OK; share người khác cần
  Gatekeeper right-click → Open. Chưa code signing + notarization.
- Windows CI chưa chạy end-to-end sau khi sửa — verify ở lần push main/master
  kế tiếp (hoặc workflow_dispatch).
- QA thủ công một số mục còn chờ user (xem BUGFIX_REPORT.txt mục IV).

## 📋 Setup (User cần làm)
1. Open Settings (⚙ on the pet)
2. Gmail API: Client ID + Client Secret + Refresh token (Google Cloud Console, OAuth Desktop)
3. OpenRouter key (`sk-or-v1-...`)
4. Save → keys apply immediately, no restart needed
5. Click the pet to scan unread mail; Approve sends the AI draft as a threaded reply

## 🎯 Next Steps
- [ ] Real beta feedback (gmail configured, real reply test)
- [ ] Push lên GitHub → verify Windows CI + Release end-to-end
- [ ] Build lại macOS bundle 0.1.4 (`cargo tauri build`) nếu phát hành
- [ ] Code signing + notarization for macOS distribution
- [ ] Voice dropdown trong Settings (hàm `list_voices` còn trong core; command
      `get_voices` đã gỡ trong batch này — wire lại nếu cần)
- [ ] macOS CI/release workflow (hiện chỉ có Windows)
