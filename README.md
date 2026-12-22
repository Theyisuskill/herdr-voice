# Herdr Voice 3.0

[Guía completa en español](README.es.md) · English

Local dictation for Herdr App on Linux. Click **Dictate**, wait for the timer, speak, then click **Stop**. Herdr Voice uses bracketed paste in the original local terminal without submitting. A changed or unsupported target falls back to the clipboard and session history.

## Build and deploy

Use stable Rust, Cargo, C/C++, CMake, make, pkg-config, libclang, ALSA development files and, for Vulkan, Vulkan development files and glslc. Run Herdr App with a status block, hc, wl-copy, notify-send, user systemd and an idle Voxtype service. Voxtype 1.1.1 was tested. Place ggml-large-v3-turbo.bin, ggml-small.bin and ggml-silero-vad.bin under ~/.local/share/voxtype/models/.

```sh
cargo build --locked --release --features vulkan
target/release/dictado-control install  # fresh installation
# For an existing managed v2 or v3 installation, use this instead
target/release/dictado-control upgrade
dictado-control check
dictado-control diagnose
```

Omit the Vulkan feature for CPU builds. For Voxtype alone, select it first and build with --no-default-features. Rebuild after UI changes as the mod is embedded. Use `dictado-control rollback` to undo an upgrade or `dictado-control uninstall` to remove managed files and restore unmodified settings. Models, preferences and private backups are retained. Python v2 files are kept for compatibility tests.

## Using the menu

- **Voice** selects Natural, Code, Prompt or Docs. Code skips vocabulary casing. Enable spoken breaks and say “dictation new line” or “dictation new paragraph”. Spanish commands and examples are in the [Spanish guide](README.es.md).
- **History** compares raw and formatted text. Try a replacement against an original and explicitly confirm to save it. Copy with current settings does not change stored versions.
- **Dictionaries** edits shared and profile terms. Bind a profile to the active space when saving, or set the default. Common vocabulary and speech language changes restart Voxtype.
- **Settings** chooses the engine, language and retention. New installs default to Voxtype. The Rust engine adds pause, input level, per-space recognition prompts, a rolling Small preview and final transcription using the selected model. The five-minute cap excludes pauses. Preview text is never pasted.
- Optional suggestions use a locally installed Ollama model through curl to 127.0.0.1:11434. Leave the model blank to disable. Request a suggestion from History, then copy or discard it.

The plugin stores up to ten original and formatted texts under the private user runtime directory. Selecting last-only removes previous items. Clearing does not erase external clipboard history. No recorded audio is saved. Explicitly saved rules persist. Review technical commands before submitting.

## Verification

```sh
cargo test --locked --release --features vulkan
python3 -m unittest discover -s tests -v
herdr-app check mods/dictado
```

The release binary enables the isolated Python lifecycle tests. The ignored native paste test requires a dedicated HC_SESSION starting with hvtest and HV_TEST_TERMINAL set to a disposable receiver.

Run `python3 tests/virtual_voice.py` with espeak-ng, FFmpeg, the three models and a native release build for an end-to-end check using a synthetic ALSA input and a simulated clipboard.
