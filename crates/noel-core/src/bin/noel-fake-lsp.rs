//! A scripted language server for tests and the oracle harnesses (design
//! §27.12); see [`noel_core::testing::fake_lsp`].

fn main() {
    std::process::exit(noel_core::testing::fake_lsp::main());
}
