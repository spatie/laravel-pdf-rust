# Create PDFs in Rust apps

[![Tests](https://img.shields.io/github/actions/workflow/status/spatie/laravel-pdf-rust/ci.yml?branch=main&style=flat-square)](https://github.com/spatie/laravel-pdf-rust/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg?style=flat-square)](LICENSE.md)

Create PDFs from HTML and application views using Chrome, Browsershot, Gotenberg, Cloudflare, `WeasyPrint`, DOMPDF, or in-process with Fulgur behind the optional `fulgur` feature.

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

Here, `pdf` is your application's `PdfFactory` and `invoice` is your model.

## Support us

[<img src="https://spatie.be/github-ad-image/laravel-pdf-rust.jpg" width="419px" />](https://spatie.be/github-ad-click/laravel-pdf-rust)

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

## Documentation

All documentation is available [on our documentation site](https://spatie.be/docs/laravel-pdf-rust/v1/introduction).

You can install the package with Cargo:

```sh
cargo add spatie-laravel-pdf
```

Register `service_provider(factory)` through your application's `with_providers` callback. The package does not choose a view engine or ship its own views, browser assets or migrations. Enable Laravel's `minijinja` feature to render application `.html` views. See [installation](https://spatie.be/docs/laravel-pdf-rust/v1/installation-setup) for configuration and factory overrides.

## Testing

```sh
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
```

## Changelog

Please see [CHANGELOG](CHANGELOG.md) for more information on what has changed recently.

## Contributing

Please see [CONTRIBUTING](CONTRIBUTING.md) for details.

## Security vulnerabilities

Please review [our security policy](SECURITY.md) on how to report security vulnerabilities.

## Credits

- [Freek Van der Herten](https://github.com/freekmurze)
- [All Contributors](https://github.com/spatie/laravel-pdf-rust/graphs/contributors)

## License

The MIT License (MIT). Please see [License File](LICENSE.md) for more information.
