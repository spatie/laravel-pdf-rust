---
title: Using the Gotenberg driver
weight: 5
---

The Gotenberg driver uses [Gotenberg](https://gotenberg.dev) to generate PDFs. Gotenberg is an open-source, Docker-based API for converting HTML, Markdown, and Office documents to PDF. It runs as a standalone service using headless Chromium under the hood.

This is a great choice when you want to offload PDF generation to a separate service, especially in containerized or microservice environments.

## Getting started

1. Start a Gotenberg instance using Docker:

```bash
docker run --rm -p 3000:3000 gotenberg/gotenberg:8
```

Or add it to your `docker-compose.yml`:

```yaml
services:
  gotenberg:
    image: gotenberg/gotenberg:8
    ports:
      - "3000:3000"
```

2. Set the driver on your application's default builder:

```rust
# mod app { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/docs.rs")); }
# app::run(async || {
# let (mut pdf, _) = app::setup();
use spatie_pdf::drivers::GotenbergDriver;

pdf.defaults(pdf.builder().set_driver(GotenbergDriver::new("http://localhost:3000")));
# assert!(pdf.html("Invoice").generate_pdf_content().await?.starts_with(b"%PDF-"));
# Ok::<(), spatie_pdf::Error>(())
# })?;
# Ok::<(), spatie_pdf::Error>(())
```

That's it. Your existing PDF code will now use Gotenberg for generation:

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

## Supported options

The Gotenberg driver supports the following PDF options:

- `format()` for paper format (A4, Letter, etc.)
- `paper_size()` for custom paper dimensions
- `margins()` for page margins
- `landscape()` / `orientation()` for page orientation
- `scale()` for page rendering scale
- `page_ranges()` for specific pages to include
- `tagged()` to generate tagged (accessible) PDF
- `document_outline()` to generate a document outline (bookmarks)
- `header_view()` / `header_html()` for page headers (repeated on every page)
- `footer_view()` / `footer_html()` for page footers (repeated on every page)
- `wait_until_ready()` to wait for a JavaScript readiness signal before capturing

## Waiting for readiness

Because Gotenberg renders with headless Chromium, it can wait for a JavaScript expression to become truthy before capturing the PDF. Call `wait_until_ready()` on the builder to defer capturing until your view signals it is done rendering:

```rust
# mod app { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/docs.rs")); }
# app::run(async || {
# let (pdf, fake) = app::setup();
# let report = app::Report;
use serde_json::json;

pdf.view("pdfs.report", json!({"report": report}))
    .wait_until_ready()
    .save("report.pdf").await?;
# fake.assert_saved(|pdf, path| path == "report.pdf" && pdf.request.options.readiness.is_some());
# Ok::<(), spatie_pdf::Error>(())
# })?;
# Ok::<(), spatie_pdf::Error>(())
```

The readiness expression is sent to Gotenberg as its `waitForExpression` field. The HTTP timeout has at least the requested timeout plus five seconds of headroom. Configure the service's API timeout to allow enough time too. See [Waiting for readiness](../advanced-usage/waiting-for-readiness.md) for the full details.

## Headers and footers

Gotenberg supports repeating headers and footers on every page, just like the Browsershot and Cloudflare drivers. Header and footer HTML is sent as separate HTML documents to Gotenberg.

Note that Gotenberg requires header and footer HTML to be complete HTML documents. You can use CSS classes like `pageNumber` and `totalPages` for dynamic content:

```html
<html>
<head><style>p { font-size: 10px; }</style></head>
<body>
    <p>Page <span class="pageNumber"></span> of <span class="totalPages"></span></p>
</body>
</html>
```

Headers and footers do not inherit CSS from the main HTML. Set their font size explicitly and leave enough space in the top and bottom margins.

The adapter has a 60-second HTTP timeout and 64 MiB response limit by default. Redirects are not followed. Use `basic_auth` on the driver if your service requires authentication.

## Converting Office documents

Gotenberg's LibreOffice route can convert uploaded Office files (`.doc`, `.docx`, `.xls`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.rtf`, and similar formats) to PDF bytes using `convert_office` or `convert_office_with_options`:

```rust
# use std::io::{Read, Write};
# let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
# let addr = listener.local_addr()?;
# let pdf_body = spatie_pdf::testing::dummy_pdf()?;
# let server = std::thread::spawn(move || {
#     for _ in 0..3 {
#         let (mut stream, _) = listener.accept().unwrap();
#         let mut buf = [0u8; 4096];
#         let _ = stream.read(&mut buf);
#         write!(
#             stream,
#             "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/pdf\r\n\r\n",
#             pdf_body.len()
#         ).unwrap();
#         stream.write_all(&pdf_body).unwrap();
#     }
# });
# let docx_bytes = b"PK\x03\x04example-docx".to_vec();
# let xlsx_bytes = b"PK\x03\x04example-xlsx".to_vec();
use spatie_pdf::drivers::{GotenbergDriver, OfficeConversionOptions};

let driver = GotenbergDriver::new("http://localhost:3000");
# let driver = GotenbergDriver::new(format!("http://{addr}"));

let pdf = driver.convert_office("quote.docx", &docx_bytes)?;

let excerpt_pdf = driver.convert_office_with_options(
    "quote.docx",
    &docx_bytes,
    &OfficeConversionOptions::new()
        .landscape()
        .page_ranges("1-2")
        .pdfa("PDF/A-2b")
        .pdfua(),
)?;

let sheets_pdf = driver.convert_office_with_options(
    "summary.xlsx",
    &xlsx_bytes,
    &OfficeConversionOptions::new()
        .landscape()
        .single_page_sheets(),
)?;
# assert!(pdf.starts_with(b"%PDF-"));
# assert!(excerpt_pdf.starts_with(b"%PDF-"));
# assert!(sheets_pdf.starts_with(b"%PDF-"));
# server.join().unwrap();
# Ok::<(), spatie_pdf::Error>(())
```

`single_page_sheets()` puts each sheet, including hidden sheets, on its own page. It cannot be combined with `page_ranges()` because LibreOffice overrides page ranges in whole-sheet mode. `"PDF/A-4"` requires Gotenberg 8.39 or newer, and `"PDF/A-1b"` cannot be combined with `pdfua()`.

Both methods reuse the driver's base URL, Basic authentication, HTTP timeout, response size limit, and `%PDF-` output verification. Call them inside `tokio::task::spawn_blocking` from async handlers.

### Handling uploaded documents

Pass a plain filename such as `quote.docx`, not a filesystem path. The driver rejects empty content and filenames containing path separators, quotes, control characters, or leading or trailing whitespace. It sends the bytes you provide and does not open local files.

Validate allowed file types and upload sizes in your application before reading a document into memory. The driver's `max_bytes` limits the PDF response, not the upload, and conversion copies the input bytes into the multipart request.

Keep the Gotenberg URL in trusted application configuration. Run an up-to-date Gotenberg service with resource limits and restricted network access when processing untrusted documents. Filename validation does not sanitize document content or prevent LibreOffice from loading external resources.
