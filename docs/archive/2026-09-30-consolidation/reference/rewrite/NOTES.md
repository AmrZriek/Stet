# Rewrite Notes & Backlog

Notes captured during review for the Stet V2 rewrite.

## Settings & Prompt Transparency
- **Full LLM surface exposure in Settings**: Every piece of text, system prompt, template, wrapper, and token exposed to the LLM must be visible in the settings panel.
- **Clutter reduction & verification**: Keeps hidden/hardcoded token clutter out of the core pipeline and guarantees the pipeline operates strictly as intended.
- **Full user modifiability**: The user must be able to inspect and modify all LLM prompts, wrappers, and token templates directly in the settings UI.

## Startup Mechanism
- **Revisit startup architecture**: Review whether the startup mechanism was adequately addressed in the V2 rewrite plan / specs.
- **Define behavior**: Clarify daemon boot, broker initialization, autostart/tray lifecycle, and lazy vs eager initialization of inference backends.
