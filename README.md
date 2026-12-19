# Stet | local spelling, grammar and writing help for Windows

**Revise selected text in the app you are already using.** Stet runs a language model on your computer, highlights its edits, and lets you choose what goes back.

[Download for Windows](https://github.com/AmrZriek/Stet/releases) · [Gumroad](https://amrzriek.gumroad.com/l/stet) · [Support development](https://ko-fi.com/amrzriek)

![Stet Review showing red removals, green corrections and a blue manual edit](assets/fresh/stet-v2-review-preview.png)

*Review interface preview with synthetic example text: red marks removed text, green marks corrections, and blue marks a manual edit.*

Select a passage in a compatible Windows app and press **F9**. Review the proposed correction, keep individual original words, edit the result yourself, copy it, or replace the captured selection. Stet checks the original target before replacement and reports when it cannot complete or verify delivery.

Stet is useful for messages, emails, drafts, dictated text and Markdown notes. It is a local AI writing assistant: suggestions still need your judgment, especially for names, numbers, technical writing and anything consequential.

## Choose the edit you want

![Original and corrected writing side by side, with individual changes highlighted](assets/fresh/stet-v2-before-after.png)

*Illustrative before/after example with individual changes highlighted.*

| Mode or template | Intended result |
| --- | --- |
| **Spelling Only** | Correct typos and misspellings while keeping grammar and phrasing. Real-word mistakes can remain. |
| **Full Correction** | Fix spelling, grammar, punctuation, capitalization and incorrect word use with minimal rewriting. |
| **Rewrite & Polish** | Improve clarity and flow while preserving the message and tone. |
| **Dictation Cleanup** | Remove fillers, stutters and abandoned phrases, resolve spoken corrections, and add punctuation. It edits text you already dictated; Stet does not record or transcribe audio. |
| **Notes from Prose** | Turn a passage into concise Markdown bullet notes using the supplied facts. |
| **Edit Existing Notes** | Edit prose within existing notes while preserving supported headings, bullets, links, code and other protected structure. |
| **Professional Tone** | Make a draft clear, courteous and suitable for work while retaining the original sender, requests, deadlines and commitments. |

**The specialised templates remain experimental on small local models.** These are editing goals, not guarantees. A small local model can miss errors, over-edit, or misunderstand a correction. Review the output before using it. Built-in instructions are editable, and you can create custom strengths and templates, add an instruction for a run, and protect particular terms.

![Stet writing settings with editable correction strengths and instructions](assets/screenshots/writing-settings-clean.jpg)

![Animated interface previews of Stet Review and local model settings](assets/fresh/stet-v2-preview-tour.gif)

*An animated tour of the interface preview using synthetic data. [Capture details](assets/fresh/README.md).*

## See it in motion

[![Stet promo film title card](assets/promo-v2-integrated/stet-promo-v2-integrated-poster.webp)](assets/promo-v2-integrated/stet-promo-v2-integrated.mp4)

*37-second product film in Stet's dark palette ([MP4](assets/promo-v2-integrated/stet-promo-v2-integrated.mp4) · [WebM](assets/promo-v2-integrated/stet-promo-v2-integrated.webm)). Interface sequences are motion graphics built around two real, cursor-free captures from an earlier build. A [cream editorial cut](assets/promo-paper-v3/stet-promo-paper-v3.mp4) is also available.*

## Get started

1. Install the Windows x64 build from [Releases](https://github.com/AmrZriek/Stet/releases). Read the notes for that particular build: public downloads can predate the source shown here. Unsigned development installers may prompt Windows SmartScreen.
2. Open **Settings → Models**. Download a local server and the recommended **Ling 3.0 tiny** model (or **LFM3 1.7B** if you have lower VRAM), or choose compatible files already on disk. Downloads are checked against pinned sizes and SHA-256 hashes; you still need to load the model successfully.
3. Choose **CPU** or a compatible **NVIDIA CUDA** server, then select **Load model**. The CUDA download includes the separate runtime it requires. No paid inference account or API key is needed for local correction.
4. Select text in a compatible application and press **F9**. Inspect the result in Review, then copy it or choose **Replace selection**.

If the model stops during a correction, choose **Load model** in **Settings → Models**. Once it is ready, return to Review and choose **Rerun** to use the retained original. If an edit is refused, the dialog keeps your draft and shows the reason.

| Default shortcut | Action |
| --- | --- |
| **F9** | Full Correction in Review. |
| **F10** | Spelling Only in silent mode; applies the correction in place when verified (clipboard fallback only if replacement is refused before pasting). |
| **Shift + F9** | Rewrite & Polish in Review. |

Change shortcuts in **Settings → Shortcuts** if another app uses them. Silent mode applies a changed, admitted result in place through the same guarded replacement as Review's Replace selection, and reports success only after read-back verification. If the replacement is refused before anything is pasted, it copies the corrected text to the clipboard instead and says so; if a paste cannot be verified, it asks you to check the editor. An unchanged result reports "No changes found." and touches neither the document nor the clipboard. Silent mode is not semantic screening — it can still reword text — so check the result before sending or publishing it. Silent mode never offers Undo.

You can also ask questions about selected text in Chat. Chat is separate from correction and has no replace-selection action.

## Models and hardware

Stet is a **Windows 10/11 x64** desktop application built with Rust, Tauri and Microsoft Edge WebView2. A working WebView2 runtime, compatible local server, GGUF model, free disk space and enough memory are required. macOS, Linux and Windows on ARM are not qualified by the current Windows build.

The model catalog offers Ling 3.0 tiny Q4 (**5.34 GB**, first-run recommendation), LFM3 1.7B Q8 (**1.85 GB**, for lower VRAM), Qwen3.8 2B Q8 (**2.08 GB**) and Qwen3.8 4B Q4 (**2.78 GB**). Those are model download sizes, not RAM or VRAM requirements. Runtime memory also includes the context, working buffers and the rest of Windows. CPU inference is supported; a compatible NVIDIA GPU can speed up inference. Latency depends on your hardware, model, selection length and task.

Ling 3.0 tiny is the first-run recommendation for accuracy, while LFM3 1.7B is offered as a smaller option for low-VRAM hardware—neither is a claim that any local model is best at every task or language. Professional tone, dictation and note conversion need especially careful review; structural validation cannot check whether the model preserved every fact or speaker role. Choosing a model does not silently replace saved sampling settings. Existing model paths and custom instructions remain yours. Other GGUF files must pass the engine's metadata and chat-template compatibility checks; a GGUF extension alone does not establish compatibility.

The catalog in this source tree pins llama.cpp **b12359**. Backend and model licenses are separate from Stet's GPL license; Settings links to the relevant notices before download. See the [Ling 3.0 tiny model card](https://huggingface.co/bloomer010/Ling-3.0-tiny-GGUF), [LFM3 model card](https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF) and [pinned llama.cpp release](https://github.com/ggml-org/llama.cpp/releases/tag/b12359) for their upstream details.

## Privacy and local storage

Corrections run through a local model process communicating over authenticated loopback. Your selected text is sent to that local process. After the required files are downloaded, correction does not require an internet connection. Model downloads, release checks and links you open use the network.

Stet uses Windows selection access and, when appropriate, a guarded clipboard fallback. Copy writes to the Windows clipboard; replacement can also use it. Windows clipboard history, cloud clipboard synchronization and the target application's own syncing are outside Stet's control.

Settings, local history and logs live under `%LOCALAPPDATA%\Stet\V2`. **History can store original and corrected text.** Check its recording setting in History; disabling recording retains existing entries. Clearing History empties the active journal and keeps the previous journal as a local backup. Diagnostic recording is enabled by default with text redaction on. Turning redaction off allows diagnostic logs to retain text and requests. Inspect exports before sharing them. These local files are not an encrypted vault.

## What Stet can and cannot preserve

Stet protects supported Markdown/XML syntax, code, URLs, identifiers and your protected terms, then validates the completed result before making it eligible for replacement. Notes from Prose deliberately permits a new bullet layout; other editing modes aim to retain the existing layout. Protection checks cover structure and exact protected text, not the truth or meaning of every generated sentence.

- **Application support varies.** Some editors, remote sessions, elevated windows and protected fields cannot expose a reliable selection. Stet can refuse capture or replacement. Copy an accepted result and paste it yourself when available.
- **It edits selected text.** It does not edit an entire document silently, format a Word file, preserve arbitrary rich-text styling, process images, or act on commands found inside the selection. Important rich-text formatting can be lost when an application accepts plain text.
- **It is not a fact checker or a translation guarantee.** Multilingual text is supported by the selected model, with uneven quality. Protected terms help preserve exact names; other names, numbers, uncertainty and speaker roles still need review.
- **Long selections take longer.** Supported passages can be split into chunks. Context limits, indivisible spans, changed protected content, incomplete output or incompatible layout can cause a refusal. Refused output is not eligible for replacement.
- **Delivery depends on the target.** Switching windows, moving the selection or editing the document can invalidate the capture. Verification and undo depend on the application and current target state; do not assume a refused operation changed nothing unless the reported outcome says so.

For a problem report, include the Stet version, Windows version, target application, mode, model and displayed error. Prefer a short synthetic example over private writing. The [engineering status](docs/STATUS.md) links the latest verified build and remaining manual checks.

## Build from source

Build on Windows with the Rust MSVC toolchain, Visual Studio C++ build tools and the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows). The working toolchain used for this revision is:

```powershell
cargo +1.98.1-x86_64-pc-windows-msvc build --release --workspace --locked
cargo +1.98.1-x86_64-pc-windows-msvc test --workspace --locked
node --test crates/stet-desktop/web/tests/*.test.mjs
```

Keep `stet-v2-uia.exe`, `stet-v2-clipboard.exe` and `stet-v2-update.exe` beside `stet-v2-desktop.exe`. Models and inference servers are acquired separately. See the [desktop development notes](crates/stet-desktop/README.md), [packaging guide](tools/packaging/README.md), [native integration notes](crates/stet-native/README.md) and [project context](context.md).

For local build identity, test scope and repository navigation, start with the [engineering guide](docs/README.md).

## Earlier Stet

The [original film](assets/legacy/v1/assets/img/stet_promo.mp4), [animated demo](assets/legacy/v1/assets/img/stet_showcase.gif) and [original README](assets/legacy/v1/README.md) show the original Stet. Their interface and implementation differ from the current build; they are retained as an archive.

## License

Stet is free software under the [GNU General Public License v3.0](LICENSE). Third-party models and inference runtimes retain their own licenses.
