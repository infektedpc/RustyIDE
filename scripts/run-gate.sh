#!/usr/bin/env bash
# RustIDE gate: tests + clippy + fmt. Run from the workspace root.
set -e
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

echo "=== cargo test --workspace ==="
cargo test --workspace
echo "=== cargo clippy --workspace --all-targets ==="
cargo clippy --workspace --all-targets -- -D warnings
echo "=== cargo fmt --check ==="
cargo fmt --check
echo "=== cargo check --workspace ==="
cargo check --workspace
echo "GATE GREEN"
