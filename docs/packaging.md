# Building and packaging

noel needs Rust 1.96 or later and a C compiler for the bundled tree-sitter
grammars. With `rustup`, [rust-toolchain.toml](../rust-toolchain.toml)
selects the pinned version, 1.99.0. The `just` recipes need
[just](https://github.com/casey/just).

| Command | Result |
|---|---|
| `cargo install --path crates/noel` | Installs into `~/.cargo/bin` |
| `cargo build --release` | `target/release/noel` |
| `just build` | Debug build of the workspace |
| `just dist` | Stripped binary, `target/dist/noel` |
| `just deb` | Debian package in `target/dist` |
| `just rpm` | RPM package in `target/dist` |

## Stripped binary

`just dist` keeps the debug info in a separate file:

- On Linux, `target/dist/noel.debug`, using `objcopy` from GNU binutils.
- On macOS, `target/dist/noel.dSYM`, using the Xcode Command Line Tools.

## Debian and RPM packages

`just deb` and `just rpm` package the binary from `just dist`. They install
[cargo-deb](https://github.com/kornelski/cargo-deb) and
[cargo-generate-rpm](https://github.com/cat-in-136/cargo-generate-rpm) into
`target/tools`.

- `just deb` also needs `dpkg-shlibdeps` from `dpkg-dev`. The maintainer is
  `DEBFULLNAME` and `DEBEMAIL`, or else git's `user.name` and `user.email`.
- `just deb 2` and `just rpm 2` set the package's revision, which is 1 by
  default.
- The packages need at least the glibc version the binary was linked with.
