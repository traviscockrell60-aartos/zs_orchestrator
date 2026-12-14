# ZeroStack Orchestrator (`zs_orchestrator` v2.0)

**Compiler-Gated, Red-Team Verified, Cryptographically Audited Autonomous Rust Engineering.**

`zs_orchestrator` is a zero-bloat, single-binary Rust orchestrator (`tokio`-only) that wraps local (`llama.cpp`, Ollama) and cloud LLMs (`OpenRouter`, `Anthropic`, `OpenAI`, `Gemini`) inside a deterministic **5-stage verification pipeline** (`PLAN -> REDTEAM -> CODE -> GATE -> AUDIT`).

## Architecture
1. **Stage 1 (Architect / Plan):** Generates public API signatures, invariants, and edge-case test plans statelessly.
2. **Stage 2.5 (Red-Team Test Lock):** Generates and locks `tests/zs_redteam.rs` before the coder sees the workspace.
3. **Stage 2 (Coder / Implement):** Runs in an isolated `git worktree` (`zs-iter-{N}`) with automatic ```rust stdout fallback extraction.
4. **Stage 3 (Policy + Compiler + Clippy Gate):** Enforces `unsafe_code = "forbid"`, locks `Cargo.toml` and `tests/zs_redteam.rs`, blocks `build.rs`/`.cargo/`, requires active `assert!` macros, and runs `cargo test` + `cargo clippy -- -D warnings`.
5. **Stage 4 (Adversarial Security Auditor):** Audits passing builds for `.unwrap()` panics, overflow, lock poisoning, and race conditions before requiring `VERDICT_APPROVED`.
6. **Provenance & CI Artifacts:** Fast-forward merges (`--ff-only`), appends a SHA-256 hash-chained receipt (`--verify-ledger`), and emits `zs_audit_bundle.json`.
