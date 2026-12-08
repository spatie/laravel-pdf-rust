---
title: Using the Fulgur driver
weight: 6
---

The Fulgur driver renders HTML in your own process with [Fulgur](https://github.com/fulgur-rs/fulgur), a pure-Rust engine that combines the Blitz HTML/CSS engine (Stylo and Taffy) with the Krilla PDF writer. It needs no browser, subprocess, network service or system fonts.

It is meant for document-oriented HTML and CSS: invoices, receipts, statements and reports, including right-to-left Arabic documents. It does not run JavaScript and does not aim for Chromium parity. It is optional and never the default driver.

## Getting started

Enable the `fulgur` feature:

```sh
cargo add spatie-laravel-pdf --features fulgur
```

Give the driver a directory of fonts and, if your documents load stylesheets or images, a directory of assets:

```rust
# #[cfg(feature = "fulgur")]
# {
use spatie_pdf::drivers::{FulgurConfig, FulgurDriver};
use spatie_pdf::{Format, pdf};

let driver = FulgurDriver::new(FulgurConfig {
    font_directory: Some("resources/fonts".into()),
    asset_directory: Some("resources/pdf".into()),
});
# let driver = FulgurDriver::new(FulgurConfig {
#     font_directory: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fulgur/fonts").into()),
#     asset_directory: None,
# });
# tokio::runtime::Runtime::new()?.block_on(async {
let bytes = pdf(driver)
    .html("<h1>Invoice 391</h1>")
    .format(Format::A4)
    .generate_pdf_content()
    .await?;
# assert!(bytes.starts_with(b"%PDF-"));
# Ok::<(), spatie_pdf::Error>(())
# })?;
# }
# Ok::<(), spatie_pdf::Error>(())
```

The builder runs the driver on a blocking task, as it does for every driver.

With `service_provider(factory)`, the feature registers the driver as `fulgur` and reads its directories from the environment:

```sh
LARAVEL_PDF_DRIVER=fulgur
LARAVEL_PDF_FULGUR_FONT_DIR=/app/resources/fonts
LARAVEL_PDF_FULGUR_ASSET_DIR=/app/resources/pdf
```

Change the typed `FulgurConfig` section in `with_config`, or register your own `fulgur` driver on the factory to replace the configured one. To use Fulgur for some documents only, select it per document:

```rust
# mod app { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/docs.rs")); }
# app::run(async || {
# let (mut pdf, fake) = app::setup();
# #[cfg(feature = "fulgur")]
# pdf.register_driver("fulgur", spatie_pdf::drivers::FulgurDriver::default());
# #[cfg(not(feature = "fulgur"))]
# pdf.register_driver("fulgur", spatie_pdf::testing::FakeDriver);
# let invoice = app::Invoice::factory().create();
use serde_json::json;
use spatie_pdf::Format;

pdf.driver("fulgur")?
    .view("pdfs.invoice", json!({"invoice": invoice}))
    .format(Format::A4)
    .save("invoice.pdf").await?;
# fake.assert_saved(|_, path| path == "invoice.pdf");
# Ok::<(), spatie_pdf::Error>(())
# })?;
# Ok::<(), spatie_pdf::Error>(())
```

## Fonts

Every TrueType, OpenType or WOFF2 file directly inside `font_directory` is loaded for each render and embedded as a subset of the glyphs the document uses. The driver never reads system fonts, so the same document renders the same way on every worker. Rendering fails with `Error::Invalid` when no font directory is set or the directory holds no fonts.

Refer to fonts by their family names, for example `font-family: "Noto Naskh Arabic", "Noto Sans"`. Text without a `font-family` uses every configured family, in file-name order. The generic families `serif`, `sans-serif` and `monospace` do not resolve to a font, so text that asks only for a generic family is not drawn.

For Arabic, ship a font that covers Arabic, such as [Noto Naskh Arabic](https://fonts.google.com/noto/specimen/Noto+Naskh+Arabic), next to a Latin font. Letters join, lam-alef ligatures and diacritics are shaped, `dir="rtl"` sets the text direction and table column order, and mixed Arabic, Latin and numbers follow the Unicode bidirectional algorithm.

## Assets

Documents can load stylesheets (`<link rel="stylesheet">` and `@import`) and PNG, JPEG, GIF or SVG images (`<img>` and CSS `url()`) from `asset_directory`, using paths relative to that directory. Files outside it, including through `..` or a symbolic link, are refused. Without an asset directory, documents cannot read any file.

Remote URLs are never fetched: `http:`, `https:` and every other non-file URL is ignored. Images you load yourself can be embedded with [`inlined_image`](../basic-usage/formatting-pdfs.md). Give an inlined image sized by CSS both a width and a height; one without either gets its pixel size.

## Supported options

- `format()` for every paper format, at its exact ISO or US size
- `paper_size()` for custom dimensions in any unit
- `landscape()` / `orientation()`
- `margins()`. Unset margins use the document's `@page { margin }`, or 20 mm
- `tagged()` for a tagged PDF
- `document_outline()` for bookmarks built from the headings
- `meta()`, `encrypt()` and post-processors, applied after rendering as with every driver

These return `Error::Unsupported` instead of being ignored: `header_html()`, `footer_html()`, `header_view()`, `footer_view()`, `scale()`, `page_ranges()`, `wait_until_ready()` / `wait_for()`, `browser_options()` and PNG output.

## Headers, footers and page numbers

Put running headers and footers in the document's CSS as page margin boxes instead:

```css
@page {
    @top-center { content: "Invoice INV-2026-0042"; text-align: center; }
    @bottom-center {
        content: "صفحة " counter(page) " من " counter(pages);
        font-family: "Noto Naskh Arabic";
        text-align: center;
    }
}
```

Margin boxes accept strings, `counter(page)`, `counter(pages)` and named strings (`string-set`). Set `text-align: center` on centred boxes.

## Supported HTML and CSS

Fulgur parses HTML5 and resolves CSS with Stylo, Firefox's style engine, and lays it out with Taffy. [Fulgur's CSS support page](https://github.com/fulgur-rs/fulgur/blob/main/docs/css-support.md) lists the details. In short:

- Block, inline, flexbox, grid and table layout, absolute and fixed positioning, multi-column layout and `transform`
- Fonts, colours, borders, backgrounds and gradients, `box-shadow` and opacity
- Paged media: `@page` size and margins, `:first`, `:left` and `:right`, named pages, `break-before`, `break-after`, `break-inside`, orphans and widows
- Table headers (`<thead>`) repeated on every page a table spans
- Margin boxes, page counters and named strings
- Inline SVG, links and internal destinations
- Arabic and other complex scripts, bidirectional text and right-to-left tables

## Limitations

- JavaScript does not run.
- Running elements (`position: running()`) are also painted in the page body. Use margin-box content instead.
- On right-hand pages, `@top-right` and other right-side margin boxes can be placed incorrectly.
- `text-shadow` and inset `box-shadow` are not painted. WebP images are not supported.
- `<img>` must use a path relative to the asset directory, not an absolute `file:` URL.
- On Windows, linked stylesheets (`<link>` and `@import`) do not load from the asset directory yet. Images do, and files outside the directory are refused on every platform.
- Text in inline `<svg>` elements can use system fonts, because Blitz parses SVG with its own font database.
- Text extraction keeps logical Unicode code points rather than presentation forms, but extractors such as `pdftotext` can still insert spaces inside Arabic words and put a mark before its letter ([LaurenzV/krilla#501](https://github.com/LaurenzV/krilla/issues/501)).
- Blitz writes HTML parse errors, such as `ERROR: Unexpected token`, to standard output.
