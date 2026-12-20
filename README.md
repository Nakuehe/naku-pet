# Naku Pet 🐾

A floating desktop pet agent that monitors your Gmail, summarizes emails, and drafts replies using AI (OpenRouter).

## Features

- **Floating Pet**: Always-on-top window that sits on your desktop
- **Email Monitoring**: Scans unread Gmail messages every minute
- **AI Summarization**: Uses OpenRouter to summarize emails and draft replies
- **One-Click Approval**: Approve or dismiss emails directly from the pet
- **Settings Window**: Configure API keys and preferences anytime

## Setup

### 1. Install Dependencies

```bash
# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"

# Install Tauri CLI
cargo install tauri-cli --version "^2"
```

### 2. Configure Gmail API

#### Step 1: Create Google Cloud Project
1. Go to [Google Cloud Console](https://console.cloud.google.com/)
2. Create a new project (or select existing)
3. Name it "Naku Pet" or similar

#### Step 2: Enable Gmail API
1. In the Cloud Console, go to **APIs & Services → Library**
2. Search for "Gmail API"
3. Click **Enable**

#### Step 3: Create OAuth 2.0 Credentials
1. Go to **APIs & Services → Credentials**
2. Click **+ CREATE CREDENTIALS → OAuth client ID**
3. Application type: **Desktop app**
4. Name: "Naku Pet"
5. Click **Create**
6. Download the JSON file (credentials.json)

#### Step 4: Configure OAuth Consent Screen
1. Go to **APIs & Services → OAuth consent screen**
2. User type: **External**
3. Fill in app name, user support email
4. Add scopes: `https://www.googleapis.com/auth/gmail.modify`
5. Add test users (your Gmail account)

#### Step 5: Get Refresh Token
```bash
# Install gcloud CLI
brew install google-cloud-sdk

# Authenticate
gcloud auth application-default login

# Get refresh token
gcloud auth print-refresh-token
```

Copy the refresh token - you'll need it for Naku Pet settings.

### 3. Get OpenRouter API Key

1. Go to [openrouter.ai](https://openrouter.ai/)
2. Sign up and create API key
3. Copy the key (starts with `sk-or-v1-...`)

### 4. Configure Naku Pet

#### Option A: Development (from source)
```bash
cd ~/hermes/naku-pet
cargo tauri dev
```

#### Option B: Production (from build)
```bash
cargo tauri build
# .app nằm ở target/release/bundle/macos/ — .dmg ở target/release/bundle/dmg/
open target/release/bundle/macos/Naku\ Pet.app
```

Windows: installer được GitHub Actions build tự động khi push — tải từ Releases.

#### Configure API Keys
1. Click the ⚙ button on the pet
2. Enter your API keys in the Settings window
3. Click "Test Connection" to verify

## Running the App

### Development
```bash
cd ~/hermes/naku-pet
cargo tauri dev
```

### Production Build (macOS)
```bash
cargo tauri build
```

### Production Build (Windows)
```bash
cargo tauri build --target x86_64-pc-windows-msvc
```

## Architecture

```
~/hermes/naku-pet/
├── Cargo.toml              # Workspace
├── core/                   # Business logic
│   └── src/lib.rs          # Gmail + OpenRouter integration
├── app/src-tauri/          # Desktop app
│   ├── src/
│   │   ├── main.rs         # Tauri entry point
│   │   ├── index.html      # Pet UI
│   │   └── settings.html   # Settings UI
│   ├── tauri.conf.json     # App config
│   └── icons/              # App icons
├── builds/                 # (local only — không track git) artifact build cũ
├── BUILD_STATUS.md         # Build status
├── TASKS.md                # Task list
└── README.md               # This file
```

## Config File

Settings are stored in:
- macOS: `~/Library/Application Support/naku-pet/config.json`
- Windows: `%APPDATA%\naku-pet\config.json`

## Troubleshooting

### Gmail API Error
- Ensure OAuth 2.0 credentials are correct
- Check that Gmail API is enabled
- Verify refresh token is valid

### OpenRouter Error
- Check API key is valid
- Ensure model name is correct (e.g., `qwen/qwen3-32b`)
- Check account balance

### Build Errors
- Update Rust: `rustup update`
- Clear cache: `cargo clean`
- Check Tauri CLI version: `cargo tauri --version`

## License

MIT
