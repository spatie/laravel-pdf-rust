use super::{PdfDriver, identity};
use crate::{Error, Orientation, RenderRequest, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

/// Native Chromium process configuration.
#[derive(Clone, Serialize, Deserialize)]
pub struct ChromeConfig {
    /// Executable path, `chromium` by default.
    pub binary: PathBuf,
    /// Disable sandboxing only on an already isolated worker.
    pub no_sandbox: bool,
    /// Deadline for browser startup, 30 seconds by default.
    pub startup_timeout: Duration,
    /// Deadline for each `DevTools` operation, 30 seconds by default.
    pub operation_timeout: Duration,
    /// Extra Chromium arguments, passed without a shell.
    pub flags: Vec<String>,
    /// Environment overrides for the browser process. Debug omits these values.
    pub environment: BTreeMap<String, String>,
}
impl Default for ChromeConfig {
    fn default() -> Self {
        Self {
            binary: "chromium".into(),
            no_sandbox: false,
            startup_timeout: Duration::from_secs(30),
            operation_timeout: Duration::from_secs(30),
            flags: vec![],
            environment: BTreeMap::new(),
        }
    }
}

/// Renders trusted HTML. Browser subresources can access the worker's network.
#[derive(Debug)]
pub struct ChromeDriver {
    /// Browser process and protocol settings.
    pub config: ChromeConfig,
}
impl ChromeDriver {
    /// Use the worker's network and filesystem access for trusted documents.
    pub fn trusted_network(config: ChromeConfig) -> Self {
        Self { config }
    }
}
struct Browser(Child);
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Cdp {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    id: u64,
    timeout: Duration,
}
impl Cdp {
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        let deadline = Instant::now() + self.timeout;
        self.socket
            .send(Message::Text(
                json!({"id": self.id, "method": method, "params": params})
                    .to_string()
                    .into(),
            ))
            .map_err(|_| Error::Backend("Chrome disconnected".into()))?;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout);
            }
            if let MaybeTlsStream::Plain(stream) = self.socket.get_mut() {
                stream.set_read_timeout(Some(remaining))?;
            }
            let message = self.socket.read().map_err(|error| match error {
                tungstenite::Error::Io(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    Error::Timeout
                }
                _ => Error::Backend("Chrome protocol read failed".into()),
            })?;
            if let Message::Text(text) = message {
                let value: Value = serde_json::from_str(&text)?;
                if value["id"] != self.id {
                    continue;
                }
                if value.get("error").is_some() {
                    return Err(Error::Backend(format!("Chrome rejected {method}")));
                }
                return Ok(value["result"].clone());
            }
        }
    }
}
impl ChromeDriver {
    fn render(&self, request: &RenderRequest, method: &str) -> Result<Vec<u8>> {
        request.options.validate()?;
        if !request.options.browser_options.is_empty() {
            return Err(Error::Unsupported(
                "Puppeteer overrides on native Chrome; use ChromeConfig",
            ));
        }
        let directory = tempfile::tempdir()?;
        let mut command = Command::new(&self.config.binary);
        command
            .args([
                "--headless=new",
                "--disable-gpu",
                "--disable-dev-shm-usage",
                "--no-first-run",
                "--no-default-browser-check",
                "--remote-debugging-port=0",
            ])
            .arg(format!("--user-data-dir={}", directory.path().display()))
            .args(&self.config.flags)
            .envs(&self.config.environment)
            .arg("about:blank")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if self.config.no_sandbox {
            command.arg("--no-sandbox");
        }
        let mut browser = Browser(command.spawn()?);
        let deadline = Instant::now() + self.config.startup_timeout;
        let port = loop {
            if let Ok(text) = std::fs::read_to_string(directory.path().join("DevToolsActivePort"))
                && let Some(port) = text
                    .lines()
                    .next()
                    .and_then(|port| port.parse::<u16>().ok())
            {
                break port;
            }
            if browser.0.try_wait()?.is_some() {
                return Err(Error::Backend("Chrome exited during startup".into()));
            }
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let client = reqwest::blocking::Client::builder()
            .timeout(self.config.operation_timeout)
            .no_proxy()
            .build()
            .map_err(|_| Error::Backend("Chrome discovery client failed".into()))?;
        let pages: Value = client
            .get(format!("http://127.0.0.1:{port}/json/list"))
            .send()
            .and_then(reqwest::blocking::Response::json)
            .map_err(|_| Error::Backend("Chrome page discovery failed".into()))?;
        let endpoint = pages
            .as_array()
            .and_then(|pages| pages.iter().find(|page| page["type"] == "page"))
            .and_then(|page| page["webSocketDebuggerUrl"].as_str())
            .ok_or_else(|| Error::Backend("Chrome did not create a page".into()))?;
        let (socket, _) = tungstenite::connect(endpoint)
            .map_err(|_| Error::Backend("Chrome websocket connection failed".into()))?;
        let mut cdp = Cdp {
            socket,
            id: 0,
            timeout: self.config.operation_timeout,
        };
        cdp.call("Page.enable", json!({}))?;
        let frame = cdp.call("Page.getFrameTree", json!({}))?["frameTree"]["frame"]["id"].clone();
        cdp.call(
            "Page.setDocumentContent",
            json!({"frameId": frame, "html": request.html}),
        )?;
        let ready_deadline = Instant::now()
            + request
                .options
                .readiness
                .as_ref()
                .map_or(self.config.operation_timeout, |ready| {
                    Duration::from_millis(ready.timeout_ms)
                });
        loop {
            let remaining = ready_deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout);
            }
            cdp.timeout = self.config.operation_timeout.min(remaining);
            let expression = request
                .options
                .readiness
                .as_ref()
                .map_or("document.readyState === 'complete'", |ready| {
                    ready.expression.as_str()
                });
            let result = cdp.call("Runtime.evaluate", json!({"expression": format!("(() => {{ try {{ return Boolean({expression}); }} catch (_) {{ return false; }} }})()"), "returnByValue": true}))?;
            if result["result"]["value"] == true {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        cdp.timeout = self.config.operation_timeout;
        cdp.call("Runtime.evaluate", json!({"expression": "document.fonts.ready.then(() => true)", "awaitPromise": true, "returnByValue": true}))?;
        if method == "Page.captureScreenshot" {
            let result = cdp.call(
                method,
                json!({"format": "png", "captureBeyondViewport": true}),
            )?;
            return STANDARD
                .decode(
                    result["data"]
                        .as_str()
                        .ok_or_else(|| Error::Backend("Chrome returned no PNG".into()))?,
                )
                .map_err(|_| Error::Backend("Chrome returned invalid PNG encoding".into()));
        }
        let options = &request.options;
        let (width, height) = options.dimensions_inches();
        let mut params = json!({"printBackground": true, "paperWidth": width, "paperHeight": height, "landscape": options.orientation == Orientation::Landscape, "generateTaggedPDF": options.tagged, "generateDocumentOutline": options.document_outline});
        if let Some(scale) = options.scale {
            params["scale"] = json!(scale);
        }
        if let Some(ranges) = &options.page_ranges {
            params["pageRanges"] = json!(ranges);
        }
        if let Some(margins) = options.margins {
            for (name, value) in [
                ("marginTop", margins.top),
                ("marginRight", margins.right),
                ("marginBottom", margins.bottom),
                ("marginLeft", margins.left),
            ] {
                params[name] = json!(margins.unit.inches(value));
            }
        }
        if request.header_html.is_some() || request.footer_html.is_some() {
            params["displayHeaderFooter"] = true.into();
            params["headerTemplate"] =
                json!(request.header_html.as_deref().unwrap_or("<span></span>"));
            params["footerTemplate"] =
                json!(request.footer_html.as_deref().unwrap_or("<span></span>"));
        }
        let result = cdp.call(method, params)?;
        STANDARD
            .decode(
                result["data"]
                    .as_str()
                    .ok_or_else(|| Error::Backend("Chrome returned no PDF".into()))?,
            )
            .map_err(|_| Error::Backend("Chrome returned invalid PDF encoding".into()))
    }
}

impl PdfDriver for ChromeDriver {
    fn generate_pdf(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        self.render(request, "Page.printToPDF")
    }
    fn generate_png(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        self.render(request, "Page.captureScreenshot")
    }
    fn cache_identity(&self) -> String {
        identity("chrome", &self.config)
    }
    fn supports_readiness(&self) -> bool {
        true
    }
}

impl std::fmt::Debug for ChromeConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChromeConfig")
            .field("binary", &self.binary)
            .field("no_sandbox", &self.no_sandbox)
            .field("startup_timeout", &self.startup_timeout)
            .field("operation_timeout", &self.operation_timeout)
            .finish_non_exhaustive()
    }
}
