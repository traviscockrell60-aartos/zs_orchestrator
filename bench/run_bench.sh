#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$ROOT_DIR/target/release/zs_orchestrator"
RUN_ID="$(date -u +%Y%m%dT%H%M%SZ)"
OUT_DIR="$ROOT_DIR/bench_runs/$RUN_ID"
LEDGER="$OUT_DIR/bench_ledger.jsonl"
REPORT="$ROOT_DIR/BENCHMARK_REPORT.md"

MAX_ITERS="${BENCH_MAX_ITERS:-3}"
STEP_TIMEOUT="${BENCH_STEP_TIMEOUT:-180}"
PROVIDER="${ZS_PROVIDER:-llamacpp}"
MODEL="${ZS_MODEL:-local-model}"

[[ -x "$BIN" ]] || (cd "$ROOT_DIR" && cargo build --release)
mkdir -p "$OUT_DIR"

TASKS=(
  "ring_buffer|Implement a thread-safe BoundedBuffer<T> in src/lib.rs with new(capacity), push(val) -> Result<(), T>, pop() -> Option<T>, len(), capacity(), and unit tests."
  "lru_cache|Implement a bounded LruCache<K: Eq + std::hash::Hash + Clone, V> in src/lib.rs with new(cap), get(&mut self, k: &K) -> Option<&V>, put(&mut self, k: K, v: V), len(), and unit tests."
  "rate_limiter|Implement a thread-safe TokenBucket in src/lib.rs with new(capacity: u64, refill_per_sec: u64), try_acquire(&self, tokens: u64, now_ms: u64) -> bool, available(&self, now_ms: u64) -> u64, and unit tests."
  "kv_wal_parser|Implement a panic-free framing codec in src/lib.rs with encode_frame(payload: &[u8]) -> Vec<u8> (u32 big-endian len + FNV-1a u32 checksum + payload) and decode_frame(buf: &[u8]) -> Result<(&[u8], &[u8]), &'static str>, plus unit tests."
  "circuit_breaker|Implement a CircuitBreaker in src/lib.rs with states Closed, Open, HalfOpen, new(failure_threshold: u32, reset_timeout_ms: u64), allow_request(&mut self, now_ms: u64) -> bool, record_success(&mut self), record_failure(&mut self, now_ms: u64), and unit tests."
)

PASSED=0
TOTAL=${#TASKS[@]}
TESTS_SUM=0
SECS_SUM=0

cat << HDR > "$REPORT"
# ZeroStack v2.0 Empirical Benchmark Report

- **Timestamp (UTC):** $RUN_ID
- **Provider / Model:** \`$PROVIDER\` / \`$MODEL\`
- **Max Iters:** $MAX_ITERS | **Timeout:** ${STEP_TIMEOUT}s

| Task | Status | Latency | Active Tests | Commit | SHA-256 Receipt |
| :--- | :--- | :--- | :--- | :--- | :--- |
HDR

for entry in "${TASKS[@]}"; do
  NAME="${entry%%|*}"
  PROMPT="${entry#*|}"
  WS="$OUT_DIR/$NAME"
  echo ">>> Running Benchmark Task: $NAME"
  T0=$(date +%s)
  set +e
  ZS_LEDGER_PATH="$LEDGER" "$BIN" -w "$WS" -n "$MAX_ITERS" --step-timeout "$STEP_TIMEOUT" -t "$PROMPT" > "$OUT_DIR/${NAME}.log" 2>&1
  RC=$?
  set -e
  ELAPSED=$(( $(date +%s) - T0 ))
  SECS_SUM=$((SECS_SUM + ELAPSED))

  if [[ $RC -eq 0 && -f "$WS/zs_audit_bundle.json" ]]; then
    PASSED=$((PASSED + 1))
    TESTS=$(grep -o '"passed_tests":[0-9]*' "$WS/zs_audit_bundle.json" | cut -d: -f2)
    COMMIT=$(grep -o '"commit":"[^"]*"' "$WS/zs_audit_bundle.json" | cut -d'"' -f4 | head -c 7)
    HASH=$(grep -o '"ledger_entry_hash":"[^"]*"' "$WS/zs_audit_bundle.json" | cut -d'"' -f4 | head -c 12)
    TESTS_SUM=$((TESTS_SUM + ${TESTS:-0}))
    echo "    PASS (${ELAPSED}s, tests=${TESTS})"
    echo "| \`$NAME\` | PASS | ${ELAPSED}s | ${TESTS} | \`${COMMIT}\` | \`${HASH}...\` |" >> "$REPORT"
  else
    echo "    FAIL (${ELAPSED}s — see $OUT_DIR/${NAME}.log)"
    echo "| \`$NAME\` | FAIL | ${ELAPSED}s | 0 | — | — |" >> "$REPORT"
  fi
done

CHAIN="NO_RECEIPTS"
if [[ -f "$LEDGER" ]]; then
  if ZS_LEDGER_PATH="$LEDGER" "$BIN" --verify-ledger >/dev/null 2>&1; then
    CHAIN="VERIFIED ($(wc -l < "$LEDGER" | tr -d ' ') receipts intact)"
  else
    CHAIN="TAMPER_ERROR"
  fi
fi

RATE=$(( (PASSED * 100) / TOTAL ))
printf "\n## Summary\n- **Verified Pass Rate:** **%d/%d (%d%%)**\n- **Total Passing Tests:** **%d**\n- **Total Runtime:** **%ds**\n- **Ledger Status:** **%s**\n" \
  "$PASSED" "$TOTAL" "$RATE" "$TESTS_SUM" "$SECS_SUM" "$CHAIN" >> "$REPORT"
echo "DONE: ${PASSED}/${TOTAL} (${RATE}%) | Ledger: $CHAIN | Report: $REPORT"
