use super::{PdfDriver, identity, puppeteer_options};
use crate::{Error, Orientation, RenderRequest, Result};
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
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Error::ResponseTooLarge { limit });
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err(Error::InvalidOutput("PDF"));
    }
    Ok(bytes)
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
            html = format!(
                "<style>@page {{ size: {}{} {}{}; }}</style>{html}",
                paper.width,
                paper.unit.suffix(),
                paper.height,
                paper.unit.suffix()
            );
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
