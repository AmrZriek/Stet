# Stet

Stet is a local-first writing assistant for Windows. Select text in another app, review the suggested changes, and decide what to keep before putting the result back.

[![Download latest release](https://img.shields.io/badge/Download-latest%20release-557B99?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/AmrZriek/Stet/releases/latest)

**The latest public release is Stet v1.5.0.** The screenshots and features below show the V2 build currently in development; V2 has not been published yet.

## Review your writing

![Stet's review window, showing correction strengths and templates](assets/screenshots/review.jpg)

This capture uses a separate test instance with no model selected; its shortcuts are unavailable while the main app is running.

Stet gives you a place to review a correction before copying it or replacing the selected text. Choose between spelling, full correction, and rewrite modes, or use a template for dictation, notes, and professional tone.

## Make it yours

![Stet's writing settings, showing configurable correction strengths](assets/screenshots/writing-settings.jpg)

- **Local models:** choose a compatible local backend and GGUF model.
- **Your workflow:** customize correction instructions, templates, shortcuts, and protected terms.
- **Review and chat:** inspect proposed changes or ask about the selected text with a local model.
- **Optional history:** choose whether Stet keeps a history of your corrections.

## Using the V2 build

1. Choose a local server and model in **Settings → Models**, then load the model.
2. Select text in another application and use the review shortcut. The default is **F9**.
3. Review the result, then copy it or choose **Replace selection**. Stet checks that the target is still valid before attempting replacement.

V2 is still being qualified, so behavior may vary across applications and Windows configurations.

## Building from source

Build on Windows with Rust and the dependencies required by Tauri:

```powershell
cargo build --release --workspace --locked
cargo test --workspace --locked
node crates/stet-desktop/web/tests/run.mjs
```

The desktop executable needs its UI Automation, clipboard, and update helpers alongside it. See the [desktop notes](crates/stet-desktop/README.md) for build and runtime details. The [project documentation](docs/README.md) and [current status](docs/STATUS.md) cover development and outstanding verification.

## License

Stet is licensed under [GPL-3.0](LICENSE).
