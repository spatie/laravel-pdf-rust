---
title: Introduction
weight: 1
---

Create PDFs from HTML or real framework MiniJinja views. Choose Chrome, Browsershot, Gotenberg, Cloudflare, WeasyPrint, or DOMPDF as the renderer. The native Chrome driver needs no PHP bridge; the Browsershot and DOMPDF drivers do. See [installation](installation-setup.md) for engine requirements.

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
# Ok(())
# })?;
# Ok::<(), spatie_pdf::Error>(())
```

`pdf` is the `PdfFactory` registered by your application. The view lives at `resources/views/pdfs/invoice.html` and uses Jinja syntax, not Blade. Use `to_response().await` for a real binary HTTP response, `disk(name).save(path).await` for framework storage, or `to_mail_attachment().await` for a real mail attachment.

Use [queued generation](basic-usage/queued-pdf-generation.md) to dispatch the typed `GeneratePdfJob`. A worker application needs the same provider, driver, and encryption configuration as the producer. Framework workers own retries and failures.

[Testing PDFs](basic-usage/testing-pdfs.md) describes the optional package fake for application-level assertions. The package's own integration tests use real framework views, HTTP routing, local disks, cache, and queue execution; renderer tests additionally generate and inspect actual PDFs.

The source is available on [GitHub](https://github.com/spatie/laravel-pdf-rust). Install [`spatie-laravel-pdf` 0.1.1 from crates.io](https://crates.io/crates/spatie-laravel-pdf).
