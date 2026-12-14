# syntax=docker/dockerfile:1.7
FROM rust:1.85-slim-bookworm AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
RUN cargo build --release --locked 2>/dev/null || cargo build --release

FROM rust:1.85-slim-bookworm AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates git \
    && rustup component add clippy rustfmt \
    && rm -rf /var/lib/apt/lists/*
RUN useradd -m -u 10001 zerostack
USER zerostack
WORKDIR /workspace
COPY --from=builder /build/target/release/zs_orchestrator /usr/local/bin/zs_orchestrator
ENV ZS_PROVIDER="llamacpp" ZS_MODEL="local-model" ZS_LEDGER_PATH="/workspace/zs_verified_ledger.jsonl"
ENTRYPOINT ["/usr/local/bin/zs_orchestrator"]
CMD ["--verify-ledger"]
