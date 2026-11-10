# Naku Pet - macOS Build Tasks

## ✅ Đã xong
- [x] Setup Rust + Tauri CLI
- [x] Tạo project structure (workspace: core + app)
- [x] Pet UI (floating window, transparent, always-on-top)
- [x] Settings window (OpenRouter + Gmail API config)
- [x] Gmail API integration (OAuth2, fetch unread)
- [x] OpenRouter AI (summarize + draft reply)
- [x] Tauri commands (get_emails, approve, deny, settings)
- [x] cargo build ✅
- [x] cargo test ✅ (1 test pass)
- [x] macOS build ✅ → `builds/macOS/Naku Pet.app` (15.9 MB)
- [x] Tạo DMG installer → `builds/macOS/Naku Pet_0.1.0_aarch64.dmg` (5.5 MB)

## 🔧 Đang làm - Fix macOS Bundle

### Task 1: Fix icon.icns (block bundle)
- [ ] Tạo icon.icns từ PNG (dùng sips hoặc iconutil)
- [ ] Hoặc tạo .icns hợp lệ bằng tool
- [ ] Re-run `cargo tauri build`

### Task 2: Build macOS app
- [ ] `cargo tauri build` → tạo Naku Pet.app
- [ ] Kiểm tra app chạy được
- [ ] Test các tính năng:
  - [ ] Pet hiển thị trên desktop
  - [ ] Settings mở được
  - [ ] Save settings hoạt động
  - [ ] Test connection hoạt động

### Task 3: Build Windows app (x86_64)
- [ ] Cài MSVC toolchain
- [ ] `cargo tauri build --target x86_64-pc-windows-msvc`
- [ ] Kiểm tra .exe hoạt động

### Task 4: Finalize
- [ ] Tạo installer (dmg trên macOS, exe/msi trên Windows)
- [ ] Update README với hướng dẫn setup chi tiết
- [ ] Commit code

## 📋 Setup Gmail API (cần user làm)
1. Google Cloud Console → tạo project
2. Enable Gmail API
3. Tạo OAuth 2.0 Client ID (Desktop)
4. Download credentials.json
5. Lấy refresh token
6. Nhập vào Settings của Naku Pet

## 📋 Setup OpenRouter (cần user làm)
1. openrouter.ai → tạo account
2. Tạo API key (sk-or-v1-...)
3. Nhập vào Settings

## 🎯 Ưu tiên
1. Fix icon.icns → build macOS ✅
2. Build Windows ✅
3. Test đầy đủ
4. Document hướng dẫn
