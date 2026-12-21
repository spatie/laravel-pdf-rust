use super::{PdfDriver, identity, puppeteer_options};
use crate::{Error, Orientation, RenderRequest, Result};
use html5gum::{DefaultEmitter, Token, Tokenizer};
use reqwest::blocking::{
    Client, Response,
    multipart::{Form, Part},
};
use std::{io::Read, time::Duration};

fn client(timeout: Duration) -> Result<Client> {
    Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::Backend("could not build HTTP client".into()))
}
fn is_timeout_io(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::TimedOut {
        return true;
    }
    let mut current: Option<&(dyn std::error::Error + 'static)> =
        error.get_ref().map(|inner| inner as _);
    while let Some(source) = current {
        if source
            .downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_timeout)
        {
            return true;
        }
        if source
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io_err| io_err.kind() == std::io::ErrorKind::TimedOut)
        {
            return true;
        }
        current = source.source();
    }
    false
}

fn response(response: reqwest::Result<Response>, limit: u64) -> Result<Vec<u8>> {
    let response = response.map_err(|error| {
        if error.is_timeout() {
            Error::Timeout
        } else {
            Error::Backend("PDF HTTP request failed".into())
        }
    })?;
    if !response.status().is_success() {
        return Err(Error::HttpStatus(response.status()));
    }
    let mut bytes = Vec::new();
    response
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| {
            if is_timeout_io(&error) {
                Error::Timeout
            } else {
                Error::Io(error)
            }
        })?;
    if bytes.len() as u64 > limit {
        return Err(Error::ResponseTooLarge { limit });
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err(Error::InvalidOutput("PDF"));
    }
    Ok(bytes)
}

// Tokenize so comments and raw-text elements cannot masquerade as the closing head tag.
// Keep the doctype first to preserve standards mode when the head is implicit.
fn inject_page_size_css(html: &str, style: &str) -> String {
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    emitter.naively_switch_states(true);
    let mut position = 0;
    for token in Tokenizer::new_with_emitter(html, emitter).flatten() {
        match token {
            Token::Doctype(doctype) if position == 0 => position = doctype.span.end,
            Token::EndTag(tag) if tag.name.as_ref() == b"head" => {
                position = tag.span.start;
                break;
            }
            _ => {}
        }
    }
    format!("{}{style}{}", &html[..position], &html[position..])
}

/// Credentials never appear in Debug or HTTP error bodies.
#[must_use]
pub struct CloudflareDriver {
    endpoint: String,
    token: String,
    /// HTTP deadline, 60 seconds by default.
    pub timeout: Duration,
    /// Maximum response size, 64 MiB by default.
    pub max_bytes: u64,
}
impl CloudflareDriver {
    /// Create a Cloudflare renderer, rejecting an empty token or invalid account identifier.
    pub fn new(account: &str, token: impl Into<String>) -> Result<Self> {
        let token = token.into();
        if account.is_empty()
            || !account
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            || token.is_empty()
        {
            return Err(Error::Invalid(
                "Cloudflare account and token required".into(),
            ));
        }
        Ok(Self {
            endpoint: format!(
                "https://api.cloudflare.com/client/v4/accounts/{account}/browser-rendering/pdf"
            ),
            token,
            timeout: Duration::from_secs(60),
            max_bytes: 64 * 1024 * 1024,
        })
    }
    /// Explicit endpoint override for application gateways and local protocol tests.
    pub fn endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }
}
impl PdfDriver for CloudflareDriver {
    fn generate_pdf(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        request.options.validate()?;
        if request.options.readiness.is_some() {
            return Err(Error::Unsupported("readiness on Cloudflare"));
        }
        let mut options = puppeteer_options(request);
        let mut html = request.html.clone();
        // Cloudflare does not accept Puppeteer's width/height fields.
        options.as_object_mut().expect("object").remove("width");
        options.as_object_mut().expect("object").remove("height");
        if let Some(paper) = request.options.paper_size {
            let style = format!(
                "<style>@page {{ size: {}{} {}{}; }}</style>",
                paper.width,
                paper.unit.suffix(),
                paper.height,
                paper.unit.suffix()
            );
            html = inject_page_size_css(&html, &style);
            options["preferCSSPageSize"] = true.into();
        } else {
            options["format"] = format!(
                "{:?}",
                request.options.format.unwrap_or(crate::Format::Letter)
            )
            .to_lowercase()
            .into();
        }
        response(
            client(self.timeout)?
                .post(&self.endpoint)
                .bearer_auth(&self.token)
                .json(&serde_json::json!({"html": html, "pdfOptions": options}))
                .send(),
            self.max_bytes,
        )
    }
    fn cache_identity(&self) -> String {
        identity("cloudflare", (&self.endpoint, &self.token))
    }
}

/// Options for converting Office documents (`.doc`, `.docx`, `.xls`, `.xlsx`, `.pptx`, `.odt`,
/// `.ods`, `.rtf`, etc.) to PDF via Gotenberg's `LibreOffice` route (`/forms/libreoffice/convert`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
#[must_use]
pub struct OfficeConversionOptions {
    /// Set the paper orientation to landscape.
    pub landscape: bool,
    /// One-based pages or ranges separated by commas (`nativePageRanges`), such as `"1-2,5"`,
    /// `"3-"`, or `"-3"`. Cannot be combined with `single_page_sheets`.
    pub page_ranges: Option<String>,
    /// Put each entire spreadsheet tab on a single page (`singlePageSheets`).
    ///
    /// In `LibreOffice`, whole-sheet mode includes hidden sheets and overrides `page_ranges`, so
    /// combining `single_page_sheets` with `page_ranges` is rejected during validation.
    pub single_page_sheets: bool,
    /// Convert output to a PDF/A archival profile (`"PDF/A-1b"`, `"PDF/A-2b"`, `"PDF/A-3b"`, or
    /// `"PDF/A-4"` on Gotenberg 8.39+).
    pub pdfa: Option<String>,
    /// Enable PDF for Universal Accessibility (`pdfua`). Cannot be combined with `"PDF/A-1b"`.
    pub pdfua: bool,
}

impl OfficeConversionOptions {
    /// Create default `LibreOffice` conversion options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the page orientation to landscape.
    pub fn landscape(mut self) -> Self {
        self.landscape = true;
        self
    }

    /// Limit converted output to specific 1-based pages or ranges, such as `"1-2,5"`, `"3-"`, or
    /// `"-3"`. Cannot be combined with [`OfficeConversionOptions::single_page_sheets`].
    pub fn page_ranges(mut self, ranges: impl Into<String>) -> Self {
        self.page_ranges = Some(ranges.into());
        self
    }

    /// Render each spreadsheet tab onto a single page.
    ///
    /// Note that `LibreOffice` includes hidden sheets in whole-sheet mode and ignores page ranges,
    /// so combining this option with [`OfficeConversionOptions::page_ranges`] returns
    /// [`Error::Invalid`].
    pub fn single_page_sheets(mut self) -> Self {
        self.single_page_sheets = true;
        self
    }

    /// Request a PDF/A archival profile (`"PDF/A-1b"`, `"PDF/A-2b"`, `"PDF/A-3b"`, or `"PDF/A-4"`
    /// on Gotenberg 8.39+).
    pub fn pdfa(mut self, profile: impl Into<String>) -> Self {
        self.pdfa = Some(profile.into());
        self
    }

    /// Enable PDF/UA universal accessibility output. Cannot be combined with `"PDF/A-1b"`.
    pub fn pdfua(mut self) -> Self {
        self.pdfua = true;
        self
    }

    /// Validate conversion options before contacting Gotenberg.
    ///
    /// # Errors
    /// Returns [`Error::Invalid`] when `page_ranges` or `pdfa` is malformed, or when incompatible
    /// options (`single_page_sheets` with `page_ranges`, or `"PDF/A-1b"` with `pdfua`) are set.
    pub fn validate(&self) -> Result<()> {
        if self.single_page_sheets && self.page_ranges.is_some() {
            return Err(Error::Invalid(
                "single_page_sheets cannot be combined with page_ranges".into(),
            ));
        }
        if let Some(ranges) = &self.page_ranges {
            validate_office_page_ranges(ranges)?;
        }
        if let Some(profile) = &self.pdfa {
            if !matches!(
                profile.as_str(),
                "PDF/A-1b" | "PDF/A-2b" | "PDF/A-3b" | "PDF/A-4"
            ) {
                return Err(Error::Invalid(
                    "pdfa profile must be PDF/A-1b, PDF/A-2b, PDF/A-3b, or PDF/A-4".into(),
                ));
            }
            if self.pdfua && profile == "PDF/A-1b" {
                return Err(Error::Invalid(
                    "PDF/A-1b cannot be combined with pdfua".into(),
                ));
            }
        }
        Ok(())
    }
}

fn parse_office_page(value: &str) -> Result<u32> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::Invalid("invalid page range".into()));
    }
    let page = value
        .parse::<u32>()
        .map_err(|_| Error::Invalid("invalid page range".into()))?;
    if page == 0 {
        return Err(Error::Invalid("invalid page range".into()));
    }
    Ok(page)
}

fn validate_office_page_ranges(ranges: &str) -> Result<()> {
    if ranges.trim().is_empty() {
        return Err(Error::Invalid("empty page ranges".into()));
    }
    for segment in ranges.split(',') {
        let segment = segment.trim();
        if segment.is_empty() {
            return Err(Error::Invalid("invalid page range".into()));
        }
        if let Some((start, end)) = segment.split_once('-') {
            let start = start.trim();
            let end = end.trim();
            match (start.is_empty(), end.is_empty()) {
                (true, true) => return Err(Error::Invalid("invalid page range".into())),
                (false, true) => {
                    parse_office_page(start)?;
                }
                (true, false) => {
                    parse_office_page(end)?;
                }
                (false, false) => {
                    let start = parse_office_page(start)?;
                    let end = parse_office_page(end)?;
                    if start > end {
                        return Err(Error::Invalid("invalid page range".into()));
                    }
                }
            }
        } else {
            parse_office_page(segment)?;
        }
    }
    Ok(())
}

fn validate_office_filename(filename: &str) -> Result<()> {
    let trimmed = filename.trim();
    if trimmed.is_empty()
        || trimmed != filename
        || filename == "."
        || filename == ".."
        || filename.contains(['/', '\\', '"', '\r', '\n', '\0'])
        || filename.chars().any(char::is_control)
    {
        return Err(Error::Invalid(
            "office filename must be a plain file name without path separators or control characters".into(),
        ));
    }
    Ok(())
}

/// Render through a Gotenberg service. Debug omits the URL and authentication.
#[must_use]
pub struct GotenbergDriver {
    url: String,
    auth: Option<(String, String)>,
    /// HTTP deadline, 60 seconds by default; extended for explicit readiness waits.
    pub timeout: Duration,
    /// Maximum response size, 64 MiB by default.
    pub max_bytes: u64,
}
impl GotenbergDriver {
    /// Connect to a service base URL, with or without a trailing slash.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into().trim_end_matches('/').into(),
            auth: None,
            timeout: Duration::from_secs(60),
            max_bytes: 64 * 1024 * 1024,
        }
    }
    /// Authenticate requests with HTTP Basic authentication.
    pub fn basic_auth(mut self, username: impl Into<String>, password: impl Into<String>) -> Self {
        self.auth = Some((username.into(), password.into()));
        self
    }

    /// Convert an Office document (`.doc`, `.docx`, `.xls`, `.xlsx`, `.pptx`, `.odt`, etc.) to
    /// PDF bytes through Gotenberg's `LibreOffice` endpoint (`/forms/libreoffice/convert`).
    ///
    /// This is a blocking call; run it on a Tokio blocking task in async applications.
    ///
    /// # Errors
    /// Returns [`Error::Invalid`] for an invalid filename or empty input, [`Error::Timeout`] on
    /// deadline expiry, [`Error::HttpStatus`] on non-2xx responses, [`Error::ResponseTooLarge`]
    /// when output exceeds `max_bytes`, or [`Error::InvalidOutput`] if the response is not a PDF.
    pub fn convert_office(&self, filename: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        self.convert_office_with_options(filename, bytes, &OfficeConversionOptions::new())
    }

    /// Convert an Office document to PDF bytes through Gotenberg's `LibreOffice` endpoint with
    /// explicit [`OfficeConversionOptions`].
    ///
    /// This is a blocking call; run it on a Tokio blocking task in async applications.
    ///
    /// # Errors
    /// Returns [`Error::Invalid`] for an invalid filename, empty input, or invalid options; or
    /// the same transport and response validation errors as [`GotenbergDriver::convert_office`].
    pub fn convert_office_with_options(
        &self,
        filename: &str,
        bytes: &[u8],
        options: &OfficeConversionOptions,
    ) -> Result<Vec<u8>> {
        validate_office_filename(filename)?;
        if bytes.is_empty() {
            return Err(Error::Invalid(
                "office document content cannot be empty".into(),
            ));
        }
        options.validate()?;

        let mut form = Form::new().part(
            "files",
            Part::bytes(bytes.to_vec()).file_name(filename.to_owned()),
        );
        if options.landscape {
            form = form.text("landscape", "true");
        }
        if let Some(ranges) = &options.page_ranges {
            form = form.text("nativePageRanges", ranges.clone());
        }
        if options.single_page_sheets {
            form = form.text("singlePageSheets", "true");
        }
        if let Some(profile) = &options.pdfa {
            form = form.text("pdfa", profile.clone());
        }
        if options.pdfua {
            form = form.text("pdfua", "true");
        }

        let mut http = client(self.timeout)?
            .post(format!("{}/forms/libreoffice/convert", self.url))
            .multipart(form);
        if let Some((username, password)) = &self.auth {
            http = http.basic_auth(username, Some(password));
        }
        response(http.send(), self.max_bytes)
    }
}
impl PdfDriver for GotenbergDriver {
    fn generate_pdf(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        request.options.validate()?;
        if !request.options.browser_options.is_empty() {
            return Err(Error::Unsupported("Puppeteer overrides on Gotenberg"));
        }
        let options = &request.options;
        let (width, height) = options.dimensions_inches();
        let mut form = Form::new()
            .part(
                "files",
                Part::text(request.html.clone()).file_name("index.html"),
            )
            .text("printBackground", "true")
            .text("paperWidth", format!("{width}in"))
            .text("paperHeight", format!("{height}in"))
            .text(
                "landscape",
                (options.orientation == Orientation::Landscape).to_string(),
            )
            .text("generateTaggedPdf", options.tagged.to_string())
            .text(
                "generateDocumentOutline",
                options.document_outline.to_string(),
            );
        if let Some(header) = &request.header_html {
            form = form.part("files", Part::text(header.clone()).file_name("header.html"));
        }
        if let Some(footer) = &request.footer_html {
            form = form.part("files", Part::text(footer.clone()).file_name("footer.html"));
        }
        if let Some(margins) = options.margins {
            for (name, value) in [
                ("marginTop", margins.top),
                ("marginRight", margins.right),
                ("marginBottom", margins.bottom),
                ("marginLeft", margins.left),
            ] {
                form = form.text(name, format!("{}{}", value, margins.unit.suffix()));
            }
        }
        if let Some(scale) = options.scale {
            form = form.text("scale", scale.to_string());
        }
        if let Some(ranges) = &options.page_ranges {
            form = form.text("nativePageRanges", ranges.clone());
        }
        let timeout = if let Some(ready) = &options.readiness {
            form = form.text("waitForExpression", ready.expression.clone());
            self.timeout
                .max(Duration::from_millis(ready.timeout_ms).saturating_add(Duration::from_secs(5)))
        } else {
            self.timeout
        };
        let mut http = client(timeout)?
            .post(format!("{}/forms/chromium/convert/html", self.url))
            .multipart(form);
        if let Some((username, password)) = &self.auth {
            http = http.basic_auth(username, Some(password));
        }
        response(http.send(), self.max_bytes)
    }
    fn cache_identity(&self) -> String {
        identity("gotenberg", (&self.url, &self.auth))
    }
    fn supports_readiness(&self) -> bool {
        true
    }
}

impl std::fmt::Debug for CloudflareDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudflareDriver")
            .field("timeout", &self.timeout)
            .field("max_bytes", &self.max_bytes)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for GotenbergDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GotenbergDriver")
            .field("timeout", &self.timeout)
            .field("max_bytes", &self.max_bytes)
            .finish_non_exhaustive()
    }
}
