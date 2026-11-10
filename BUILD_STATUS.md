# Naku Pet - Build Status

## ✅ macOS Build (arm64 / Apple Silicon)
- **App**: `builds/macOS/Naku Pet.app` (16.1 MB)
- **DMG**: `builds/macOS/Naku Pet_0.1.0_aarch64.dmg` (4.9 MB)
- **Built**: Nov 11 2026 — includes all critical bug fixes
  (Gmail fetch pipeline, reply-to-sender, approve flow, live settings,
  capabilities file, config path: `~/Library/Application Support/naku-pet/config.json`)
- **Signing**: ad-hoc (unsigned). Opens locally without warning;
  if shared with others, macOS Gatekeeper requires right-click → Open
- **Cách chạy**:
  ```bash
  open builds/macOS/Naku\ Pet.app
  ```
  Hoặc double-click `Naku Pet_0.1.0_aarch64.dmg` trong Finder

## ⚠️ Known limitations (not yet fixed)
- `cargo tauri dev` shows a blank page (`devUrl` points at a non-existent dev server) — use the built app instead
- "Test Connection" only checks that fields are non-empty (no network call)
- Facebook/TikTok: announce-only via notification emails; replying to FB/TikTok directly is not possible via official APIs

## ❌ Windows Build
- Workflow exists: `.github/workflows/build-windows.yml` (builds on GitHub Actions, uploads `.exe` to Releases)
- Known issue: workflow globs artifacts from `target/release/bundle/nsis/` but targeted builds land
  in `target/x86_64-pc-windows-msvc/release/bundle/nsis/` — release upload step finds no files (needs fix)

## 📋 Setup (User cần làm)
1. Open Settings (⚙ on the pet)
2. Gmail API: Client ID + Client Secret + Refresh token (Google Cloud Console, OAuth Desktop)
3. OpenRouter key (`sk-or-v1-...`)
4. Save → keys apply immediately, no restart needed
5. Click the pet to scan unread mail; Approve sends the AI draft as a threaded reply

## 🎯 Next Steps
- [ ] Real beta feedback (gmail configured, real reply test)
- [ ] Fix dev mode (remove `devUrl`) and Windows workflow artifact path
- [ ] Code signing + notarization for macOS distribution
