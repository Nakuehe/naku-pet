# 🪟 Naku Pet - Windows Installer

## 🚀 Cách 1: GitHub Actions (Tự động - Khuyên dùng)

### Bước 1: Push code lên GitHub
```bash
cd ~/hermes/naku-pet
git add .
git commit -m "Update installer config"
git push
```

### Bước 2: Chạy workflow
1. Go to: https://github.com/Nakuehe/naku-pet/actions
2. Click **"Build & Release Naku Pet (Windows)"**
3. Click **"Run workflow"** → Run

### Bước 3: Download installer
- Đợi 10-15 phút build xong
- Vào **Releases**: https://github.com/Nakuehe/naku-pet/releases
- Download `Naku Pet_<version>_x64-setup.exe` (ví dụ `Naku Pet_0.1.4_x64-setup.exe` — theo version trong Release hiện hành)

### Bước 4: Install trên Windows
1. Double-click file `.exe`
2. Installer tự động cài vào `C:\Program Files\Naku Pet\`
3. Tạo shortcut trên Desktop & Start Menu
4. Mở app → Click ⚙ → Nhập API keys

## 📋 Setup API Keys (bắt buộc)

### Gmail API
1. Google Cloud Console → tạo project
2. Enable Gmail API
3. OAuth 2.0 Client ID (Desktop type)
4. Lấy refresh token

### OpenRouter API
1. openrouter.ai → tạo account
2. Tạo API key (sk-or-v1-...)

## 📁 Cấu trúc sau khi cài

```
C:\Program Files\Naku Pet\
├── naku-pet.exe          ← App executable
├── resources/            ← App resources
├── uninstall.exe         ← Uninstaller
```

## ❓ Troubleshooting

| Lỗi | Cách fix |
|-----|----------|
| "WebView2 not found" | Download: https://developer.microsoft.com/en-us/microsoft-edge/webview2/ |
| "MSVC not found" | Cài Visual Studio Build Tools |
| "Gmail API error" | Kiểm tra OAuth credentials |
| "OpenRouter error" | Kiểm tra API key |
