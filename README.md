# XKLD Vocab Dojo (Standalone Desktop App)

A lightweight **pure-Rust + Tauri v2** desktop scheduler & system tray app (Windows & macOS) powered by dedicated PC views in `xkld-website` (`/?mode=popup` and `/?mode=config`) and persisted in `config.toml`.

## Architecture

- **`xkld-website`** provides:
  - `/?mode=popup`: Compact, focused flashcard/dojo popup UI for PC.
  - `/?mode=config`: Dedicated config page to choose which lessons, quiz mode, frequency, and audio/theme settings to use.
- **`xkld-standalone-app`** (this repo) provides:
  - `config.toml` storage (auto-created in the OS app config directory, e.g. `%APPDATA%\com.khai.xkld-standalone-app\config.toml` on Windows or `~/Library/Application Support/com.khai.xkld-standalone-app/config.toml` on macOS).
  - System Tray / Menu Bar controls (`Show Flashcard Now`, `Configure Flashcard...`, `Pause Schedule`, `Quit`).
  - Post-completion countdown scheduler: waits while the card is open, then hides to tray after you finish/close a card and counts down `interval_secs` (default `300s` = 5 minutes) before popping up again.

## Default `config.toml`

```toml
site_url = "http://localhost:5173"
lessons = [1, 2, 3, 4, 5, 6, 7]
interval_secs = 300
quiz_mode = "ja_to_vi"
auto_speak = true
sound_effects = true
theme = "zen-light"
```

## How to Run

1. Start `xkld-website`:
   ```powershell
   cd ..\xkld-website
   npm run dev
   ```

2. Launch the Rust desktop app:
   ```powershell
   cd src-tauri
   cargo run
   ```
   *(Or build a release binary with `cargo build --release`.)*
