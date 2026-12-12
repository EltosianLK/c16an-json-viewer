# Contributing to c16an JSON Viewer

Thanks for your interest! Issues and pull requests are welcome in **English or Vietnamese** (Tiếng Việt).

## Before you start

- **Bug?** Search [existing issues](../../issues) first, then open one with the *Bug report* template.
- **New feature?** Open a *Feature request* issue to discuss it before writing code. Large changes
  that were not discussed first may be declined.
- **Security problem?** Do **not** open a public issue — see [SECURITY.md](SECURITY.md).

## Project layout

| Crate | Put your change here if it… |
|---|---|
| `crates/jv-core` | is logic: parsing, indexing, navigation, search, JSONPath, i18n. **No GUI dependency allowed.** |
| `crates/jv-gui` | is UI only (eframe/egui). Keep it thin — move logic into `jv-core`. |
| `crates/jv-cli` | is a command (`index`, `get`, `gen`…) shared by the GUI binary and `jv-cli`. |

Design decisions live in [`DECISIONS.md`](DECISIONS.md). If your change alters one of them, update that file in the same PR.

## Development setup

Requires stable Rust (latest).

```bash
git clone https://github.com/EltosianLK/c16an-json-viewer.git
cd c16an-json-viewer
cargo run --release            # GUI
cargo run --release -- --help  # command line
```

## Before opening a pull request

Run exactly what CI runs — the PR will fail otherwise:

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

CI runs on **Linux and Windows**; avoid platform-specific code unless it is behind `cfg`.

## Rules for changes

1. **Never load the whole file into RAM.** The viewer must stay usable on 1–50 GB files: keep data
   memory-mapped, lazy and virtualised.
2. **Performance-sensitive changes need numbers.** If you touch `scan`, `index`, `navigator`,
   `search` or rendering, include before/after measurements in the format of [`BENCHMARK.md`](BENCHMARK.md).
3. **Tests.** Bug fixes include a test that fails before the fix. New logic in `jv-core` comes with unit tests.
4. **User-facing text** goes through `i18n` — add the string to all languages (vi, en, ko, zh).
   If you can't translate, use English and say so in the PR.
5. **Keep PRs small and focused** — one topic per PR. No unrelated reformatting.
6. **New dependencies** must be justified in the PR description (size, licence, maintenance).

## Commit messages

Short imperative summary (≤ 72 characters), English or Vietnamese, e.g.
`Fix range group offset for arrays > 2^32 elements`. Reference issues with `Fixes #123`.

## Licence

By contributing you agree that your contribution is licensed under the [MIT License](LICENSE).

## Code of conduct

This project follows the [Code of Conduct](CODE_OF_CONDUCT.md).
