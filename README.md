# XKLD Vocab Dojo (Standalone Desktop App)

Cross-platform (**Windows & macOS**) background trainer built with **Rust + Tauri v2 + React/TypeScript** using the Dong Du Japanese vocabulary dataset (Lessons 1–7).

## How the 5-Minute Scheduler Works

1. When you launch the app, an always-on-top mini Dojo popup opens immediately with your first word.
2. While the card is open, the countdown is **paused** — take your time reading, listening, or peeking at the details.
3. Once you **finish the card** (answer correctly, click **Done**, click **Hide**, or close the window with `X`):
   - The window hides cleanly into the System Tray (Windows) / Menu Bar (macOS).
   - Rust starts a **5-minute (300s) countdown from that moment**.
4. When 5 minutes elapse, the window pops back up in the center of your screen with the next word.

## Features

- **System Tray / Menu Bar controls**: `Show Card Now`, `Pause / Resume Schedule`, interval presets (`5m`, `10m`, `15m`, `30m`, `10s Test`), and `Quit`.
- **Minimalist Dojo Card**: Equal-sized Hiragana & Kanji (`2.2rem`, Hiragana bold primary), no Romaji distraction on the front, click card to reveal full details (Vietnamese, English, Hán-Việt, Notes).
- **3x Auto-Pronunciation**: Speaks each new Japanese word 3 times (`ja-JP`, toggleable).
- **Spaced Re-queue**: Missed words are automatically re-inserted a few cards later.
- **Keyboard Shortcuts**: `1–4` select answer, `Space` toggle word details, `R` replay 3x audio, `Esc` hide & start countdown.

## Prerequisites

- **Node.js** `>= 20`
- **Rust** (`rustup` stable toolchain + `cargo`)
- **Windows**: Microsoft Edge WebView2 Runtime (built into Windows 10/11) and Visual Studio C++ Build Tools
- **macOS**: Xcode Command Line Tools (`xcode-select --install`)

## Development & Build

```bash
# Install frontend packages
npm install

# Run desktop app in development mode
npm run tauri dev

# Build production installer (.msi / .exe on Windows, .dmg / .app on macOS)
npm run tauri build
```
