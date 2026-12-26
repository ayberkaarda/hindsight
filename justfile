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
rust: _frontend testsuite guests
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked

# Type-check, lint and test the UI.
ui:
    pnpm --dir ui types
    pnpm --dir ui lint
    pnpm --dir ui test

# Download the official WebAssembly test suite at a pinned commit.
testsuite:
    node scripts/fetch-testsuite.mjs

# Run the official test suite and write its report.
testsuite-report $UPDATE_REPORT="1": testsuite
    cargo test --locked -p hs-vm --test spec

# Compile the example programs to WebAssembly.
guests:
    cargo fmt --manifest-path guests/rust/Cargo.toml --check
    cargo build --manifest-path guests/rust/Cargo.toml --release --target wasm32-wasip1 --locked
    cargo build --manifest-path guests/rust/Cargo.toml --bin shapes --bin corners --target wasm32-wasip1 --locked
    node scripts/build-c-guests.mjs

# Compare random programs with Wasmtime for the given number of seconds.
diff seconds="60":
    cargo run --release --locked -p hs-diff -- {{seconds}}

# Write the TypeScript types generated from Rust.
types:
    node ui/scripts/types.mjs --write

# Fail if the generated TypeScript types are stale.
types-check:
    node ui/scripts/types.mjs

# Fail if a comparison runtime reaches the shipped executable.
shipped:
    node ui/scripts/shipped.mjs

# Build the archive for this system and the editor extension into target/package.
package: _frontend guests
    node scripts/package.mjs

# Licences, advisories and sources.
deny:
    cargo deny --locked check

# Browser tests against the real executable, headless.
e2e: _frontend
    cargo build --locked -p hs-cli
    pnpm --dir ui e2e

_frontend:
    pnpm --dir ui build
