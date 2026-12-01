---
title: Caching PDFs
weight: 6
---

`DefaultPdfCache` uses the real framework cache `Repository`. Select a configured store in an application context, then pass it to the builder. A cache lookup failure is returned to the caller rather than silently generating an uncached PDF.

```rust
# mod app { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/docs.rs")); }
# app::run(async || {
use spatie_pdf::{DefaultPdfCache, PdfBuilder, testing::FakeDriver};
use std::time::Duration;

let pdf = PdfBuilder::new(FakeDriver).html("<h1>Invoice 391</h1>")
    .cache_store(DefaultPdfCache {
        store: laravel::cache::store("memory")?,
        prefix: "pdf".into(),
    })
    .cache_for(Duration::from_secs(3600));
let bytes = pdf.generate_pdf_content().await?;
# assert_eq!(pdf.generate_pdf_content().await?, bytes);
# Ok(())
# })?;
# Ok::<(), spatie_pdf::Error>(())
```

Use a shared store for multiple workers; `memory` is application-local. The default TTL from `cache()` is one day. `cache_for` accepts a `Duration`, `cache_until` accepts a `SystemTime`, and `cache_until_timestamp` accepts Laravel's native `Timestamp`. Both deadline methods calculate a lifetime against `laravel::now()` when you configure the builder, so application time travel controls the result. Past deadlines and zero TTL never retain the value. The framework requires a finite TTL, so the old `cache_forever` method is removed rather than approximated with a large timeout.

```rust
# mod app { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/docs.rs")); }
# app::run(async || {
use laravel::time::{Dates, ToSpan};
use spatie_pdf::{PdfBuilder, testing::FakeDriver};

let pdf = PdfBuilder::new(FakeDriver)
    .html("<h1>spatie.be invoice</h1>")
    .cache_until_timestamp(laravel::now().plus(30.minutes()).timestamp());
# let _ = pdf;
# Ok(())
# })?;
# Ok::<(), spatie_pdf::Error>(())
```

Cache keys include rendered body, header/footer, options, metadata, encryption settings, and driver/encrypter/post-processor identities. Names and response headers do not affect PDF bytes. `cache_key` overrides the fingerprint, so include tenant and version identifiers yourself. `dont_cache` bypasses the cache.

Enable automatic caching with `LARAVEL_PDF_CACHE_AUTOMATIC=true` or `config.section_mut::<PdfConfig>().cache.automatic = true` in application configuration. Select the store and TTL with `LARAVEL_PDF_CACHE_STORE` and `LARAVEL_PDF_CACHE_TTL` (seconds), and set the prefix on the typed cache settings. Explicit builder cache stores and lifetimes take precedence; `.dont_cache()` opts out for one document. Without an explicit store, `.cache()` uses the configured store or the framework default. Custom storage drivers belong to the framework's cache extension API. Cache misses are not distributed locks. Queued generation is not cached.
