#![doc = include_str!("../README.md")]

mod builder;
pub mod config;
mod document;
pub mod drivers;
mod error;
mod factory;
mod options;
mod processing;
mod queue;
pub mod testing;

#[cfg(doctest)]
mod doc_examples {
    include!(concat!(env!("OUT_DIR"), "/doc_examples.rs"));
}

pub use builder::{DefaultPdfCache, PdfBuilder, pdf};
pub use config::{PdfCacheConfig, PdfConfig};
pub use document::{PdfDocument, RenderRequest, View};
pub use error::{Error, Result};
pub use factory::{PdfFactory, service_provider};
pub use options::*;
pub use processing::{DefaultPdfEncrypter, PdfEncrypter, PdfPostProcessor, decrypt, decrypt_file};
pub use queue::GeneratePdfJob;

/// HTML that starts a new printed page.
pub const PAGE_BREAK: &str = "<div style=\"page-break-after: always;\"></div>";
/// Header or footer placeholder for the current page number.
pub const PAGE_NUMBER: &str = "<span class=\"pageNumber\"></span>";
/// Header or footer placeholder for the document's page count.
pub const TOTAL_PAGES: &str = "<span class=\"totalPages\"></span>";

/// Inline bytes explicitly loaded by the application. No implicit URL or file access.
pub fn inlined_image(bytes: &[u8], mime: &str) -> Result<String> {
    use base64::Engine;
    if !matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/svg+xml"
    ) {
        return Err(Error::Invalid("unsupported image MIME type".into()));
    }
    Ok(format!(
        "<img src=\"data:{mime};base64,{}\">",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}
