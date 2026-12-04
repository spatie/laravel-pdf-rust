---
title: Testing
weight: 20
---

Run these checks from the repository root:

```sh
./scripts/check
./scripts/check-msrv
```

- `scripts/check` runs formatting, strict Clippy, public API tests, executable Markdown, warning-free rustdoc, guide validation, and dependency audits.
- `scripts/check-msrv` checks Rust 1.99 separately.
- Install `cargo-audit` with `cargo install cargo-audit --locked --version 0.23.0`. Advisory checks need access to the RustSec database.
- CI tests stable Rust on Linux, macOS, and Windows, with separate MSRV and security jobs on Linux.
- Public API tests exercise framework views, HTTP, storage, cache, mail, and a real SQLite queue worker.
- Regular integration tests and guide fixtures use `Application::configure().for_testing(root)` for isolated keys, storage and in-memory defaults. Add fixture environment values with `with_envs`; `replace_env` discards the testing defaults.
- With `--all-features`, the Fulgur tests render the fixtures in `tests/fixtures/fulgur`, check page sizes, margins, isolation and rejected options, and compare every page with the reference images rasterised by `hayro`. Set `UPDATE_FULGUR_REFERENCES=1` to regenerate the references after an intended rendering change. A separate CI job installs poppler and runs the ignored `pdftotext` extraction tests.
- A Chromium CI job renders a MiniJinja invoice and checks PDF text through responses, storage, and queue execution. Other renderer tests remain opt-in. See the [renderer test instructions](https://github.com/spatie/laravel-pdf-rust/blob/main/README.md#renderer-tests) for runtime dependencies.
- Every Markdown guide is discovered recursively by `build.rs` and included in `cargo test --doc`. New guides need no manual doctest registration.
