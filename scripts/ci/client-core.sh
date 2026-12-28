#!/usr/bin/env bash
set -euo pipefail

cargo +1.100.1 fmt --check --manifest-path client/core/Cargo.toml
cargo +1.100.1 clippy --locked --manifest-path client/core/Cargo.toml --target-dir target --all-targets -- -D warnings
cargo +1.100.1 test --locked --manifest-path client/core/Cargo.toml --target-dir target

# The built-in extensions own these tests. A path dependency does not run them.
cargo +1.100.1 fmt --check --manifest-path extensions/tasks/board/Cargo.toml
cargo +1.100.1 fmt --check --manifest-path extensions/team-planner/Cargo.toml
for package in extensions/tasks/board extensions/team-planner; do
  cargo +1.100.1 clippy --locked --manifest-path "$package/Cargo.toml" --target-dir target --all-targets -- -D warnings
  cargo +1.100.1 test --locked --manifest-path "$package/Cargo.toml" --target-dir target
done
