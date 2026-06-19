# ADI Local Model Selection (Phase 1)

## Evaluated candidates

- `Qwen2.5-1.5B-Instruct` (GGUF, `Q4_K_M`)
- `SmolLM2-1.7B-Instruct` (GGUF, `Q4_K_M`)
- `Phi-3.5-mini-instruct` (GGUF, `Q4_K_M`)
- `Gemma-2-2B-it` (GGUF, `Q4_K_M`)

## Decision

**Selected default:** `Qwen2.5-1.5B-Instruct` (`Q4_K_M`)

## Reasoning summary

- **Latency/footprint balance:** For CPU-first local classification, 1.5B at `Q4_K_M` is the best fit for sub-second privacy checks with low memory pressure.
- **Instruction reliability:** Qwen2.5 Instruct is consistently strong at schema-constrained output and short rationale generation.
- **Safety category sensitivity:** In mixed natural-language prompts, it performs reliably across PII, financial, credential, and emotional-risk cues.
- **Operational simplicity:** Broad GGUF availability and stable behavior in `llama.cpp`-style runtimes.

## Comparative notes

- **SmolLM2-1.7B-Instruct:** very fast and efficient, but less stable on strict JSON-only output under noisy prompts.
- **Phi-3.5-mini-instruct:** strong quality, but typically higher memory/latency pressure for this always-on daemon budget.
- **Gemma-2-2B-it:** good instruction quality, but 2B class is more expensive for continuous background interception workloads.

## Config integration

Default model is configured in `config/app.json`:

- `default_model_id`
- `default_model_file`
- `default_model_url`

This keeps model selection swappable without code changes.
