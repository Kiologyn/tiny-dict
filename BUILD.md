## Windows x64

Use stable Rust (MSVC), Visual Studio C++ Build Tools, Windows SDK, Git, Windows PowerShell and Inno Setup 6 or 7 with Russian language support.

- `.\models.ps1` downloads and verifies the pinned model bundle.
- `cargo test --locked` runs unit tests without desktop interaction.
- `.\test-speech.ps1` also tests the real engine using installed en-US and ru-RU Windows desktop voices. The generated PCM files are local test fixtures.
- `cargo clippy --locked --all-targets -- -D warnings` and `cargo fmt --check` check the source.
- `.\package.ps1` builds the portable and setup packages in `dist`. For manual builds copy the three `.gz` files next to `tiny-dict.exe`. `python assets.py` regenerates `mic.ico`.

Before release, manually verify F13 down/up, Escape, re-dictation, selection changes, password refusal, cursor restoration, DPI changes and device disconnects. Check Notepad, browser fields, Telegram and the intended IDE. Do not test with sensitive content.
