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
1. **Line-Break Reconciliation & Paragraph Safety (`reconcile_body_breaks`, `break_runs`)**:
   Blank-line density drift between matching separator runs (e.g., `\n` <-> `\n\n` or 3+ blank lines) is normalized back to the original document's exact separator bytes instead of being rejected as `LayoutMismatch`. Benign intra-paragraph or fused-list break insertions are admitted preserving the original CRLF/LF line-ending style when all protected markers remain intact and length bounds hold, and `markdown_spans` keeps leading `\n` before list/quote/heading markers literal. Strict refusals remain for:
   - Paragraph deletions (dropping a paragraph or producing fewer separator runs than the original).
   - Paragraph collapses (merging distinct blocks into one unbroken line).
   - Restructuring hallucinations (adding blank-line splits, Markdown block prefixes, or conversational preambles).
2. **Syntax & Prose Punctuation Verification (`signature_token`, `syntax_signature_matches`)**:
   Leading and trailing prose punctuation marks (`,`, `.`, `!`, `?`, `;`, `:`, `'`, `"`, `’`, `‘`, `”`, `“`, `(`, `)`, `—`, `–`, `…`) are trimmed from non-HTML/entity Markdown delimiter signature tokens while preserving leading `![` image prefixes so links and images stay distinct. `xml_spans` / `xml_signature` admit unspaced prose comparisons (`a<b`) while checking real XML/HTML tags and entities, and `syntax_signature_matches` admits newly exposed ordered-list numbers already within source occurrence budget while refusing invented list numbers, unauthorized `~bold~` delimiter injection, and link-vs-image mutations.

## Test Suites & Adversarial Verification

- **Unit & Integration Tests**: Core unit and integration tests in `crates/stet-core/tests/protection.rs` (alongside `correction.rs`, `instructions.rs`, `stream_preview.rs`, and `tasks.rs`).
- **Permanent Challenger Stress Suite (`crates/stet-core/tests/challenger_stress.rs`)**:
  Adversarial stress regression suite testing:
  - Paragraph deletion rejection (dropping first, middle, or last paragraph, including leading-paragraph drops).
  - Paragraph collapse rejection (fewer separator runs / merging blocks into an unbroken line) and restructuring/preamble refusal.
  - Blank-line density reconciliation (`\n` <-> `\n\n` and 10+ blank lines restored to original separator bytes), fused-list break admission, and BOM + trailing-whitespace reconstruction safety.
  - Markdown/XML delimiter signature resilience across bold, italic, backtick code spans, links, prose comparisons (`a<b`), and adjacent punctuation adjustments, plus rejection of unauthorized `~bold~` delimiter injection (`SyntaxMismatch`), invented list markers, and link-vs-image (`[...]` vs `![...]`) marker mutations.
