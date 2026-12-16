# ZeroStack Orchestrator (`zs_orchestrator`)

[![ZeroStack Verification Gate](https://github.com/traviscockrell60-aartos/zs_orchestrator/actions/workflows/zerostack-verify.yml/badge.svg)](https://github.com/traviscockrell60-aartos/zs_orchestrator/actions/workflows/zerostack-verify.yml)

An asynchronous Rust autonomous code-synthesis, verification, and cryptographic receipt orchestrator built on **Tokio**, enforcing **`#![forbid(unsafe_code)]`**, automated `clippy` / `cargo test` validation loops, and append-only **SHA-256 ledger receipts** (`zs_verified_ledger.jsonl`).

---

## Why This Matters

Autonomous LLM code generation fails in production when unverified outputs are written directly to disk without compiler checks, lint gates, or tamper-evident audit trails. `zs_orchestrator` solves this with a deterministic Rust control loop:

- **Memory-Safe Execution (`#![forbid(unsafe_code)]`):** Enforces zero `unsafe` blocks across both the orchestrator and synthesized target crates, compiled with `opt-level = 3`.
- **Plan -> Code -> Audit -> Verify Pipeline:** Separates model routing (`--provider`, `--plan-model`, `--code-model`, `--audit-model`) from deterministic Rust compiler, `clippy`, and `cargo test` gates (`--max-iters`, `--step-timeout-secs`).
- **Tamper-Evident SHA-256 Ledger (`--ledger-path`, `--verify-ledger`):** Records every verified iteration and cryptographic receipt to an append-only JSONL ledger for reproducible auditing.
- **Containerized & Edge-Ready:** Ships with a multi-stage `rust:1.85-slim-bookworm` `Dockerfile` (non-root `zerostack` user) and runs natively across `x86_64` servers and `aarch64` Linux/Termux environments.

---

## Architecture Overview

```text
zs_orchestrator/
├── src/
│   └── main.rs             # Tokio async orchestrator, CLI parser, & SHA-256 ledger verifier
├── zs_ring_buffer/
│   ├── Cargo.toml          # Target verification workspace crate
│   └── src/lib.rs          # Synthesized bounded ring-buffer library target
├── bench/
│   └── run_bench.sh        # Automated 5-task benchmark harness (ring_buffer, lru_cache, etc.)
├── Dockerfile              # Multi-stage non-root Rust 1.85 production container
├── BENCHMARK_REPORT.md     # Empirical latency, test-pass, and SHA-256 receipt report
├── Cargo.toml              # Release-optimized crate manifest (tokio, opt-level = 3)
└── .github/workflows/      # Automated CI verification pipeline (zerostack-verify.yml)
```

---

## Quick Start

### 1. Clone & Build in Release Mode
```bash
git clone https://github.com/traviscockrell60-aartos/zs_orchestrator.git
cd zs_orchestrator
cargo build --release
```

### 2. Run an Autonomous Synthesis & Verification Loop
```bash
./target/release/zs_orchestrator \
  --repo-dir ./zs_ring_buffer \
  --provider llamacpp \
  --code-model local-model \
  --max-iters 3 \
  --step-timeout-secs 180 \
  --ledger-path ./zs_verified_ledger.jsonl
```

### 3. Verify the Cryptographic Ledger
```bash
./target/release/zs_orchestrator --verify-ledger --ledger-path ./zs_verified_ledger.jsonl
```

### 4. Run the Empirical Benchmark Suite
```bash
bash ./bench/run_bench.sh
```

### 5. Run via Docker
```bash
docker build -t zs_orchestrator .
docker run --rm zs_orchestrator
```
