# Create PDFs in Laravel apps

[![Tests](https://img.shields.io/github/actions/workflow/status/spatie/laravel-pdf-rust/ci.yml?branch=main&style=flat-square)](https://github.com/spatie/laravel-pdf-rust/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg?style=flat-square)](LICENSE.md)

Create PDFs from HTML and application views using Chrome, Browsershot, Gotenberg, Cloudflare, `WeasyPrint`, or DOMPDF. CSS support depends on the renderer.

## Support us

[<img src="https://spatie.be/github-ad-image/spatie-pdf.jpg" alt="Support Spatie's open source work" width="419px" />](https://spatie.be/github-ad-click/spatie-pdf)

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

## Installation

- Use Rust 1.99 or newer, edition 2024.
- Add a Git dependency. This package is not published on crates.io.

```toml
[dependencies]
spatie-laravel-pdf = { git = "https://github.com/spatie/laravel-pdf-rust" }
```

- The package uses `laravel-rust` 0.1.0 with `MiniJinja` enabled, and `spatie-laravel-package-tools` for registration.
- Choose a renderer and install its [runtime requirements](docs/requirements.md).
- Register `service_provider(factory)` in web and worker applications. Follow [installation and setup](docs/installation-setup.md) for a complete example.

## Usage

```rust
# mod app { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/docs.rs")); }
# app::run(async || {
# let (pdf, fake) = app::setup();
# let invoice = app::Invoice::factory().create();
use serde_json::json;
use spatie_pdf::Format;

pdf.view("pdfs.invoice", json!({"invoice": invoice}))
    .format(Format::A4)
    .save("invoice.pdf").await?;
# fake.assert_view_is("pdfs.invoice");
# fake.assert_saved(|_, path| path == "invoice.pdf");
# Ok::<(), spatie_pdf::Error>(())
# })?;
# Ok::<(), spatie_pdf::Error>(())
```

- `pdf` is your application's `PdfFactory`; `invoice` is your application's model.
- Store `MiniJinja` templates in `resources/views` as `.html` files. `pdfs.invoice` resolves to `resources/views/pdfs/invoice.html`.
- Keep or chain the returned builder. Setters consume it; output methods borrow it, so a configured document can be saved and attached to mail.
- Use `to_response().await` for HTTP responses, `disk(name).save(path).await` for storage, or `to_mail_attachment().await` for mail attachments.
- Configure typed defaults through `PdfConfig`. Application configuration overrides environment defaults. See [configuration](docs/drivers/configuration.md).
- Select an application-owned job with `job::<YourJob>()`, then dispatch with `enqueue(path)`. Native retry, timeout, queue, and failure options remain available. See [queued generation](docs/basic-usage/queued-pdf-generation.md).
- Output methods require Tokio. Views, storage, cache, and queue operations also need a framework application context.
- Render only trusted HTML on workers with restricted network and filesystem access.

## Errors

- Output methods return `spatie_pdf::Result<T>`. Use `?` to propagate failures.
- Match `Error::Invalid` or `Error::Unsupported` for invalid settings or unsupported driver operations.
- Match `Error::HttpStatus`, `Error::ResponseTooLarge`, or `Error::InvalidOutput` for rejected renderer responses. HTTP bodies and credentials are omitted from errors.
- Match `Error::Timeout`, `Error::Process`, or `Error::Task` for renderer deadlines, unsuccessful exits, or failed blocking tasks.
- Framework, I/O, JSON, and PDF-processing failures retain their typed errors.

## Testing

- Run `./.agents/setup` to install the Rust toolchains and `cargo-audit`.
- Run `./scripts/check` for formatting, strict Clippy, public API tests, executable Markdown, warning-free rustdoc, guide validation, and the security audit.
- Run `./scripts/check-msrv` to test separately on Rust 1.99.
- `cargo test --doc` discovers guides recursively. Hidden rustdoc lines provide application fixtures and assertions; output examples use a fake rather than live services.

### Renderer tests

- Install Chromium and `pdftotext`, then run `cargo test --locked --test rendering real_framework -- --ignored`. These tests check PDF text and pages through framework views, responses, disk saves, and queue execution, plus local, disk, and queued PNG saves.
- Set `CHROME_PATH` to select a Chromium executable. Set `PDF_CHROME_NO_SANDBOX` only on an already isolated worker that cannot use the browser sandbox.
- Run `cargo test --locked --test rendering -- --ignored` for all external engines after installing `WeasyPrint` and the PHP engine dependencies too.
- PHP tests read `PDF_PHP_AUTOLOAD` and `PDF_NODE_MODULES` for the application's Composer autoloader and Node modules directory. The Browsershot test uses `/usr/bin/chromium`.
- Verify live cloud credentials, production mail delivery, and remote storage in your deployment separately.

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/).

Using an AI coding agent? Load Apollo's [rust-best-practices skill](https://github.com/apollographql/skills/tree/main/skills/rust-best-practices) when writing or reviewing code in this package.

## Security Vulnerabilities

Report vulnerabilities privately using the instructions in [SECURITY.md](SECURITY.md).

## Credits

- [Freek Van der Herten](https://github.com/freekmurze)
- [All contributors](https://github.com/spatie/laravel-pdf-rust/graphs/contributors)

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
