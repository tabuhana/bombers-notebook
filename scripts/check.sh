#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Or the tests could be given the user's own notes and apps.
unset BOMBERS_HOME TATL_HOME LINK_HOME

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
