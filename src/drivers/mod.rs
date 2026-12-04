//! Blocking renderer adapters. Call from a blocking worker in async applications.
mod chrome;
#[cfg(feature = "fulgur")]
mod fulgur;
mod http;
mod process;
pub use chrome::{ChromeConfig, ChromeDriver};
#[cfg(feature = "fulgur")]
pub use fulgur::{FulgurConfig, FulgurDriver};
pub use http::{CloudflareDriver, GotenbergDriver};
pub use process::{PhpBridgeDriver, PhpEngine, WeasyPrintDriver};

use crate::{RenderRequest, Result};
use sha2::{Digest, Sha256};

/// Blocking renderer extension point. Builders run generation on a Tokio blocking task.
pub trait PdfDriver: Send + Sync {
    /// Render the resolved request to bytes beginning with a PDF signature.
    fn generate_pdf(&self, request: &RenderRequest) -> Result<Vec<u8>>;
    /// Browser screenshots for `.save("document.png")`.
    fn generate_png(&self, _request: &RenderRequest) -> Result<Vec<u8>> {
        Err(crate::Error::Unsupported("PNG output on this driver"))
    }
    /// Stable across workers, different for every output-affecting configuration.
    fn cache_identity(&self) -> String;
    /// Whether this renderer implements JavaScript readiness conditions.
    fn supports_readiness(&self) -> bool {
        false
    }
    /// Render directly to a local path without builder caching or post-processing.
    fn save_pdf(&self, request: &RenderRequest, path: &std::path::Path) -> Result<()> {
        std::fs::write(path, self.generate_pdf(request)?)?;
        Ok(())
    }
}

pub(crate) fn identity(name: &str, config: impl serde::Serialize) -> String {
    // Serialization of our concrete configuration structs cannot fail.
    format!(
        "{name}:{}",
        hex::encode(Sha256::digest(
            serde_json::to_vec(&config).expect("serializable driver configuration")
        ))
    )
}

pub(crate) fn puppeteer_options(request: &RenderRequest) -> serde_json::Value {
    use serde_json::json;
    let options = &request.options;
    let (width, height) = options.dimensions_inches();
    let mut result = json!({"printBackground": true, "width": format!("{width}in"), "height": format!("{height}in"), "landscape": options.orientation == crate::Orientation::Landscape, "tagged": options.tagged, "outline": options.document_outline});
    if let Some(scale) = options.scale {
        result["scale"] = json!(scale);
    }
    if let Some(ranges) = &options.page_ranges {
        result["pageRanges"] = json!(ranges);
    }
    if let Some(margins) = options.margins {
        let unit = margins.unit.suffix();
        result["margin"] = json!({"top": format!("{}{unit}", margins.top), "right": format!("{}{unit}", margins.right), "bottom": format!("{}{unit}", margins.bottom), "left": format!("{}{unit}", margins.left)});
    }
    if request.header_html.is_some() || request.footer_html.is_some() {
        result["displayHeaderFooter"] = json!(true);
        result["headerTemplate"] = json!(request.header_html.as_deref().unwrap_or("<span></span>"));
        result["footerTemplate"] = json!(request.footer_html.as_deref().unwrap_or("<span></span>"));
    }
    for (key, value) in &options.browser_options {
        result[key] = value.clone();
    }
    result
}
