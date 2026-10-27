# Stet 2

**A local writing assistant for Windows.** Select text in the app you're using, make a correction, and decide what to keep.

[![Download Stet](https://img.shields.io/badge/Download-Stet%20for%20Windows-e0ad78?style=for-the-badge&logo=windows&logoColor=16181b)](https://github.com/AmrZriek/Stet/releases/latest)

[All releases](https://github.com/AmrZriek/Stet/releases) · [Stet on Gumroad](https://amrzriek.gumroad.com/l/stet) · [Support on Ko-fi](https://ko-fi.com/amrzriek)

![Stet 2 review window showing a completed correction](assets/fresh/stet-v2-hero.png)

## Your words, with room to revise

Stet helps you correct and refine text without moving your writing into a separate document. Select a passage, press a shortcut, and review the result. You can keep an original word, edit a suggestion, copy the result, or replace the selection when the target is still valid.

The example below is a real correction made in Stet. The review window highlights the changes so you can see what happened before deciding what goes back.

![Before and after a real correction: spelling and agreement changes are highlighted](assets/fresh/stet-v2-before-after.png)

## Choose how much to change

![Stet's three correction strengths and four built-in templates](assets/fresh/stet-v2-writing-modes.png)

**Spelling Only** focuses on spelling and obvious typing errors. **Full Correction** also addresses grammar, punctuation, capitalization, and incorrect word use while aiming to preserve your phrasing. **Rewrite & Polish** gives the model more room to improve clarity and flow.

Templates handle more specific work: clean up dictation, turn prose into notes, edit existing notes, or adjust a message for a professional tone. You can edit the built-in instructions or create your own strengths and templates. Protected terms tell Stet which names and phrases to preserve.

![Stet writing settings with editable correction strengths](assets/screenshots/writing-settings-clean.jpg)

## Start writing

1. Download Stet from the [latest release](https://github.com/AmrZriek/Stet/releases/latest) and install or open the Windows build supplied there.
2. Open **Settings > Models**, choose a compatible local server and GGUF model, and load the model. Model and server downloads require a connection; correction runs through the local backend you select.
3. Select text in another application and press **F9** to open Review. Choose a strength or template and inspect the result.
4. Copy the corrected text, or choose **Replace selection** to send it back to the original target. Stet checks the captured target before attempting a replacement.

The screenshots use a separate test profile with custom shortcuts. The defaults are below; you can change them in **Settings > Shortcuts**.

| Shortcut | Action |
| --- | --- |
| **F9** | Open Review with Full Correction. |
| **F10** | Run Spelling Only in silent mode and copy an accepted result to the clipboard. |
| **Shift + F9** | Open Review with Rewrite & Polish. |

Silent mode copies the result rather than replacing the selection. It does not provide the same opportunity to inspect individual changes before copying, so review the result before using it.

## How Stet works

```mermaid
flowchart LR
    A[Select text] --> B[Capture selection]
    B --> C[Protect supported text and terms]
    C --> D[Local model]
    D --> E[Validate result]
    E --> F[Review changes]
    F --> G[Copy or replace selection]
```

Stet combines a Rust core, Windows integration, a desktop review window, and a compatible local model backend. The model's output still needs your judgment: it can miss an error or suggest a change you do not want. Stet may refuse a capture or replacement when it cannot establish a safe target.

The Review window also lets you ask about the selected text. Correction history is optional, and the model, writing instructions, shortcuts, and protected terms can be configured in Settings.

## Questions

**Does my writing leave my computer?**

Corrections use the local backend and model you select. Downloading models, checking for updates, or following external links can use the network. Review the configuration of any backend or service you choose.

**Does Stet use the clipboard?**

Stet uses native selection access where available and a guarded clipboard fallback where appropriate. Copying a result writes to the Windows clipboard; replacement can also involve clipboard handling. Stet attempts to preserve existing clipboard data during guarded operations, but clipboard behavior depends on the target application and Windows.

**Can I protect names, links, or formatting?**

Stet protects supported text patterns and lets you add protected terms. It validates protected content and can refuse an unsuitable result. Review the output, especially when your text contains important names, numbers, formatting, or technical content.

**Will it work in every application?**

Windows applications expose selections differently. Stet can refuse unsupported, protected, or uncertain targets instead of guessing. If replacement is unavailable, you can copy an accepted result and paste it yourself.

**What do I need?**

Stet runs on Windows 10 and 11. A compatible local server and GGUF model are needed for corrections; memory and storage requirements depend on the model and backend you choose. See the release notes for the build's installation and hardware details.

## The original Stet film

The [original Stet film](assets/legacy/v1/assets/img/stet_promo.mp4) and [earlier README and artwork](assets/legacy/v1/README.md) are preserved in the visual archive. They show the previous interface and its original features; the screenshots above show Stet 2.

## Building from source

Build on Windows with Rust and the dependencies required by Tauri:

```powershell
cargo build --release --workspace --locked
cargo test --workspace --locked
node crates/stet-desktop/web/tests/run.mjs
```

The desktop executable needs its UI Automation, clipboard, and update helpers alongside it. See the [desktop notes](crates/stet-desktop/README.md) for build and runtime details, and the [project documentation](docs/README.md) for development information.

## License

Stet is free software licensed under the [GNU General Public License v3.0](LICENSE).
