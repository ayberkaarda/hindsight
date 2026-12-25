set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# List the available recipes.
default:
    @just --list

# Install the pinned UI packages.
setup:
    pnpm --dir ui install --frozen-lockfile

# Everything CI runs.
check: ui rust types-check shipped deny e2e

# Format, lint and test the Rust workspace.
rust: _frontend
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked

# Type-check, lint and test the UI.
ui:
    pnpm --dir ui types
    pnpm --dir ui lint
    pnpm --dir ui test

# Write the TypeScript types generated from Rust.
types:
    node ui/scripts/types.mjs --write

# Fail if the generated TypeScript types are stale.
types-check:
    node ui/scripts/types.mjs

# Fail if a comparison runtime reaches the shipped executable.
shipped:
    node ui/scripts/shipped.mjs

# Licences, advisories and sources.
deny:
    cargo deny --locked check

# Browser tests against the real executable, headless.
e2e: _frontend
    cargo build --locked -p hs-cli
    pnpm --dir ui e2e

_frontend:
    pnpm --dir ui build
