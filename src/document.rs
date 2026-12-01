use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{PdfEncryption, PdfMetadata, PdfOptions};

/// An application template and its serializable data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct View {
    /// Dot-separated template name, relative to `resources/views`.
    pub name: String,
    /// Values available to the template.
    pub data: Value,
}

/// Document settings retained by a builder and exposed to test assertions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PdfDocument {
    /// Body HTML, used when no body view is selected.
    pub html: String,
    /// Header HTML, used when no header view is selected.
    pub header_html: Option<String>,
    /// Footer HTML, used when no footer view is selected.
    pub footer_html: Option<String>,
    /// Body template.
    pub view: Option<View>,
    /// Header template.
    pub header_view: Option<View>,
    /// Footer template.
    pub footer_view: Option<View>,
    /// Page layout and renderer options.
    pub options: PdfOptions,
    /// Metadata applied after rendering.
    pub metadata: Option<PdfMetadata>,
    /// Encryption applied after metadata and post-processors.
    pub encryption: Option<PdfEncryption>,
    /// Response or attachment filename. Empty uses `document.pdf`.
    pub name: String,
}

/// Resolved HTML and options passed to a renderer or serialized onto the queue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderRequest {
    /// Body HTML after template rendering.
    pub html: String,
    /// Optional rendered header.
    pub header_html: Option<String>,
    /// Optional rendered footer.
    pub footer_html: Option<String>,
    /// Validated page layout and renderer options.
    pub options: PdfOptions,
}
