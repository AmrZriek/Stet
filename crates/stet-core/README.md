# Stet Core (`stet-core`)

Pure logic engine for text protection, Markdown/prose parsing, syntax signature verification, chunking, and layout invariance in Stet.

## Architecture & Responsibilities

`stet-core` enforces strict invariants on text corrections proposed by language models before changes are admitted back into documents or displayed in the review interface:
- **Protected Elements**: Identifies, isolates, and protects sensitive spans (code blocks, inline code, URLs, emails, XML/HTML tags, protected terms, equations, and control tokens) so that language models cannot alter or corrupt them.
- **Syntax Signatures**: Emits and verifies syntax delimiter structures (Markdown emphasis, headers, links, lists, blockquotes) to guarantee that the underlying markup hierarchy is preserved across corrections.
- **Layout Invariance (`break_runs`)**: Tracks line break and paragraph run counts to ensure the model does not drop paragraphs, merge structural blocks, or alter line structure unexpectedly.
- **Reconstruction & Diffing**: Safely reconstructs the final text from the model's output, validating masked placeholders and computing fine-grained token diffs for interactive review.

## Admission Invariants & Relaxations

To ensure high correction admission rates without sacrificing document safety:
1. **Paragraph Blank-Line Normalization (`break_runs`)**:
   Consecutive runs of blank lines greater than 2 are clamped to 2 (`count.min(2)`). This accommodates language models that normalize multiple empty lines (e.g., reducing `\n\n\n` to `\n\n`) between paragraphs, preventing spurious `LayoutMismatch` errors while strictly enforcing that:
   - Paragraph deletions (dropping a paragraph) remain refused.
   - Paragraph merging (collapsing paragraph separation to a single newline or space) remains refused.
   - Single line breaks and multiline structure within paragraphs remain preserved.
2. **Prose Punctuation Delimiter Trimming (`signature_token`)**:
   Leading and trailing prose punctuation marks (`,`, `.`, `!`, `?`, `;`, `:`, `'`, `"`, `’`, `‘`, `”`, `“`) are trimmed from non-HTML/entity Markdown delimiter signature tokens, while preserving a leading `!` when followed by `[` (`![`) so Markdown image syntax (`![alt](url)`, `![alt][ref]`) is never conflated with link syntax (`[alt](url)`, `[alt][ref]`). This ensures that punctuation corrections adjacent to Markdown tags (e.g. converting `*word*,` to `*word,*` or adjusting quotation marks) do not corrupt the syntax signature or cause false `SyntaxMismatch` rejections while still refusing link-to-image and image-to-link mutations.

## Test Suites & Adversarial Verification

- **Unit & Integration Tests**: Core unit and integration tests in `crates/stet-core/tests/protection.rs` (alongside `correction.rs`, `instructions.rs`, `stream_preview.rs`, and `tasks.rs`).
- **Permanent Challenger Stress Suite (`crates/stet-core/tests/challenger_stress.rs`)**:
  Adversarial stress regression suite testing:
  - Paragraph deletion rejection (dropping first, middle, or last paragraph, including leading-paragraph drops).
  - Paragraph collapse rejection (merging to single newline or space).
  - Extreme newline count normalization (10+ blank lines normalized down to 2 or 3 admitted; collapsing to 1 refused).
  - Markdown delimiter signature resilience across bold, italic, backtick code spans, and links with adjacent punctuation adjustments, plus rejection of unauthorized `~bold~` delimiter injection (`SyntaxMismatch`) and link-vs-image (`[...]` vs `![...]`) marker mutations.
