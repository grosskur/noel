# Development commands for gmacs. Run `just` to list them.
# See docs/design.md §25.

set positional-arguments

# List recipes.
default:
    @just --list

# Build all crates.
build:
    cargo build --workspace

# Run gmacs, passing arguments through: `just run +12 src/main.rs`.
run *args:
    cargo run -p gmacs -- "$@"

# Run all tests.
test:
    cargo test --workspace

# Format all code. `just fmt --check` checks without changing files.
fmt *args:
    cargo fmt --all "$@"

# Check formatting without changing files.
fmt-check:
    cargo fmt --all --check

# Run clippy with warnings as errors.
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Fail if gmacs-core depends on termina (design §7).
layering:
    #!/usr/bin/env bash
    set -euo pipefail
    if cargo tree -p gmacs-core -e normal --prefix none | grep -q '^termina '; then
        echo "error: gmacs-core must not depend on termina" >&2
        exit 1
    fi

# Everything that must pass before a commit.
check: fmt-check lint layering test

# Run benchmarks.
bench:
    cargo bench --workspace

# Download the Emacs source pinned in third_party/emacs-version.txt.
fetch-emacs dest="third_party/emacs":
    #!/usr/bin/env bash
    set -euo pipefail
    dest={{ quote(dest) }}
    if [ -e "$dest" ]; then
        echo "$dest already exists; remove it first to fetch again" >&2
        exit 1
    fi
    rev=$(tr -d '[:space:]' < third_party/emacs-version.txt)
    tmp=$(mktemp -d "$dest.tmp.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    curl -fsSL "https://github.com/emacs-mirror/emacs/archive/$rev.tar.gz" \
        | tar -xz -C "$tmp" --strip-components=1
    mv "$tmp" "$dest"
    trap - EXIT
    echo "Fetched Emacs $rev into $dest"
