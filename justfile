# Development commands for noel. Run `just` to list them.
# See docs/design.md §25.

set positional-arguments

# List recipes.
default:
    @just --list

# Build all crates.
build:
    cargo build --workspace

# Build a stripped release binary and its debug info into target/dist.
dist:
    #!/usr/bin/env bash
    set -euo pipefail
    CARGO_PROFILE_RELEASE_DEBUG=true cargo build --release --locked --bin noel
    mkdir -p target/dist
    case "$(uname -s)" in
        Darwin)
            xcrun dsymutil target/release/noel -o target/dist/noel.dSYM
            xcrun strip -o target/dist/noel target/release/noel
            ;;
        *)
            objcopy --only-keep-debug target/release/noel target/dist/noel.debug
            objcopy --strip-all target/release/noel target/dist/noel
            objcopy --add-gnu-debuglink=target/dist/noel.debug target/dist/noel
            ;;
    esac

# The tools that build the Debian and RPM packages.
cargo_deb := "3.8.0"
cargo_generate_rpm := "0.21.1"

# Install a pinned cargo tool into target/tools if it isn't there.
_cargo-tool name version:
    #!/usr/bin/env bash
    set -euo pipefail
    tools=$PWD/target/tools
    name={{ quote(name) }}
    want={{ quote(version) }}
    if ! [ -x "$tools/bin/$name" ] || \
        [ "$("$tools/bin/$name" --version | awk '{print $2}')" != "$want" ]; then
        echo "Installing $name $want into target/tools"
        cargo install --locked --quiet --root "$tools" "$name" --version "$want"
    fi

# Both packages hold the binary `just dist` leaves in target/dist, as it
# is. What else goes in them is in crates/noel/Cargo.toml.

# The package's maintainer is DEBFULLNAME and DEBEMAIL, or else git's
# user.name and user.email.
#
# Build a Debian package into target/dist: `just deb`, or `just deb 2` for revision 2.
deb revision="1": (_cargo-tool "cargo-deb" cargo_deb) dist
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v dpkg-shlibdeps >/dev/null; then
        echo "error: just deb needs dpkg-shlibdeps (apt install dpkg-dev)" >&2
        exit 1
    fi
    name=${DEBFULLNAME:-$(git config user.name || true)}
    email=${DEBEMAIL:-$(git config user.email || true)}
    if [ -z "$name" ] || [ -z "$email" ]; then
        echo "error: set DEBFULLNAME and DEBEMAIL, or git's user.name and user.email" >&2
        exit 1
    fi
    target/tools/bin/cargo-deb --locked -p noel --no-build --no-strip \
        --maintainer "$name <$email>" --deb-revision {{ quote(revision) }} \
        --output target/dist/

# Build an RPM package into target/dist: `just rpm`, or `just rpm 2` for release 2.
rpm release="1": (_cargo-tool "cargo-generate-rpm" cargo_generate_rpm) dist
    target/tools/bin/cargo-generate-rpm -p crates/noel --auto-req builtin \
        --set-metadata 'release = "{{ release }}"' --output target/dist/

# Run noel, passing arguments through: `just run +12 src/main.rs`.
run *args:
    cargo run -p noel -- "$@"

# Run all tests.
test:
    cargo test --workspace

# Type random keys at the headless editor (design §24.9), from a new seed
# or the one given: `just fuzz 5000`, or `just fuzz 1 3901` for one session.
fuzz sessions="2000" seed="":
    #!/usr/bin/env bash
    set -euo pipefail
    seed="{{ seed }}"
    if [ -z "$seed" ]; then
        seed=$(( $(date +%s) % 1000000 * 10000 ))
    fi
    echo "seed $seed"
    NOEL_FUZZ_SEED=$seed NOEL_FUZZ_SESSIONS="{{ sessions }}" NOEL_FUZZ_STEPS=150 \
        cargo test -p noel-core --test random_keys -- --nocapture

# Check the LSP client against the real servers installed (design §27.12).
lsp-smoke:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p noel-core --test lsp -- --ignored smoke --nocapture 2>&1 | awk '
        {print; fflush()}
        /unavailable, skipping|can.t run here; skipped/ {skipped++}
        /test result:/ {total = $4 + $6}
        END {if (total) printf "Language servers: %d exercised, %d unavailable\n", total - skipped, skipped}
    '

# Format all code. `just fmt --check` checks without changing files.
fmt *args:
    cargo fmt --all "$@"

# Check formatting without changing files.
fmt-check:
    cargo fmt --all --check

# Run clippy with warnings as errors.
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Fail if noel-core depends on termina (design §7).
layering:
    #!/usr/bin/env bash
    set -euo pipefail
    if cargo tree -p noel-core -e normal --prefix none | grep -q '^termina '; then
        echo "error: noel-core must not depend on termina" >&2
        exit 1
    fi

# Everything that must pass before a commit.
check: fmt-check lint layering test

# Run benchmarks.
bench:
    cargo bench --workspace

# Measure release process startup, key-to-PTY latency and Linux resident memory.
bench-tty:
    cargo test --release -p noel --test startup terminal_budget -- --ignored --nocapture

# Measure editing and scrolling through visible embedded languages.
bench-trees:
    cargo test --locked --release -p noel-tty --test tree_latency -- --ignored --nocapture

# Compare stock terminal sessions with the pinned Emacs and Helix.
bench-editors runs="3": _oracle-emacs
    #!/usr/bin/env bash
    set -euo pipefail
    helix=${NOEL_BENCH_HELIX:-$(command -v hx || true)}
    if [[ ! -x "$helix" ]]; then
        echo 'Install hx or set NOEL_BENCH_HELIX to the Helix executable.' >&2
        exit 1
    fi
    # Resolve the launcher outside the timed, clean environment.
    if head -c 64 "$helix" | grep -aq '^#!/usr/bin/env dotslash'; then
        helix=$(dotslash -- fetch "$helix")
    fi
    {{ oracle_emacs }} --version | sed -n '1p'
    "$helix" --version
    cargo build --locked --release -p noel --bin noel
    cargo run --locked --quiet --release -p noel-oracle --bin editor-bench -- \
        {{ quote(runs) }} "$PWD/target/release/noel" {{ oracle_emacs }} "$(realpath "$helix")"

# Compare release keystroke latency against a Git revision (docs/performance.md).
bench-compare revision="d2aa9d0" runs="3":
    #!/usr/bin/env bash
    set -euo pipefail
    base=$(git rev-parse --verify --end-of-options {{ quote(revision) }}^{commit})
    perf="$PWD/target/current-perf"
    mkdir -p "$perf"
    snapshot=$(mktemp -d "$perf/base.XXXXXXXX")
    trap 'rm -rf "$snapshot"' EXIT
    git archive "$base" Cargo.toml Cargo.lock crates runtime third_party/grammars | tar -xm -C "$snapshot"
    # Both releases use the working tree's driver and sample files.
    cp -R crates/noel-tty/benches/. "$snapshot/crates/noel-tty/benches/"
    mkdir -p "$snapshot/tests/highlight"
    cp -R tests/highlight/samples "$snapshot/tests/highlight/"
    manifest="$snapshot/crates/noel-tty/Cargo.toml"
    if ! grep -q 'rustix.*"time"' "$manifest"; then
        printf '\n[dev-dependencies.rustix]\nworkspace = true\nfeatures = ["time"]\n' >> "$manifest"
    fi
    # Separate targets prevent reusing artifacts for a different checkout
    # that has the same workspace package names and versions.
    build_latency() {
        cargo build --locked --release --manifest-path "$1/Cargo.toml" --target-dir "$2" \
            -p noel-tty --bench latency --message-format=json-render-diagnostics |
            jq -er 'select(.target.name == "latency" and .executable != null) | .executable'
    }
    echo "Comparing $base with the working tree"
    NOEL_BENCH_BASE=$(build_latency "$snapshot" "$perf/reference")
    NOEL_BENCH_NEW=$(build_latency "$PWD" "$PWD/target")
    export NOEL_BENCH_BASE NOEL_BENCH_NEW NOEL_BENCH_RUNS={{ quote(runs) }}
    rustc --edition 2024 --test crates/noel-tty/tests/bench_compare.rs -o "$snapshot/compare"
    "$snapshot/compare" --ignored --nocapture

# Record batch oracle expectations with the oracle Emacs: `just oracle 'kill-*'`.
oracle pattern="*": _oracle-emacs _emacs-grammars
    #!/usr/bin/env bash
    set -euo pipefail
    export NOEL_EMACS_GRAMMARS=$PWD/target/tools/emacs-grammars
    # The fake language server `--- server` cases use (design §27.12).
    cargo build -q -p noel-core --bin noel-fake-lsp
    export NOEL_FAKE_LSP=$PWD/target/debug/noel-fake-lsp
    shopt -s nullglob
    cases=(tests/oracle/cases/{{ pattern }}.case)
    if [ ${#cases[@]} -eq 0 ]; then
        echo "error: no case matches tests/oracle/cases/{{ pattern }}.case" >&2
        exit 1
    fi
    run() {
        local log
        log=$(mktemp)
        if timeout 60 {{ oracle_emacs }} -Q --batch -l tests/oracle/harness.el "$1" \
            "${1%.case}.expected.json" </dev/null >/dev/null 2>"$log"; then
            rm -f "$log"
        else
            echo "FAILED: $1" >&2
            tail -n 20 "$log" >&2
            rm -f "$log"
            return 1
        fi
    }
    export -f run
    export LANG=C.UTF-8 LC_ALL=C.UTF-8
    if ! printf '%s\0' "${cases[@]}" | xargs -0 -P "$(nproc)" -n 1 bash -c 'run "$1"' bash; then
        echo "error: some oracle cases failed" >&2
        exit 1
    fi
    echo "Recorded ${#cases[@]} oracle cases"

# Check the noel config against the Emacs config it was written from
# (~/.emacs.d, or EMACS_DIR): lists each setting, language setting,
# disabled command or alias the two give different values. Emacs loads
# its config in batch, as tests/config-diff.el says.
config-diff:
    #!/usr/bin/env bash
    set -euo pipefail
    dir=${EMACS_DIR:-$HOME/.emacs.d}
    repo=$PWD
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    cargo run -q -p noel -- --print-settings > "$tmp/noel.tsv"
    load=()
    for f in early-init.el init.el; do
        [ -f "$dir/$f" ] && load+=(-l "$dir/$f")
    done
    (cd "$tmp" && NOEL_SETTINGS="$tmp/noel.tsv" \
        /opt/bin/emacs --batch "${load[@]}" -l "$repo/tests/config-diff.el" \
        </dev/null 2>/dev/null) > "$tmp/emacs.tsv"
    awk -F'\t' 'NR == FNR { emacs[$1] = $2; next }
        ($1 in emacs) && emacs[$1] != $2 {
            printf "%s: noel %s, Emacs %s\n", $1, $2, emacs[$1]; n++ }
        END { if (n) exit 1; print "The noel config matches the Emacs config." }' \
        "$tmp/emacs.tsv" "$tmp/noel.tsv"

# Type random keys at noel and at the oracle Emacs, and report where they
# differ (design §24.9): `just oracle-fuzz 2000`, or `just oracle-fuzz 1 SEED`.
# Use NOEL_FUZZ_PROFILE=sessions for longer edits across three files.
# See tests/oracle/README.md for all profiles.
oracle-fuzz cases="500" seed="": _oracle-emacs _emacs-grammars
    #!/usr/bin/env bash
    set -euo pipefail
    seed="{{ seed }}"
    if [ -z "$seed" ]; then
        seed=$(( $(date +%s) % 1000000 * 10000 ))
    fi
    echo "seed $seed"
    NOEL_EMACS_GRAMMARS=$PWD/target/tools/emacs-grammars \
        NOEL_ORACLE_EMACS={{ oracle_emacs }} NOEL_FUZZ_SEED=$seed NOEL_FUZZ_CASES="{{ cases }}" \
        cargo test -p noel-core --test oracle -- --ignored --nocapture random_keys_match_emacs

# Record the oracle Emacs's regexp matches for the search corpus (design §8.6).
regex-oracle: _oracle-emacs
    #!/usr/bin/env bash
    set -euo pipefail
    LANG=C.UTF-8 LC_ALL=C.UTF-8 {{ oracle_emacs }} -Q --batch -l tests/regex/record.el \
        tests/regex/corpus.jsonl tests/regex/generated.jsonl

# Differential fuzz test for the Emacs regex translator against the oracle Emacs.
regex-fuzz cases="300" seed="": _oracle-emacs
    #!/usr/bin/env bash
    set -euo pipefail
    seed="{{ seed }}"
    if [ -z "$seed" ]; then
        seed=$(( $(date +%s) % 1000000 * 10000 ))
    fi
    echo "seed $seed"
    NOEL_ORACLE_EMACS={{ oracle_emacs }} NOEL_FUZZ_SEED=$seed NOEL_FUZZ_CASES="{{ cases }}" \
        cargo test -p noel-text --test regex_corpus -- --ignored --nocapture random_patterns_match_emacs

# Record the client capabilities the oracle Emacs's eglot announces
# (design §27.12).
lsp-oracle: _oracle-emacs
    {{ oracle_emacs }} -Q --batch -l tests/lsp/record.el tests/lsp/capabilities.expected.json

# Record what the oracle Emacs's compilation-mode finds in the output
# fixtures and SGR sequences of tests/compile (design §18, §24.7).
compile-oracle: _oracle-emacs
    #!/usr/bin/env bash
    set -euo pipefail
    LANG=C.UTF-8 LC_ALL=C.UTF-8 {{ oracle_emacs }} -Q --batch -l tests/compile/record.el \
        tests/compile/fixtures/*.txt tests/compile/sgr.jsonl

# Exercise unmodified -nw -Q sessions on xterm and Kitty (design §24.5).
oracle-startup: _oracle-emacs
    NOEL_STARTUP_EMACS={{ oracle_emacs }} cargo test -p noel --test startup -- --nocapture

# Record terminal oracle screens with the oracle Emacs (design §24.5): `just oracle-tty 'window-*'`.
oracle-tty pattern="*": _oracle-emacs _emacs-grammars
    #!/usr/bin/env bash
    set -euo pipefail
    export NOEL_EMACS_GRAMMARS=$PWD/target/tools/emacs-grammars
    cargo build -q -p noel-core --bin noel-fake-lsp
    export NOEL_FAKE_LSP=$PWD/target/debug/noel-fake-lsp
    pattern={{ quote(pattern) }}
    shopt -s nullglob
    cases=(tests/oracle-tty/cases/$pattern.case)
    if [ ${#cases[@]} -eq 0 ]; then
        echo "error: no cases match tests/oracle-tty/cases/$pattern.case" >&2
        exit 1
    fi
    cargo run -q -p noel-oracle --bin oracle-tty -- --emacs {{ oracle_emacs }} "${cases[@]}"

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

# The Emacs the oracles record with: master at the commit pinned in
# third_party/emacs-version.txt, linked with the tree-sitter library
# noel links, installed by `just install-emacs`.
oracle_emacs := "/opt/bin/emacs"

# Build the pinned Emacs into /opt/emacs-REV-tsVERSION with noel's tree-sitter, linked from /opt/bin/emacs (uses sudo).
install-emacs:
    #!/usr/bin/env bash
    set -euo pipefail
    rev=$(tr -d '[:space:]' < third_party/emacs-version.txt)
    # The tree-sitter library is the one Cargo.lock names, built from
    # the crate's own copy of its source and linked into Emacs, so that
    # noel and the oracle parse with the same code.
    meta=$(cargo metadata --locked --format-version 1)
    ts=$(jq -r '.packages[] | select(.name == "tree-sitter") | .version' <<<"$meta")
    ts_src=$(dirname "$(jq -r \
        '.packages[] | select(.name == "tree-sitter") | .manifest_path' <<<"$meta")")
    prefix=/opt/emacs-${rev:0:12}-ts$ts
    if [ ! -x "$prefix/bin/emacs" ]; then
        lib=$PWD/target/tools/tree-sitter-$ts
        rm -rf "$lib"
        mkdir -p "$lib"
        "${CC:-/opt/llvm-21/bin/clang}" -std=c11 -O2 -fPIC -w \
            -D_POSIX_C_SOURCE=200112L -D_DEFAULT_SOURCE \
            -I "$ts_src/src" -I "$ts_src/include" \
            -c "$ts_src/src/lib.c" -o "$lib/lib.o"
        ar rcs "$lib/libtree-sitter.a" "$lib/lib.o"
        src=$PWD/target/tools/emacs-src
        rm -rf "$src"
        mkdir -p "$src"
        git -C "$src" init -q
        git -C "$src" fetch -q --depth 1 https://github.com/emacs-mirror/emacs.git "$rev"
        git -C "$src" checkout -q FETCH_HEAD
        cd "$src"
        ./autogen.sh
        # Emacs keeps these arguments (`system-configuration-options`),
        # and `_oracle-emacs` reads the library's version from them.
        ./configure --quiet --prefix="$prefix" --with-x=no --with-tree-sitter \
            --with-gnutls --with-xml2 --with-modules --without-native-compilation \
            --without-sound --without-dbus --without-gsettings --without-gconf \
            --without-selinux --without-libsystemd --without-gpm --without-lcms2 \
            --without-sqlite3 --without-mailutils --without-pop \
            TREE_SITTER_CFLAGS="-I$ts_src/include" \
            TREE_SITTER_LIBS="$lib/libtree-sitter.a"
        make -j"$(nproc)"
        sudo make install
        cd - >/dev/null
        rm -rf "$src"
    fi
    sudo mkdir -p "$(dirname {{ oracle_emacs }})"
    sudo ln -sfn "$prefix/bin/emacs" {{ oracle_emacs }}
    just _oracle-emacs

# Fail unless oracle_emacs is the pinned commit, built with the tree-sitter library noel links.
_oracle-emacs:
    #!/usr/bin/env bash
    set -euo pipefail
    rev=$(tr -d '[:space:]' < third_party/emacs-version.txt)
    ts=$(awk '$0 == "name = \"tree-sitter\"" { getline; gsub(/"/, "", $3); print $3 }' Cargo.lock)
    want="$rev t $ts"
    emacs={{ oracle_emacs }}
    if [ ! -x "$emacs" ]; then
        echo "error: the oracles need Emacs $rev with tree-sitter $ts at $emacs; run \`just install-emacs\`" >&2
        exit 1
    fi
    got=$("$emacs" -Q --batch --eval \
        '(princ (format "%s %s %s" emacs-repository-version (and (treesit-available-p) t)
                        (and (string-match "/tree-sitter-\\([0-9.]+\\)/libtree-sitter\\.a"
                                           system-configuration-options)
                             (match-string 1 system-configuration-options))))')
    if [ "$got" != "$want" ]; then
        echo "error: the oracles need Emacs $rev with tree-sitter $ts at $emacs, found: $got" >&2
        echo "run \`just install-emacs\`" >&2
        exit 1
    fi

# Record the faces the author's Emacs modes (~/.emacs.d/lisp), or the
# oracle Emacs's own tree-sitter modes, give the highlight samples, which
# the highlight tests compare noel with.
highlight-dumps: _oracle-emacs _emacs-grammars
    #!/usr/bin/env bash
    set -euo pipefail
    export LANG=C.UTF-8 LC_ALL=C.UTF-8
    export NOEL_EMACS_GRAMMARS=$PWD/target/tools/emacs-grammars
    for f in tests/highlight/samples/*; do
        out=tests/highlight/emacs/$(basename "$f").json
        if ! log=$(timeout 60 {{ oracle_emacs }} -Q --batch -l tests/highlight/emacs-faces.el \
            "$f" "$out" 2>&1 </dev/null); then
            echo "FAILED: $f" >&2
            tail -n 20 <<<"$log" >&2
            exit 1
        fi
        echo "$out: $(jq -r .mode "$out")"
    done

# The tree-sitter CLI that generates the vendored grammars' parsers.
tree_sitter_cli := "0.27.1"

# Install the pinned tree-sitter CLI into target/tools if it isn't there.
_tree-sitter-cli:
    #!/usr/bin/env bash
    set -euo pipefail
    tools=$PWD/target/tools
    ts=$tools/bin/tree-sitter
    want={{ tree_sitter_cli }}
    if ! [ -x "$ts" ] || [ "$("$ts" --version | awk '{print $2}')" != "$want" ]; then
        echo "Installing tree-sitter-cli $want into target/tools"
        cargo install --locked --quiet --root "$tools" tree-sitter-cli --version "$want"
    fi

# Regenerate the parsers of the grammars vendored in
# third_party/grammars with the pinned tree-sitter CLI, installed
# into target/tools if needed, and run each grammar's tests. `just
# grammars check` fails instead if a generated file is out of date.
grammars mode="generate": _tree-sitter-cli
    #!/usr/bin/env bash
    set -euo pipefail
    mode={{ quote(mode) }}
    case "$mode" in generate|check) ;; *)
        echo "usage: just grammars [generate|check]" >&2; exit 1;;
    esac
    root=$PWD
    tools=$root/target/tools
    ts=$tools/bin/tree-sitter
    if ! command -v node >/dev/null; then
        echo "error: tree-sitter generate needs node to read grammar.js" >&2
        exit 1
    fi
    # The CLI compiles parsers for its tests with the project's clang,
    # into a directory of its own.
    export CC=${CC:-/opt/llvm-21/bin/clang}
    export TREE_SITTER_LIBDIR=$tools/tree-sitter-lib
    mkdir -p "$TREE_SITTER_LIBDIR"
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    stale=0
    # PHPDoc imports PHP's type grammar.
    php=$(cargo metadata --locked --format-version 1 | jq -r '.packages[] | select(.name == "tree-sitter-php") | .manifest_path')
    export NOEL_PHP_GRAMMAR="$(dirname "$php")/php/grammar.js"
    for dir in third_party/grammars/*/; do
        name=$(basename "$dir")
        if [ "$mode" = check ]; then
            cp -r "$dir" "$tmp/$name"
            (cd "$tmp/$name" && "$ts" generate >/dev/null)
            if ! diff -rq "$dir/src" "$tmp/$name/src" >/dev/null; then
                echo "$dir is out of date" >&2
                stale=1
            fi
            continue
        fi
        echo "== $name"
        (cd "$dir" && "$ts" generate && "$ts" test)
    done
    if [ "$stale" = 1 ]; then
        echo "error: run \`just grammars\` to regenerate them" >&2
        exit 1
    fi

# Build the grammars the oracle Emacs's tree-sitter modes need, from
# the parsers noel compiles, into target/tools/emacs-grammars. The
# oracle Emacs links noel's tree-sitter library, so it loads each one
# at the ABI the grammar has.
_emacs-grammars:
    #!/usr/bin/env bash
    set -euo pipefail
    cc=${CC:-/opt/llvm-21/bin/clang}
    grammars=$PWD/target/tools/emacs-grammars
    mkdir -p "$grammars"
    meta=$(cargo metadata --locked --format-version 1)
    crate_dir() {
        dirname "$(jq -r --arg n "$1" \
            '.packages[] | select(.name == $n) | .manifest_path' <<<"$meta")"
    }
    # A grammar's src directory as a library Emacs can load.
    build() {
        local name=$1 src=$2
        local files=("$src/parser.c")
        if [ -f "$src/scanner.c" ]; then files+=("$src/scanner.c"); fi
        "$cc" -shared -fPIC -O1 -w -I "$src" "${files[@]}" \
            -o "$grammars/libtree-sitter-$name.so"
    }
    build typescript "$(crate_dir tree-sitter-typescript)/typescript/src"
    build tsx "$(crate_dir tree-sitter-typescript)/tsx/src"
    for c in go rust yaml json proto bash python c c-sharp cmake cpp css html java javascript jsdoc lua ruby elixir heex; do
        build "$c" "$(crate_dir "tree-sitter-$c")/src"
    done
    build php "$(crate_dir tree-sitter-php)/php/src"
    build phpdoc third_party/grammars/phpdoc/src
    build toml "$(crate_dir tree-sitter-toml-ng)/src"
    build gomod third_party/grammars/gomod/src
    build gowork third_party/grammars/gowork/src
    build dockerfile third_party/grammars/dockerfile/src
    md=$(crate_dir tree-sitter-md)
    build markdown "$md/tree-sitter-markdown/src"
    build markdown-inline "$md/tree-sitter-markdown-inline/src"

# Record the index imenu builds for each sample in tests/imenu/samples.txt,
# in the author's mode or Emacs's tree-sitter mode, which the imenu tests
# compare noel with (design §15.6).
imenu-dumps: _oracle-emacs _emacs-grammars
    #!/usr/bin/env bash
    set -euo pipefail
    export LANG=C.UTF-8 LC_ALL=C.UTF-8
    grammars=$PWD/target/tools/emacs-grammars
    export NOEL_EMACS_GRAMMARS=$grammars
    mkdir -p tests/imenu/emacs
    grep -v '^#' tests/imenu/samples.txt | while read -r path mode; do
        out=tests/imenu/emacs/$(basename "$path").json
        if ! log=$(timeout 60 {{ oracle_emacs }} -Q --batch -l tests/imenu/record.el \
            "$path" "$mode" "$out" 2>&1 </dev/null); then
            echo "FAILED: $path" >&2
            tail -n 20 <<<"$log" >&2
            exit 1
        fi
        echo "$out: $mode"
    done

# Record where the oracle Emacs's modes leave point for keys typed from
# every position of the samples in tests/positions/samples.txt, which
# the positions test compares noel with (design §15.6).
position-dumps: _oracle-emacs _emacs-grammars
    #!/usr/bin/env bash
    set -euo pipefail
    export LANG=C.UTF-8 LC_ALL=C.UTF-8
    export NOEL_EMACS_GRAMMARS=$PWD/target/tools/emacs-grammars
    mkdir -p tests/positions/emacs
    grep -v '^#' tests/positions/samples.txt | while read -r path mode; do
        out=tests/positions/emacs/$(basename "$path").txt
        if ! log=$(timeout 300 {{ oracle_emacs }} -Q --batch -l tests/positions/record.el \
            "$path" "$mode" "$out" 2>&1 </dev/null); then
            echo "FAILED: $path" >&2
            tail -n 20 <<<"$log" >&2
            exit 1
        fi
        echo "$out: $mode"
    done

# Record the structure motion of the author's modes for the samples in
# crates/noel-syntax/tests/structure, which the structure tests compare
# noel with (design §15.6).
structure-dumps: _oracle-emacs _emacs-grammars
    #!/usr/bin/env bash
    set -euo pipefail
    export LANG=C.UTF-8 LC_ALL=C.UTF-8
    export NOEL_EMACS_GRAMMARS=$PWD/target/tools/emacs-grammars
    {{ oracle_emacs }} -Q --batch -l crates/noel-syntax/tests/structure/record.el

# pglast, whose libpg_query is Postgres's own parser, for sql-referee.
pglast := "8.7"

# Check SQL with Postgres's parser and SQLite's, beside the vendored SQL
# grammar (third_party/grammars/sql/referee.py). Needs uv. With no
# files, fail unless each example in the grammar's test/corpus/noel.txt
# parses and Postgres or SQLite accepts it. With files, relative to the
# current directory, show how each fares: `just sql-referee *.sql`.
[no-cd]
sql-referee *files: _tree-sitter-cli
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v uv >/dev/null; then
        echo "error: sql-referee needs uv to run pglast" >&2
        exit 1
    fi
    root={{ quote(justfile_directory()) }}
    export TREE_SITTER=$root/target/tools/bin/tree-sitter
    export CC=${CC:-/opt/llvm-21/bin/clang}
    export TREE_SITTER_LIBDIR=$root/target/tools/tree-sitter-lib
    mkdir -p "$TREE_SITTER_LIBDIR"
    exec uv run --quiet --no-project --with pglast=={{ pglast }} python3 -I \
        "$root/third_party/grammars/sql/referee.py" "$@"

# Vendor highlight queries from the grammar crates in Cargo.lock into
# runtime/queries (design §15.2) and apply noel's edits, kept in each
# language's highlights.patch. After editing a vendored highlights.scm,
# `just sync-queries save` records the edits as its patch; `just
# sync-queries check` fails if the committed files are out of date.
sync-queries mode="write":
    #!/usr/bin/env bash
    set -euo pipefail
    mode={{ quote(mode) }}
    case "$mode" in write|save|check) ;; *)
        echo "usage: just sync-queries [write|save|check]" >&2; exit 1;;
    esac
    # Each language: its directory, then crate:path for each source file,
    # or vendored:NAME:path for a grammar vendored in
    # third_party/grammars, concatenated in this order. The later
    # pattern wins for the same node, so TypeScript's queries come after
    # the JavaScript ones they refine.
    langs=(
        "dockerfile vendored:dockerfile:queries/highlights.scm"
        "just vendored:just:queries/just/highlights.scm"
        "diff tree-sitter-diff:queries/highlights.scm"
        "make tree-sitter-make:queries/highlights.scm"
        "sql vendored:sql:queries/highlights.scm"
        "starlark tree-sitter-starlark:queries/highlights.scm"
    )
    meta=$(cargo metadata --format-version 1 --locked)
    crate_info() {
        jq -r --arg n "$1" \
            '.packages[] | select(.name == $n) | "\(.version) \(.manifest_path)"' <<<"$meta"
    }
    # The upstream queries for a language, with a header naming their
    # crates and versions.
    pristine() {
        local name=$1 src krate path version manifest
        shift
        echo ";; Highlight queries for $name, vendored by \`just sync-queries\`."
        echo ";; noel's edits are in highlights.patch next to this file."
        for src in "$@"; do
            krate=${src%%:*} path=${src#*:}
            if [ "$krate" = vendored ]; then
                name=${path%%:*} path=${path#*:}
                echo
                echo ";; From the grammar vendored in third_party/grammars/$name, $path."
                echo
                cat "third_party/grammars/$name/$path"
                continue
            fi
            read -r version manifest < <(crate_info "$krate")
            echo
            echo ";; From $krate $version, $path."
            echo
            cat "$(dirname "$manifest")/$path"
        done
    }
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    stale=0
    for entry in "${langs[@]}"; do
        read -r name sources <<<"$entry"
        dir=runtime/queries/$name
        mkdir -p "$dir"
        # shellcheck disable=SC2086
        pristine "$name" $sources >"$tmp/$name.scm"
        if [ "$mode" = save ]; then
            if diff -u --label a/highlights.scm --label b/highlights.scm \
                "$tmp/$name.scm" "$dir/highlights.scm" >"$tmp/$name.patch"; then
                rm -f "$dir/highlights.patch"
            else
                mv "$tmp/$name.patch" "$dir/highlights.patch"
                echo "Saved $dir/highlights.patch"
            fi
            continue
        fi
        cp "$tmp/$name.scm" "$tmp/$name.out"
        if [ -f "$dir/highlights.patch" ]; then
            patch --quiet --no-backup-if-mismatch "$tmp/$name.out" "$dir/highlights.patch"
        fi
        if [ "$mode" = check ]; then
            if ! cmp -s "$tmp/$name.out" "$dir/highlights.scm"; then
                echo "$dir/highlights.scm is out of date" >&2
                stale=1
            fi
        else
            mv "$tmp/$name.out" "$dir/highlights.scm"
        fi
    done
    if [ "$stale" = 1 ]; then
        echo "error: run \`just sync-queries save\` to keep your edits, or \`just sync-queries\` to drop them" >&2
        exit 1
    fi
    if [ "$mode" = write ]; then
        echo "Vendored ${#langs[@]} highlight queries into runtime/queries"
    fi

# Compare global keys with the pinned Emacs and list all release commands.
command-inventory: _oracle-emacs
    NOEL_ORACLE_EMACS={{ oracle_emacs }} cargo test -p noel-core --test command_inventory -- --ignored --exact record_command_inventory

# Compare the actual release editor to the portable Emacs screens, offline.
release-pty:
    cargo test --locked --release -p noel --test startup
    cargo run --locked --quiet -p noel-oracle --bin oracle-tty -- --portable --program target/release/noel -j 4

# Check the same recordings against the pinned binary, plus stock emacs -nw -Q.
release-pty-live: oracle-startup release-pty
    cargo run --locked --quiet -p noel-oracle --bin oracle-tty -- --portable --emacs {{ oracle_emacs }} -j 4

# Rebuild the release-command report and check the behavior witnesses.
command-coverage:
    #!/usr/bin/env bash
    set -euo pipefail
    unset ORACLE_CASES ORACLE_FILTER ORACLE_TTY_FILTER NOEL_REVIEW_DELTAS
    mkdir -p target/coverage-work
    traces=$(mktemp -d "$PWD/target/coverage-work/traces.XXXXXX")
    trap 'rm -rf -- "$traces"' EXIT
    mkdir "$traces"/{batch,tty,workflow}
    export NOEL_COMMAND_TRACE_DIR=$traces
    cargo test --locked -p noel-core --lib --test apropos --test dired --test format \
        --test lsp --test oracle --test oracle_tty --test processes --test reload_queries \
        --test shell --test workflows
    cargo test --locked -p noel-core --test command_coverage -- --ignored --nocapture
