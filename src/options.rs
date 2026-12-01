use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// Rotation applied to the selected paper dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Orientation {
    /// Keep the selected paper orientation.
    #[default]
    Portrait,
    /// Rotate the selected paper orientation.
    Landscape,
}

/// Units for paper sizes and margins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Unit {
    /// CSS pixels at 96 pixels per inch.
    Pixel,
    /// Inches.
    Inch,
    /// Centimeters.
    Centimeter,
    /// Millimeters, the default unit.
    #[default]
    Millimeter,
}

impl Unit {
    /// CSS suffix for a dimension in this unit.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Pixel => "px",
            Self::Inch => "in",
            Self::Centimeter => "cm",
            Self::Millimeter => "mm",
        }
    }
    /// Convert a value from this unit to inches.
    pub fn inches(self, value: f64) -> f64 {
        value
            * match self {
                Self::Pixel => 1.0 / 96.0,
                Self::Inch => 1.0,
                Self::Centimeter => 1.0 / 2.54,
                Self::Millimeter => 1.0 / 25.4,
            }
    }
}

/// Standard paper sizes. An unset format renders on Letter paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// 8.5 × 11 inches.
    Letter,
    /// 8.5 × 14 inches.
    Legal,
    /// 11 × 17 inches.
    Tabloid,
    /// 17 × 11 inches.
    Ledger,
    /// ISO A0.
    A0,
    /// ISO A1.
    A1,
    /// ISO A2.
    A2,
    /// ISO A3.
    A3,
    /// ISO A4.
    A4,
    /// ISO A5.
    A5,
    /// ISO A6.
    A6,
}

impl Format {
    /// Width and height in inches before applying orientation.
    pub fn inches(self) -> (f64, f64) {
        match self {
            Self::Letter => (8.5, 11.0),
            Self::Legal => (8.5, 14.0),
            Self::Tabloid => (11.0, 17.0),
            Self::Ledger => (17.0, 11.0),
            Self::A0 => (33.1, 46.8),
            Self::A1 => (23.4, 33.1),
            Self::A2 => (16.54, 23.4),
            Self::A3 => (11.7, 16.54),
            Self::A4 => (8.27, 11.7),
            Self::A5 => (5.83, 8.27),
            Self::A6 => (4.13, 5.83),
        }
    }
}

/// Custom paper dimensions, which take precedence over a standard format.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PaperSize {
    /// Positive finite page width.
    pub width: f64,
    /// Positive finite page height.
    pub height: f64,
    /// Unit shared by both dimensions.
    pub unit: Unit,
}

/// Nonnegative page margins in a shared unit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Margins {
    /// Top margin.
    pub top: f64,
    /// Right margin.
    pub right: f64,
    /// Bottom margin.
    pub bottom: f64,
    /// Left margin.
    pub left: f64,
    /// Unit shared by all margins.
    pub unit: Unit,
}

/// A JavaScript condition a supporting renderer waits for before printing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Readiness {
    /// Expression evaluated until truthy.
    pub expression: String,
    /// Positive timeout in milliseconds.
    pub timeout_ms: u64,
}

/// Serializable renderer options. Validate before passing to a custom renderer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PdfOptions {
    /// Standard page format, defaulting to Letter when unset.
    pub format: Option<Format>,
    /// Custom dimensions overriding the standard format.
    pub paper_size: Option<PaperSize>,
    /// Page margins. Unset uses renderer defaults.
    pub margins: Option<Margins>,
    /// Page orientation, portrait by default.
    pub orientation: Orientation,
    /// Optional rendering scale between 0.1 and 2.0 inclusive.
    pub scale: Option<f64>,
    /// One-based pages or inclusive ranges separated by commas.
    pub page_ranges: Option<String>,
    /// Request accessibility tags from a supporting driver.
    pub tagged: bool,
    /// Request a document outline from a supporting driver.
    pub document_outline: bool,
    /// Optional JavaScript readiness condition.
    pub readiness: Option<Readiness>,
    /// Serializable Puppeteer options. Explicit values override mapped formatting.
    pub browser_options: std::collections::BTreeMap<String, serde_json::Value>,
}

impl PdfOptions {
    /// Check dimensions, margins, scale, page ranges, and readiness settings.
    ///
    /// # Errors
    /// Returns [`Error::Invalid`] for invalid or non-finite values.
    pub fn validate(&self) -> Result<()> {
        if let Some(paper) = self.paper_size {
            for value in [paper.width, paper.height] {
                if !value.is_finite() || value <= 0.0 {
                    return Err(Error::Invalid(
                        "paper dimensions must be finite and positive".into(),
                    ));
                }
            }
        }
        if let Some(margins) = self.margins {
            for value in [margins.top, margins.right, margins.bottom, margins.left] {
                if !value.is_finite() || value < 0.0 {
                    return Err(Error::Invalid(
                        "margins must be finite and nonnegative".into(),
                    ));
                }
            }
        }
        if let Some(scale) = self.scale
            && (!scale.is_finite() || !(0.1..=2.0).contains(&scale))
        {
            return Err(Error::Invalid("scale must be between 0.1 and 2.0".into()));
        }
        if let Some(ranges) = &self.page_ranges {
            if ranges.trim().is_empty() {
                return Err(Error::Invalid("empty page ranges".into()));
            }
            for range in ranges.split(',') {
                let range = range.trim();
                let (start, end) = range.split_once('-').unwrap_or((range, range));
                let (Ok(start), Ok(end)) = (start.parse::<u32>(), end.parse::<u32>()) else {
                    return Err(Error::Invalid("invalid page range".into()));
                };
                if start == 0 || start > end {
                    return Err(Error::Invalid("invalid page range".into()));
                }
            }
        }
        if let Some(ready) = &self.readiness
            && (ready.expression.trim().is_empty() || ready.timeout_ms == 0)
        {
            return Err(Error::Invalid(
                "readiness requires an expression and positive timeout".into(),
            ));
        }
        Ok(())
    }
    /// Effective width and height in inches, before applying orientation.
    pub fn dimensions_inches(&self) -> (f64, f64) {
        self.paper_size
            .map(|paper| {
                (
                    paper.unit.inches(paper.width),
                    paper.unit.inches(paper.height),
                )
            })
            .unwrap_or_else(|| self.format.unwrap_or(Format::Letter).inches())
    }
}

/// Optional PDF information dictionary fields. Non-ASCII strings use UTF-16BE.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfMetadata {
    /// Document title.
    pub title: Option<String>,
    /// Document author.
    pub author: Option<String>,
    /// Document subject.
    pub subject: Option<String>,
    /// Search keywords.
    pub keywords: Option<String>,
    /// Application that created the document.
    pub creator: Option<String>,
    /// Creation date in PDF date syntax, such as `D:20261123090000Z`.
    pub creation_date: Option<String>,
}

/// Reader permissions embedded in an encrypted PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Permission {
    /// Add annotations.
    Annotate,
    /// Assemble pages.
    Assemble,
    /// Copy document contents.
    Copy,
    /// Extract content for accessibility.
    Extract,
    /// Fill interactive forms.
    FillForms,
    /// Modify contents.
    Modify,
    /// Print the document.
    Print,
    /// Print at high resolution.
    PrintHighResolution,
}

/// Contains secrets. Debug deliberately omits them; queue serialization does not.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfEncryption {
    /// Password required to open the document.
    pub user_password: String,
    /// Owner password. Unset generates a random owner password.
    pub owner_password: Option<String>,
    /// Allowed reader operations. Unset permits all; an empty list permits none.
    pub permissions: Option<Vec<Permission>>,
}
impl std::fmt::Debug for PdfEncryption {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PdfEncryption")
            .field("permissions", &self.permissions)
            .finish_non_exhaustive()
    }
}
