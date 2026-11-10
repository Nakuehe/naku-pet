# 🪟 Naku Pet - Windows Client

## 📦 Cài đặt (2 cách)

### Cách 1: Tự build trên máy Windows (khuyên dùng)

1. **Chạy PowerShell as Administrator**:
   ```powershell
   cd C:\Users\YOUR_NAME\hermes\naku-pet
   .\scripts\setup-windows.ps1
   ```

2. **Script sẽ tự động**:
   - ✅ Cài Visual Studio Build Tools
   - ✅ Cài Git
   - ✅ Cài Node.js
   - ✅ Cài Rust
   - ✅ Clone repo
   - ✅ Build app Windows

3. **Installer nằm ở**:
   ```
   app\src-tauri\target\release\bundle\nsis\Naku Pet_0.1.0_x64-setup.exe
   ```

### Cách 2: CI/CD tự động (GitHub Actions)

1. Fork repo này
2. Go to **Actions** tab
3. Click **Build Naku Pet (Windows)**
4. Đợi 10-15 phút build xong
5. Download artifact từ job

## 🔧 Yêu cầu hệ thống Windows

- Windows 10/11 (64-bit)
- 4GB RAM tối thiểu
- 10GB dung lượng đĩa
- Internet (để download dependencies)

## 📁 Cấu trúc project

```
naku-pet/
├── scripts/
│   └── setup-windows.ps1   ← Script cài đặt Windows
├── .github/
│   └── workflows/
│       └── build-windows.yml ← CI/CD config
├── app/
│   └── src-tauri/          ← Source code Tauri
├── core/                   ← Business logic (Gmail, AI)
└── README.md
```

## 🚀 Chạy app sau khi build

```powershell
# Run directly
app\src-tauri\target\release\naku-pet.exe

# Or install via NSIS installer
# Download from: target\release\bundle\nsis\Naku Pet_0.1.0_x64-setup.exe
```

## ❓ Troubleshooting

### Lỗi: "Unable to read current working directory"
- Chạy PowerShell as Administrator
- Hoặc chạy: `Set-Location C:\` trước khi build

### Lỗi: "MSVC compiler not found"
- Cài Visual Studio Build Tools
- Chọn workload "Desktop development with C++"

### Lỗi: "tauri-cli not found"
- Chạy: `cargo install tauri-cli --version "^2"`

### Lỗi: "WebView2 not installed"
- Download WebView2: https://developer.microsoft.com/en-us/microsoft-edge/webview2/

## 📋 Setup Gmail API (bắt buộc)

1. Google Cloud Console → tạo project
2. Enable Gmail API
3. OAuth 2.0 Client ID (Desktop type)
4. Lấy refresh token
5. Nhập vào Settings của Naku Pet

## 📋 Setup OpenRouter API

1. openrouter.ai → tạo account
2. Tạo API key (sk-or-v1-...)
3. Nhập vào Settings
