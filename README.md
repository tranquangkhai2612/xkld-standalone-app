# XKLD Vocab Dojo (Standalone Desktop Wrapper)

A lightweight **pure-Rust + Tauri v2** desktop scheduler & system tray wrapper (Windows & macOS) for **`xkld-website`** (`http://localhost:5173`).

Instead of duplicating UI or vocabulary JSON files, this app opens your existing `xkld-website` right after launch and manages the 5-minute popup schedule from the System Tray / Menu Bar.

## How It Works

1. Start `xkld-website` locally:
   ```powershell
   cd ..\xkld-website
   npm run dev
   ```
   *(Vite serves on `http://localhost:5173`.)*

2. Start this Rust desktop wrapper:
   ```powershell
   cd src-tauri
   cargo run
   ```
   *(Or build a release binary with `cargo build --release`.)*

3. **5-Minute Post-Completion Loop**:
   - On launch, the app connects to `http://localhost:5173` (or waits on a clean launcher screen until `localhost:5173` is up) and shows your `xkld-website` Dojo window on top.
   - When you answer a card correctly in Practice Dojo (or click **Done (Hide 5m)** or close the window with `X`), the window hides to the system tray and starts a **5-minute countdown**.
   - When the 5 minutes end, the window pops back up with the next word.

## System Tray / Menu Bar Controls

- **Show Card Now**: Opens and focuses the window immediately.
- **Reload Website (`localhost:5173`)**: Navigates back to `http://localhost:5173`.
- **Pause / Resume Schedule**: Pauses or resumes the countdown.
- **Interval Presets**: `5 min (Default)`, `10 min`, `15 min`, `30 min`, `10 sec (Test)`.
- **Quit**: Exits the background app cleanly.

## Prerequisites

- **Rust** (`rustup` stable toolchain + `cargo`)
- **Windows**: Microsoft Edge WebView2 Runtime (built into Windows 10/11) and Visual Studio C++ Build Tools
- **macOS**: Xcode Command Line Tools (`xcode-select --install`)
