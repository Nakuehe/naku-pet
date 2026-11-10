# Naku Pet - Build Status

## ✅ macOS Build (Hoàn thành)
- **App**: `/Users/thanh./hermes/naku-pet/builds/macOS/Naku Pet.app`
- **Size**: 15.9 MB
- **Status**: ✅ Ready to use
- **DMG**: `builds/macOS/Naku Pet_0.1.0_aarch64.dmg` (5.5 MB)
- **Cách chạy**: 
  ```bash
  open /Users/thanh./hermes/naku-pet/builds/macOS/Naku\ Pet.app
  ```
  Hoặc double-click Naku Pet_0.1.0_aarch64.dmg trong Finder

## ❌ Windows Build (Không thể từ macOS)
- **Lý do**: Cần MSVC toolchain (chỉ có trên Windows)
- **Giải pháp**: 
  1. Chạy trên máy Windows: `cargo tauri build --target x86_64-pc-windows-msvc`
  2. Hoặc dùng CI/CD (GitHub Actions) để build cross-platform

## 📋 Setup (User cần làm)

### 1. Gmail API
1. Google Cloud Console → tạo project
2. Enable Gmail API
3. OAuth 2.0 Client ID (Desktop type)
4. Lấy refresh token
5. Nhập vào Settings của Naku Pet

### 2. OpenRouter API
1. openrouter.ai → tạo account
2. Tạo API key (sk-or-v1-...)
3. Nhập vào Settings

### 3. Test
1. Mở Naku Pet.app
2. Click ⚙ → Settings
3. Nhập API keys
4. Click "Test Connection"
5. Click vào pet để xem email

## 🎯 Next Steps
- [ ] Build Windows app (cần máy Windows)
- [ ] Tạo installer (.dmg cho macOS)
- [ ] Document hướng dẫn chi tiết
- [ ] Test đầy đủ các tính năng
