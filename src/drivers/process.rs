use super::{PdfDriver, identity, puppeteer_options};
use crate::{Error, Orientation, RenderRequest, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    process::Command,
    time::Duration,
};
use wait_timeout::ChildExt;

fn execute(
    command: &mut Command,
    input: &[u8],
    timeout: Duration,
    signature: &[u8],
) -> Result<Vec<u8>> {
    let mut stdin = tempfile::tempfile()?;
    stdin.write_all(input)?;
    stdin.seek(SeekFrom::Start(0))?;
    let mut stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    let mut child = command
        .stdin(stdin)
        .stdout(stdout.try_clone()?)
        .stderr(stderr)
        .spawn()?;
    let status = match child.wait_timeout(timeout) {
        Ok(Some(status)) => status,
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Timeout);
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
    };
    if !status.success() {
        return Err(Error::Process(status));
    }
    stdout.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    stdout.take(64 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(Error::ResponseTooLarge {
            limit: 64 * 1024 * 1024,
        });
    }
    if !bytes.starts_with(signature) {
        return Err(Error::InvalidOutput(if signature == b"%PDF-" {
            "PDF"
        } else {
            "PNG"
        }));
    }
    Ok(bytes)
}

/// `WeasyPrint` may load local files and URLs. Render only trusted documents.
#[derive(Debug)]
pub struct WeasyPrintDriver {
    /// Executable path, resolved through PATH when relative.
    pub binary: PathBuf,
    /// Process deadline, 30 seconds by default.
    pub timeout: Duration,
    /// Additional arguments, passed directly without a shell.
    pub arguments: Vec<String>,
}
impl Default for WeasyPrintDriver {
    fn default() -> Self {
        Self {
            binary: "weasyprint".into(),
            timeout: Duration::from_secs(30),
            arguments: vec![],
        }
    }
}
impl PdfDriver for WeasyPrintDriver {
    fn generate_pdf(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        request.options.validate()?;
        let options = &request.options;
        if options.readiness.is_some()
            || options.scale.is_some()
            || options.page_ranges.is_some()
            || !options.browser_options.is_empty()
        {
            return Err(Error::Unsupported(
                "readiness, scale, page ranges or browser options on WeasyPrint",
            ));
        }
        let (mut width, mut height) = options.dimensions_inches();
        if options.orientation == Orientation::Landscape {
            std::mem::swap(&mut width, &mut height);
        }
        let margins = options
            .margins
            .map(|margin| {
                format!(
                    "margin: {}{} {}{} {}{} {}{};",
                    margin.top,
                    margin.unit.suffix(),
                    margin.right,
                    margin.unit.suffix(),
                    margin.bottom,
                    margin.unit.suffix(),
                    margin.left,
                    margin.unit.suffix()
                )
            })
            .unwrap_or_default();
        let css = format!(
            "@page {{ size: {width}in {height}in; {margins} @top-left {{ content: element(pdfHeader); }} @bottom-left {{ content: element(pdfFooter); }} }} .pdf-header {{ position: running(pdfHeader); }} .pdf-footer {{ position: running(pdfFooter); }} .pageNumber::before {{ content: counter(page); }} .totalPages::before {{ content: counter(pages); }}"
        );
        let directory = tempfile::tempdir()?;
        let stylesheet = directory.path().join("page.css");
        std::fs::write(&stylesheet, css)?;
        let html = format!(
            "<div class=\"pdf-header\">{}</div><div class=\"pdf-footer\">{}</div>{}",
            request.header_html.as_deref().unwrap_or_default(),
            request.footer_html.as_deref().unwrap_or_default(),
            request.html
        );
        let mut command = Command::new(&self.binary);
        command
            .args(&self.arguments)
            .arg("--stylesheet")
            .arg(stylesheet);
        if options.tagged {
            command.arg("--pdf-tags");
        }
        command.args(["-", "-"]);
        execute(&mut command, html.as_bytes(), self.timeout, b"%PDF-")
    }
    fn cache_identity(&self) -> String {
        identity("weasyprint", (&self.binary, &self.arguments))
    }
}

/// Engine selected by the PHP JSON/stdio bridge.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum PhpEngine {
    /// Local Browsershot and Puppeteer installation.
    Browsershot,
    /// DOMPDF HTML renderer.
    Dompdf,
    /// Browsershot's Lambda backend.
    Lambda,
}

/// Exact PHP engines, isolated behind a JSON/stdio bridge; no shell interpolation.
pub struct PhpBridgeDriver {
    /// PHP executable, `php` by default.
    pub php: PathBuf,
    /// Composer autoloader containing the selected engine.
    pub autoload: PathBuf,
    /// Rendering engine.
    pub engine: PhpEngine,
    /// Serializable settings forwarded to the selected bridge engine.
    pub config: serde_json::Value,
    /// Process deadline, 60 seconds by default.
    pub timeout: Duration,
}
impl PhpBridgeDriver {
    /// Configure a bridge engine with the application's Composer autoloader.
    pub fn new(engine: PhpEngine, autoload: impl Into<PathBuf>) -> Self {
        Self {
            php: "php".into(),
            autoload: autoload.into(),
            engine,
            config: serde_json::json!({}),
            timeout: Duration::from_secs(60),
        }
    }
}
impl PhpBridgeDriver {
    fn render(&self, request: &RenderRequest, output: &str) -> Result<Vec<u8>> {
        request.options.validate()?;
        if self.engine == PhpEngine::Dompdf
            && (request.options.readiness.is_some()
                || request.options.scale.is_some()
                || request.options.page_ranges.is_some()
                || request.options.tagged
                || request.options.document_outline
                || !request.options.browser_options.is_empty())
        {
            return Err(Error::Unsupported("browser-only options on DOMPDF"));
        }
        let input = serde_json::json!({"engine": self.engine, "autoload": self.autoload, "config": self.config, "request": request, "pdf_options": puppeteer_options(request), "output": output});
        let mut command = Command::new(&self.php);
        command.args(["-r", include_str!("../../bridges/render.php")]);
        let signature = if output == "png" {
            b"\x89PNG\r\n\x1a\n".as_slice()
        } else {
            b"%PDF-".as_slice()
        };
        execute(
            &mut command,
            &serde_json::to_vec(&input)?,
            self.timeout,
            signature,
        )
    }
}

impl PdfDriver for PhpBridgeDriver {
    fn generate_pdf(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        self.render(request, "pdf")
    }
    fn generate_png(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        if self.engine == PhpEngine::Dompdf {
            return Err(Error::Unsupported("PNG output on DOMPDF"));
        }
        self.render(request, "png")
    }
    fn cache_identity(&self) -> String {
        identity(
            "php",
            (&self.php, &self.autoload, self.engine, &self.config),
        )
    }
    fn supports_readiness(&self) -> bool {
        self.engine != PhpEngine::Dompdf
    }
}

impl std::fmt::Debug for PhpBridgeDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Bridge settings may include credentials for remote engines.
        f.debug_struct("PhpBridgeDriver")
            .field("php", &self.php)
            .field("engine", &self.engine)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}
