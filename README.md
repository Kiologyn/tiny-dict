# TinyDict

[По-русски](README.ru.md)

Hold a key to dictate into a Windows text field using local TinyASR models. The caret follows the words as you speak. Release the key to select the entire phrase, ready for replacement.

## Get started

1. On Windows 10 or 11 x64, run `TinyDict-Setup-x64.exe` or extract the entire portable ZIP to a writable folder and launch `tiny-dict.exe`. Look for the microphone in the notification area.
2. Click the tray icon for settings (in Russian). Set a microphone, language and key. To change the shortcut, click **F13**, press the new key and click **Сохранить**.
3. Focus an editable field. Hold **F13**, speak, then release. Press **Right** to keep the selection's text and continue typing. Press **Esc** during dictation to cancel.

For Bloody mice, map one button to **F13 down on press, F13 up on release**. Avoid repeating macros. For **Ctrl + Right Alt**, press Ctrl first and release both between recordings. TinyDict logically releases Ctrl before typing to allow live updates. On some layouts AltGr acts like this shortcut. Other modifier shortcuts defer insertion until release.

A red microphone explains why dictation stopped. Amber indicates final insertion only. When live updates are enabled but the field cannot expose its selection, the draft appears beside the pointer.

## Features and limits

- **Offline speech:** Russian by default, English, Ukrainian or detection from the first two seconds. One language per recording.
- **Live selection:** editors exposing a single accessible text range can show updates. Other recognized fields receive one final insertion. Turn off live updates in settings if the editor changes the selection itself. Test in an empty document first.
- **Microphone cursor:** the fill follows your voice. The animation temporarily replaces the standard arrow, text and link cursors system-wide, then reloads your Windows cursor scheme. Custom application cursors can behave differently. Disable the effect in settings if needed.
- **Privacy:** no audio files, clipboard access, telemetry or network requests during dictation. The global keyboard hook detects shortcuts and editing interruptions. TinyDict checks Windows accessibility information for password fields, focus and selection changes. Avoid sensitive fields and elevated windows.
- **Settings:** portable builds save `settings.toml` beside the executable. Installed builds use `%APPDATA%\TinyDict`. Right-click the tray icon and choose **Выход** to quit.

Early build. Input compatibility varies by editor; complex selections, line breaks and emoji may affect selection or cancellation. If focus changes or you start typing, the last draft may remain. Use a single key for live updates. Capture stops after ten minutes even if Windows misses the key release.

Built with [TinyASR](https://github.com/dkaraush/tinyasr) and [Silero VAD](https://github.com/snakers4/silero-vad). See [NOTICE](NOTICE).
