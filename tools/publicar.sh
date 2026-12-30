#!/usr/bin/env bash
# What Cloudflare runs after each push to main: it publishes the test server, never the real one.
# The keys of the database are already in Cloudflare, so nothing here needs them.
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
rustup target add wasm32-unknown-unknown
if ! command -v worker-build >/dev/null; then
  cargo install --locked worker-build@0.10.0
fi

# If a test fails, the server that is already there stays.
cargo test --locked
npx --yes wrangler@4 deploy --env prueba "$@"
