---
title: Installation & setup
weight: 4
---

1. Use Rust 1.99 or newer.
2. Add version 0.1.2 from crates.io and the framework features below.
3. Install a renderer's requirements.
4. Register the factory in web and worker applications using the example below.

```toml
[dependencies]
spatie-laravel-pdf = "0.1.2"
laravel = { package = "laravel-rust", version = "0.1.4", default-features = false, features = ["minijinja"] }
```

Enable the framework features your application needs, such as `database-sqlite` for its SQLite queue connection or `s3` for S3 storage. Database queue applications must run the framework's queue-table migration and `queue:work` worker. The package does not choose a view engine, database or storage backend. The example enables MiniJinja for `.html` views; omit it for raw HTML or register another native view engine. Use a Tokio runtime for standalone async calls; framework handlers already run within one.

## Upgrading from 0.1.0

Version 0.1.1 no longer enables MiniJinja transitively. If you render `.html` views, enable Laravel's `minijinja` feature explicitly as shown above. Both cache deadline methods now use the application clock, including time travel in tests; outside an application they use the system clock.

## Choosing a driver

Requires Rust 1.99+. This package uses `laravel-rust` 0.1.4 or a later compatible patch. Set the driver on your application's default builder, select `LARAVEL_PDF_DRIVER`, or choose a registered driver with `PdfFactory::driver`. The provider reads environment defaults into `PdfConfig`; application config files can override them.

### Browsershot driver

The Browsershot driver requires PHP and the `spatie/browsershot` package:

```bash
composer require spatie/browsershot
```

You'll also need to install the required dependencies for Browsershot to work. You can find the instructions [here](https://spatie.be/docs/browsershot/v4/requirements).

Use `PhpBridgeDriver::new(PhpEngine::Browsershot, autoload)` to select this driver, passing your application's Composer autoloader. Other drivers do not require the Browsershot bridge.

### Cloudflare driver

The Cloudflare driver uses [Cloudflare's Browser Run API](https://developers.cloudflare.com/browser-run/) to generate PDFs. It does not require Node.js or a Chrome binary, making it a great choice for cloud-hosted apps.

To get started with Cloudflare:

1. Make sure you have a [Cloudflare account](https://dash.cloudflare.com/sign-up)
2. In the Cloudflare dashboard, go to **Manage account > Account API tokens** in the sidebar
3. Click **Create Token** and create a token with the **Account.Browser Run** permission (both read and edit/write)
4. Read the account ID and API token from your application's configuration and pass them to `CloudflareDriver::new(account_id, api_token)?`.

That's it. No other dependencies are required since the Cloudflare driver uses an HTTP client.

### Gotenberg driver

The Gotenberg driver uses [Gotenberg](https://gotenberg.dev), an open-source Docker-based API with headless Chromium.

You will need a running Gotenberg instance (started with `docker run --rm -p 3000:3000 gotenberg/gotenberg:8`, or similar; see the [installation guide](https://gotenberg.dev/docs/getting-started/installation) for additional setup instructions).

Pass its URL to `GotenbergDriver::new(url)`. If you set up authentication, call `basic_auth(username, password)` on the driver.

### WeasyPrint driver

The WeasyPrint driver uses [WeasyPrint](https://doc.courtbouillon.org/weasyprint/stable/), a Python-based PDF generation tool with excellent CSS Paged Media support including repeating headers/footers and page counters.

First, install the WeasyPrint binary on your system. Follow the [installation guide](https://doc.courtbouillon.org/weasyprint/stable/first_steps.html) for your OS.

Use `WeasyPrintDriver::default()`, or set its binary, arguments, and timeout explicitly. No PHP wrapper is needed.

See [Using the WeasyPrint driver](drivers/using-the-weasyprint-driver.md) for more details on configuration and supported options.

### DOMPDF driver

The DOMPDF driver requires PHP, but no Node.js, Chrome or Docker.

```bash
composer require dompdf/dompdf
```

Use `PhpBridgeDriver::new(PhpEngine::Dompdf, autoload)`, passing your application's Composer autoloader.

Note that DOMPDF has more limited CSS support than the Chromium-based drivers. See [Using the DOMPDF driver](drivers/using-the-dompdf-driver.md) for details.

### Chrome driver

The Chrome driver uses the DevTools protocol to talk directly to a local Chrome or Chromium binary from Rust.

You'll need to install the Chrome/Chromium binary. You can find the instructions [here](https://www.chromium.org/getting-involved/download-chromium/). No PHP wrapper is needed.

See [Using the Chrome driver](drivers/using-the-chrome-driver.md) for more details on configuration, supported options, and limitations.

## Registering the factory

- Create a `PdfFactory` with your default builder.
- Register `service_provider(factory)` with your application. It uses package-tools to register typed settings and the factory for injection.
- Override environment-backed defaults through the application's typed `PdfConfig` section. See [configuration](drivers/configuration.md).

For example, with Chrome as the default:

```rust
# mod app { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/docs.rs")); }
use laravel::Application;
use spatie_pdf::{PdfBuilder, PdfFactory, service_provider};
use spatie_pdf::drivers::{ChromeConfig, ChromeDriver};

let pdf = PdfFactory::new(
    PdfBuilder::new(ChromeDriver::trusted_network(ChromeConfig::default())),
);

let application = Application::configure()
    .with_providers(move |providers| {
        providers.add(service_provider(pdf));
    })
    .create();
# let _ = application;
# Ok::<(), spatie_pdf::Error>(())
```

Driver selection and cache configuration are application-local. Without `LARAVEL_PDF_DRIVER`, the provider preserves the factory's driver. Browser renderers can load URLs and local resources; run untrusted HTML in an isolated worker with restricted filesystem and egress.

Put templates in `resources/views` as `.html` files, for example `resources/views/pdfs/invoice.html` for `pdfs.invoice`. Use Jinja expressions such as `{{ invoice.id }}` and `{% extends 'layout' %}`. Blade is not available. View rendering, storage, cache, and queue calls run inside a framework request, job, command, or `application.scope(async || { ... }).await`. Output methods are async and use Tokio; synchronous rendering engines run on blocking tasks.
