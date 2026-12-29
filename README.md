# Stet: Offline AI Spelling, Grammar & Writing Assistant for Windows and macOS

**Fix spelling, grammar, and clarity in any app—completely offline.** Select text anywhere, press **F9** (`fn+F9` on MacBook), review every word-level change in a clean diff, and replace it in place. No cloud account, no subscription, and no API key.

<p>
  <a href="https://github.com/AmrZriek/Stet/releases/latest/download/Stet-2.0.0-Windows-x64.exe">
    <img src="https://img.shields.io/badge/Download%20for%20Windows-v2.0.0%20x64-0078D4?style=for-the-badge&logo=windows&logoColor=white" alt="Download Stet v2.0.0 for Windows (x64)" />
  </a>
  <a href="https://github.com/AmrZriek/Stet/releases/latest/download/Stet-macos.dmg">
    <img src="https://img.shields.io/badge/Download%20for%20macOS-v2.0.0%20Apple%20Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="Download Stet v2.0.0 for macOS (Apple Silicon)" />
  </a>
</p>

[All Releases & Checksums (v2.0.0)](https://github.com/AmrZriek/Stet/releases/tag/v2.0.0) · [Gumroad](https://amrzriek.gumroad.com/l/stet) · [Support Development](https://ko-fi.com/amrzriek)

![Stet Review floating beside a Markdown editor, preserving headings, inline code, and URLs while highlighting word-level corrections in red, green, and blue](assets/readme/stet-in-context-editor.png)

*Word-level review right over your editor: removals in red, suggestions in green, and your own manual edits in blue—while Markdown headings, inline code, and URLs stay intact.*

## Demo

[![Stet demo: selecting text in Google Docs, pressing F9, reviewing word-level changes, and replacing in place while preserving italics, bold, and line spacing](assets/readme/stet-demo.gif)](assets/readme/stet-demo.mp4)

*Select text in Google Docs, press **F9**, inspect the word-level diff, and replace in place with formatting intact. Click the preview to view the full-resolution MP4 (`20s`).*

## Why Stet

- **Works where you already write:** Fix emails, chat messages, documents, dictated drafts, and Markdown notes without copying and pasting into a browser tab.
- **100% local and private:** Your text is processed by a local language model on your own computer. Once a model is downloaded, Stet works with no internet connection.
- **You control every word:** Keep individual original words, edit any suggestion directly, protect terms you never want changed, or replace the entire selection with one click.
- **Preserves code and structure:** Protects inline code, URLs, Markdown syntax, and your custom protected terms so technical writing doesn't get mangled.

## Private by design

![Stet local-first architecture showing selected text moving over 127.0.0.1 loopback to local llama-server with cloud AI APIs never contacted](assets/readme/stet-local-architecture.svg)

Selected text only ever talks to your local model server over authenticated `127.0.0.1` loopback. Stet uses the network only when you explicitly download a model/server or check for updates.

- **Minimal permissions:** On Windows, Stet uses standard UI Automation with a guarded clipboard fallback. On macOS, it asks for **Accessibility** only—no Screen Recording, Input Monitoring, Automation, or Full Disk Access.
- **Local storage you control:** Settings and optional correction history stay on your computer (`%LOCALAPPDATA%\Stet\V2` on Windows, `~/Library/Application Support/Stet/V2` on macOS). History recording can be toggled or cleared anytime, and diagnostic text redaction is on by default.

## Editing modes and custom templates

Pick a built-in strength or writing template—or edit any prompt, add your own custom modes, and save protected terms (brand names, technical jargon, people's names) that Stet will never alter.

| Mode or template | What it does |
| --- | --- |
| **Spelling Only** | Fixes typos and misspellings while keeping your grammar and phrasing untouched. |
| **Full Correction** | Fixes spelling, grammar, punctuation, capitalization, and wrong words with minimal rewriting. |
| **Rewrite & Polish** | Improves clarity and flow while keeping your meaning and tone. |
| **Dictation Cleanup** | Cleans up fillers, stutters, and spoken self-corrections in text you already dictated, adding punctuation. |
| **Notes from Prose** | Turns a passage into concise Markdown bullet notes from the facts in your selection. |
| **Edit Existing Notes** | Polishes prose inside Markdown notes while keeping headings, bullets, links, and code intact. |
| **Professional Tone** | Makes a draft clear and courteous for work while preserving names, requests, and deadlines. |

![Stet writing settings showing editable correction strengths, templates, and custom instructions](assets/readme/stet-writing-settings.jpg)

## Download (v2.0.0)

| Platform | Download | Notes |
| --- | --- | --- |
| **Windows 10/11 (x64)** | [Stet v2.0.0 (Windows x64)](https://github.com/AmrZriek/Stet/releases/latest/download/Stet-2.0.0-Windows-x64.exe) | Click **More info → Run anyway** if Windows SmartScreen prompts. |
| **macOS 13+ (Apple Silicon)** | [Stet-macos.dmg](https://github.com/AmrZriek/Stet/releases/latest/download/Stet-macos.dmg) | Ad-hoc signed, not notarized — on first launch open the app once, then **System Settings** → **Privacy & Security** → **Open Anyway** if Gatekeeper warns. |

Alternate archives and SHA-256 checksums are attached to the [v2.0.0 GitHub Release](https://github.com/AmrZriek/Stet/releases/tag/v2.0.0) (also available on [Gumroad](https://amrzriek.gumroad.com/l/stet)).

## Quick start and shortcuts

1. **Install Stet** using the download buttons above (or from [GitHub Releases](https://github.com/AmrZriek/Stet/releases/tag/v2.0.0) / [Gumroad](https://amrzriek.gumroad.com/l/stet)).
   - *Windows:* Run the **Stet v2.0.0** installer. (Open-source builds without a paid code-signing certificate may trigger a Windows SmartScreen prompt—click **More info → Run anyway**.)
   - *macOS:* Open `Stet-macos.dmg`, drag Stet to **Applications**, and on first launch open the app once, then **System Settings** → **Privacy & Security** → **Open Anyway** if macOS Gatekeeper warns.
2. **Download a local model** in **Settings → Models**. Pick the recommended **StetLM 1.7B** model and the local inference server (`CPU` or `NVIDIA CUDA` on Windows; `Apple Metal` is selected automatically on Apple Silicon Macs). Downloads are checksum-verified automatically.
3. **Grant Accessibility on macOS** when prompted (**System Settings → Privacy & Security → Accessibility**).
4. **Select text in any app and press F9** (or **fn+F9** on a MacBook keyboard). Review the diff, then click **Replace selection** or copy the result.

![Stet default global shortcuts: F9 for Review, F10 for Silent, and Shift+F9 for Rewrite on Windows and macOS](assets/readme/stet-shortcuts-bar.svg)

All shortcuts can be rebound in **Settings → Shortcuts**.

- **Silent mode (`F10` / `fn+F10`)** runs Spelling Only without opening a popup and replaces your text in place when verified (falling back to the clipboard if the app blocks direct replacement, or doing nothing when no typos are found).
- **Ask about this text (Chat)** lets you ask quick questions about your selected passage locally without touching your document.

## Local models and system requirements

- **Supported platforms:** **Windows 10/11 (x64)** and **macOS 13+ (Apple Silicon)**. *(Linux, Intel Macs, and Windows on ARM are not supported.)*
- **Custom fine-tuned default — StetLM 1.7B (optional):**
  Stet ships with one-click downloads for **StetLM 1.7B**, a custom fine-tuned model optimized specifically for Stet's proofreading and editing instructions. It is the smallest, lightest, and fastest ready-to-use option:
  - **StetLM 1.7B UD-Q4_K_XL** *(recommended)* — `~1.7 GB` total download (model + built-in DFlash2 speculative-decoding drafter for faster local generation).
  - **StetLM 1.7B Q8_0** *(higher precision)* — `~2.2 GB` total download (model + DFlash2 drafter).
- **Use any compatible local model:** StetLM is **not mandatory**—you can point Stet at any compatible `.gguf` model already on your computer (and run on CPU, NVIDIA CUDA on Windows, or Apple Metal on macOS). Larger general-purpose models work well when you have the RAM/VRAM; very small general models tend to struggle with Stet's strict editing instructions, which is why the fine-tuned `StetLM 1.7B` exists.

![Stet Settings Models screen showing StetLM 1.7B UD-Q4_K_XL and local llama-server ready](assets/readme/stet-models-dflash2.png)

Upstream model and runtime licenses remain separate from Stet's GPL license and are linked directly inside Settings before download: [StetLM-1.7B-GGUF](https://huggingface.co/AmrZriek/StetLM-1.7B-GGUF) · [LFM3-1.7B-GGUF](https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF) · [LFM3-1.7B-DFlash2-GGUF](https://huggingface.co/LiquidAI/LFM3-1.7B-DFlash2-GGUF) · [llama.cpp](https://github.com/ggml-org/llama.cpp).

## Good to know

- **Small local models still need a quick glance.** Stet runs a compact 1.7B model on your device so it stays fast and private—always review names, numbers, and important messages before sending.
- **Plain-text selection editing.** Stet edits the text you highlight rather than rewriting whole files; rich-text styling inside a selection can be flattened if the target app accepts plain-text paste.
- **Guarded replacement.** If you switch windows or move the selection mid-run, or if an app restricts direct replacement, Stet won't blindly overwrite your work—you can always copy the result with one click.
- **Signed macOS updates.** On macOS, **Settings → About & Diagnostics → Check for updates** verifies release updates against Stet's pinned Ed25519 key and keeps the previous version for rollback.

## Build from source

**Windows (x64):** requires Rust (`1.98.1`), Visual Studio C++ Build Tools, and the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows):

```powershell
cargo build --release --workspace --locked
cargo test --workspace --locked
node crates/stet-desktop/web/tests/run.mjs
```

Keep `stet-v2-uia.exe`, `stet-v2-clipboard.exe`, and `stet-v2-update.exe` beside `stet-v2-desktop.exe`.

**macOS (Apple Silicon):** requires Xcode Command Line Tools and Rust (`1.98.1`):

```sh
cargo build --release --locked -p stet-v2-desktop -p stet-v2-update
cargo test -p stet-v2-desktop --locked
node crates/stet-desktop/web/tests/run.mjs
tools/packaging/build-macos.sh
```

## License

Stet is free, open-source software licensed under the [GNU General Public License v3.0](LICENSE). Third-party models and inference runtimes retain their respective licenses.
