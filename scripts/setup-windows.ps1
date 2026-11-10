# Naku Pet - Windows Setup Script
# Run this in PowerShell as Administrator
# Usage: .\setup-windows.ps1

param(
    [switch]$SkipInstall,
    [string]$RepoUrl = "https://github.com/YOUR_USERNAME/naku-pet.git",
    [string]$InstallPath = "$env:USERPROFILE\hermes\naku-pet"
)

Write-Host "========================================" -ForegroundColor Cyan
Write-Host "  Naku Pet - Windows Setup" -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan
Write-Host ""

# Check if running as admin
$isAdmin = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host "⚠️  Please run as Administrator" -ForegroundColor Yellow
    exit 1
}

# ==========================================
# Step 1: Install Visual Studio Build Tools
# ==========================================
Write-Host "[1/5] Checking Visual Studio Build Tools..." -ForegroundColor Yellow

$vsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vsWhere) {
    $vsInfo = & $vsWhere -latest -products * -requires Microsoft.VisualStudio.Workload.VCTools -property installationPath
    if ($vsInfo) {
        Write-Host "✅ Visual Studio Build Tools found" -ForegroundColor Green
    } else {
        Write-Host "❌ Visual Studio Build Tools not found. Installing..." -ForegroundColor Red
        Write-Host "   Downloading installer..." -ForegroundColor Cyan
        
        $installerUrl = "https://visualstudio.microsoft.com/visual-cpp-build-tools/"
        Write-Host "   Please download and install from: $installerUrl" -ForegroundColor Yellow
        Write-Host "   Make sure to select 'Desktop development with C++' workload" -ForegroundColor Yellow
        Read-Host "   Press Enter when installation is complete"
        
        # Try to verify again
        $vsInfo = & $vsWhere -latest -products * -requires Microsoft.VisualStudio.Workload.VCTools -property installationPath
        if ($vsInfo) {
            Write-Host "✅ Visual Studio Build Tools installed" -ForegroundColor Green
        } else {
            Write-Host "❌ Failed to find Visual Studio Build Tools. Please install manually." -ForegroundColor Red
            exit 1
        }
    }
} else {
    Write-Host "❌ Visual Studio not detected. Please install from:" -ForegroundColor Red
    Write-Host "   https://visualstudio.microsoft.com/visual-cpp-build-tools/" -ForegroundColor Yellow
    Read-Host "   Press Enter when installation is complete"
    exit 1
}

# ==========================================
# Step 2: Install Git
# ==========================================
Write-Host "[2/5] Checking Git..." -ForegroundColor Yellow

if (Get-Command git -ErrorAction SilentlyContinue) {
    Write-Host "✅ Git found: $(git --version)" -ForegroundColor Green
} else {
    Write-Host "❌ Git not found. Installing..." -ForegroundColor Red
    Write-Host "   Downloading Git installer..." -ForegroundColor Cyan
    
    $gitInstaller = "$env:TEMP\git-installer.exe"
    Invoke-WebRequest -Uri "https://github.com/git-for-windows/git/releases/download/v2.47.0.windows.2/Git-2.47.0.2-64-bit.exe" -OutFile $gitInstaller -UseBasicParsing
    
    Write-Host "   Running Git installer..." -ForegroundColor Cyan
    Start-Process -FilePath $gitInstaller -ArgumentList "/S /D=C:\Program Files\Git" -Wait
    
    Remove-Item $gitInstaller -Force -ErrorAction SilentlyContinue
    
    # Add to PATH
    $env:Path += ";C:\Program Files\Git\cmd"
    [System.Environment]::SetEnvironmentVariable("Path", $env:Path, "User")
    
    Write-Host "✅ Git installed" -ForegroundColor Green
}

# ==========================================
# Step 3: Install Node.js
# ==========================================
Write-Host "[3/5] Checking Node.js..." -ForegroundColor Yellow

if (Get-Command node -ErrorAction SilentlyContinue) {
    $nodeVersion = node --version
    Write-Host "✅ Node.js found: $nodeVersion" -ForegroundColor Green
} else {
    Write-Host "❌ Node.js not found. Installing..." -ForegroundColor Red
    Write-Host "   Downloading Node.js LTS..." -ForegroundColor Cyan
    
    $nodeInstaller = "$env:TEMP\node-installer.exe"
    Invoke-WebRequest -Uri "https://nodejs.org/dist/v22.12.0/node-v22.12.0-x64.msi" -OutFile $nodeInstaller -UseBasicParsing
    
    Start-Process -FilePath msiexec -ArgumentList "/i `"$nodeInstaller`" /quiet /norestart" -Wait
    
    Remove-Item $nodeInstaller -Force -ErrorAction SilentlyContinue
    
    # Refresh PATH
    $env:Path = [System.Environment]::GetEnvironmentVariable("Path", "User") + ";" + [System.Environment]::GetEnvironmentVariable("Path", "Machine")
    
    Write-Host "✅ Node.js installed" -ForegroundColor Green
}

# ==========================================
# Step 4: Install Rust
# ==========================================
Write-Host "[4/5] Checking Rust..." -ForegroundColor Yellow

if (Get-Command rustc -ErrorAction SilentlyContinue) {
    $rustVersion = rustc --version
    Write-Host "✅ Rust found: $rustVersion" -ForegroundColor Green
} else {
    Write-Host "❌ Rust not found. Installing..." -ForegroundColor Red
    Write-Host "   Downloading Rust installer..." -ForegroundColor Cyan
    
    $rustInstaller = "$env:TEMP\rust-installer.exe"
    Invoke-WebRequest -Uri "https://win.rustup.rs/x86_64" -OutFile $rustInstaller -UseBasicParsing
    
    Write-Host "   Running Rust installer (default settings)..." -ForegroundColor Cyan
    Start-Process -FilePath $rustInstaller -ArgumentList "-y" -Wait
    
    Remove-Item $rustInstaller -Force -ErrorAction SilentlyContinue
    
    # Refresh PATH
    $env:Path = [System.Environment]::GetEnvironmentVariable("Path", "User") + ";" + [System.Environment]::GetEnvironmentVariable("Path", "Machine")
    
    Write-Host "✅ Rust installed" -ForegroundColor Green
}

# ==========================================
# Step 5: Clone, Build & Install
# ==========================================
Write-Host "[5/5] Building Naku Pet..." -ForegroundColor Yellow

if (-not $SkipInstall) {
    # Create directory
    New-Item -ItemType Directory -Force -Path $InstallPath | Out-Null
    Set-Location $InstallPath
    
    # Clone repo
    Write-Host "   Cloning repository..." -ForegroundColor Cyan
    git clone $RepoUrl . --depth 1
    
    Set-Location app/src-tauri
    
    # Install Tauri CLI
    Write-Host "   Installing Tauri CLI..." -ForegroundColor Cyan
    cargo install tauri-cli --version "^2"
    
    # Add Windows target
    Write-Host "   Adding Windows target..." -ForegroundColor Cyan
    rustup target add x86_64-pc-windows-msvc
    
    # Build
    Write-Host "   Building app..." -ForegroundColor Cyan
    cargo tauri build --target x86_64-pc-windows-msvc
    
    Write-Host ""
    Write-Host "========================================" -ForegroundColor Green
    Write-Host "  ✅ Naku Pet installed successfully!" -ForegroundColor Green
    Write-Host "========================================" -ForegroundColor Green
    Write-Host ""
    Write-Host "Installer location:" -ForegroundColor Cyan
    Write-Host "   target/release/bundle/nsis/Naku Pet_0.1.0_x64-setup.exe" -ForegroundColor White
    Write-Host ""
    Write-Host "To run the app:" -ForegroundColor Cyan
    Write-Host "   target\release\naku-pet.exe" -ForegroundColor White
    Write-Host ""
} else {
    Write-Host "✅ All prerequisites installed. Ready to build." -ForegroundColor Green
}
