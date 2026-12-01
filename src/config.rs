//! Application-local PDF settings. Environment parsing uses the framework's validation.

use std::{path::PathBuf, sync::Arc, time::Duration};

use laravel::config::Env;
use serde::Serialize;

use crate::{Error, Result, drivers::*};

/// Provider defaults. An unset driver preserves the factory supplied by the application.
#[derive(Clone, Default)]
pub struct PdfConfig {
    /// Built-in or registered driver name. Unset preserves factory defaults.
    pub driver: Option<String>,
    /// PDF cache defaults.
    pub cache: PdfCacheConfig,
    /// Native Chromium configuration.
    pub chrome: ChromeConfig,
    /// Cloudflare account credentials.
    pub cloudflare: CloudflareConfig,
    /// Gotenberg endpoint and authentication.
    pub gotenberg: GotenbergConfig,
    /// `WeasyPrint` process configuration.
    pub weasyprint: WeasyPrintConfig,
    /// PHP executable, autoloader, and bridge options.
    pub php: PhpConfig,
}

/// Application-wide cache defaults, overridden by per-document settings.
#[derive(Debug, Clone)]
pub struct PdfCacheConfig {
    /// Cache without an explicit builder opt-in. Disabled by default.
    pub automatic: bool,
    /// Named framework cache store. Unset uses the framework default.
    pub store: Option<String>,
    /// Namespace prepended to cache keys.
    pub prefix: String,
    /// Finite cache lifetime, one day by default.
    pub ttl: Duration,
}

impl Default for PdfCacheConfig {
    fn default() -> Self {
        Self {
            automatic: false,
            store: None,
            prefix: "laravel-pdf".into(),
            ttl: Duration::from_secs(86400),
        }
    }
}

/// Cloudflare credentials. Debug omits the API token.
#[derive(Clone, Default)]
pub struct CloudflareConfig {
    /// Browser Rendering account identifier.
    pub account_id: String,
    /// API token with Browser Rendering permissions. Never logged by Debug.
    pub api_token: String,
}

/// Gotenberg connection settings. Debug omits authentication and the endpoint URL.
#[derive(Clone)]
pub struct GotenbergConfig {
    /// Service base URL, defaulting to port 3000 on localhost.
    pub url: String,
    /// Optional HTTP Basic authentication username.
    pub username: Option<String>,
    /// Optional HTTP Basic authentication password.
    pub password: Option<String>,
}

impl Default for GotenbergConfig {
    fn default() -> Self {
        Self {
            url: "http://localhost:3000".into(),
            username: None,
            password: None,
        }
    }
}

/// `WeasyPrint` executable settings, shared with [`WeasyPrintDriver`] defaults.
#[derive(Debug, Clone)]
pub struct WeasyPrintConfig {
    /// Executable path, resolved through PATH when relative.
    pub binary: PathBuf,
    /// Process deadline, 30 seconds by default.
    pub timeout: Duration,
    /// Additional process arguments, passed without shell interpolation.
    pub arguments: Vec<String>,
}

impl Default for WeasyPrintConfig {
    fn default() -> Self {
        let driver = WeasyPrintDriver::default();
        Self {
            binary: driver.binary,
            timeout: driver.timeout,
            arguments: driver.arguments,
        }
    }
}

/// PHP bridge executable and engine-specific configuration.
#[derive(Debug, Clone)]
pub struct PhpConfig {
    /// PHP executable, `php` by default.
    pub binary: PathBuf,
    /// Composer autoloader path, `vendor/autoload.php` by default.
    pub autoload: PathBuf,
    /// Browsershot and Lambda bridge settings.
    pub browsershot: BrowsershotConfig,
    /// DOMPDF bridge settings.
    pub dompdf: DompdfConfig,
}

impl Default for PhpConfig {
    fn default() -> Self {
        Self {
            binary: "php".into(),
            autoload: "vendor/autoload.php".into(),
            browsershot: BrowsershotConfig::default(),
            dompdf: DompdfConfig::default(),
        }
    }
}

/// Options passed to the PHP Browsershot bridge.
#[derive(Debug, Clone, Serialize)]
pub struct BrowsershotConfig {
    /// Node.js executable override.
    pub node_binary: Option<PathBuf>,
    /// npm executable override.
    pub npm_binary: Option<PathBuf>,
    /// Process PATH additions for the bridge.
    pub include_path: Option<String>,
    /// Chrome executable override.
    pub chrome_path: Option<PathBuf>,
    /// Directory containing Puppeteer.
    pub node_modules_path: Option<PathBuf>,
    /// Browsershot script override.
    pub bin_path: Option<PathBuf>,
    /// Temporary file directory override.
    pub temp_path: Option<PathBuf>,
    /// Pass options through a temporary file. Enabled by default.
    pub write_options_to_file: bool,
    /// Disable the Chrome sandbox only on an already isolated worker.
    pub no_sandbox: bool,
}

impl Default for BrowsershotConfig {
    fn default() -> Self {
        Self {
            node_binary: None,
            npm_binary: None,
            include_path: None,
            chrome_path: None,
            node_modules_path: None,
            bin_path: None,
            temp_path: None,
            write_options_to_file: true,
            no_sandbox: false,
        }
    }
}

/// Options passed to DOMPDF. Remote loading is disabled by default.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DompdfConfig {
    /// Permit remote resources in trusted documents.
    pub is_remote_enabled: bool,
    /// Restrict local resource access to this directory.
    pub chroot: Option<PathBuf>,
    /// Font directory override.
    pub font_dir: Option<PathBuf>,
    /// Writable font-cache directory override.
    pub font_cache: Option<PathBuf>,
}

impl PdfConfig {
    /// Read application-local environment defaults and register parse errors with [`Env`].
    pub fn from_env(env: &Env) -> Self {
        let mut config = Self {
            driver: env.get("LARAVEL_PDF_DRIVER"),
            ..Self::default()
        };
        config.cache.automatic = env.get("LARAVEL_PDF_CACHE_AUTOMATIC").unwrap_or(false);
        config.cache.store = env.get("LARAVEL_PDF_CACHE_STORE");
        config.cache.ttl = Duration::from_secs(env.get("LARAVEL_PDF_CACHE_TTL").unwrap_or(86400));
        config.chrome.binary = env
            .get("LARAVEL_PDF_CHROME_BINARY")
            .unwrap_or(config.chrome.binary);
        config.chrome.no_sandbox = env.get("LARAVEL_PDF_CHROME_NO_SANDBOX").unwrap_or(false);
        config.chrome.startup_timeout =
            Duration::from_secs(env.get("LARAVEL_PDF_CHROME_STARTUP_TIMEOUT").unwrap_or(30));
        if let Some(timeout) = env.get("LARAVEL_PDF_CHROME_OPERATION_TIMEOUT") {
            config.chrome.operation_timeout = Duration::from_millis(timeout);
        }
        config.cloudflare.account_id = env.get("CLOUDFLARE_ACCOUNT_ID").unwrap_or_default();
        config.cloudflare.api_token = env.get("CLOUDFLARE_API_TOKEN").unwrap_or_default();
        config.gotenberg.url = env.get("GOTENBERG_URL").unwrap_or(config.gotenberg.url);
        config.gotenberg.username = env.get("GOTENBERG_USERNAME");
        config.gotenberg.password = env.get("GOTENBERG_PASSWORD");
        config.weasyprint.binary = env
            .get("LARAVEL_PDF_WEASYPRINT_BINARY")
            .unwrap_or(config.weasyprint.binary);
        config.php.binary = env
            .get("LARAVEL_PDF_PHP_BINARY")
            .unwrap_or(config.php.binary);
        config.php.autoload = env
            .get("LARAVEL_PDF_PHP_AUTOLOAD")
            .unwrap_or(config.php.autoload);
        config.php.browsershot = BrowsershotConfig {
            node_binary: env.get("LARAVEL_PDF_NODE_BINARY"),
            npm_binary: env.get("LARAVEL_PDF_NPM_BINARY"),
            include_path: env.get("LARAVEL_PDF_INCLUDE_PATH"),
            chrome_path: env.get("LARAVEL_PDF_CHROME_PATH"),
            node_modules_path: env.get("LARAVEL_PDF_NODE_MODULES_PATH"),
            bin_path: env.get("LARAVEL_PDF_BIN_PATH"),
            temp_path: env.get("LARAVEL_PDF_TEMP_PATH"),
            write_options_to_file: env.get("LARAVEL_PDF_WRITE_OPTIONS_TO_FILE").unwrap_or(true),
            no_sandbox: env.get("LARAVEL_PDF_NO_SANDBOX").unwrap_or(false),
        };
        config.php.dompdf = DompdfConfig {
            is_remote_enabled: env
                .get("LARAVEL_PDF_DOMPDF_REMOTE_ENABLED")
                .unwrap_or(false),
            chroot: env.get("LARAVEL_PDF_DOMPDF_CHROOT"),
            font_dir: env.get("LARAVEL_PDF_DOMPDF_FONT_DIR"),
            font_cache: env.get("LARAVEL_PDF_DOMPDF_FONT_CACHE"),
        };
        config
    }

    pub(crate) fn driver(&self, name: &str) -> Result<Arc<dyn PdfDriver>> {
        match name {
            "chrome" => Ok(Arc::new(ChromeDriver::trusted_network(self.chrome.clone()))),
            "cloudflare" => Ok(Arc::new(CloudflareDriver::new(
                &self.cloudflare.account_id,
                &self.cloudflare.api_token,
            )?)),
            "gotenberg" => {
                let mut driver = GotenbergDriver::new(&self.gotenberg.url);
                if let Some(username) = &self.gotenberg.username {
                    driver = driver.basic_auth(
                        username,
                        self.gotenberg.password.as_deref().unwrap_or_default(),
                    );
                }
                Ok(Arc::new(driver))
            }
            "weasyprint" => Ok(Arc::new(WeasyPrintDriver {
                binary: self.weasyprint.binary.clone(),
                timeout: self.weasyprint.timeout,
                arguments: self.weasyprint.arguments.clone(),
            })),
            "browsershot" | "dompdf" | "lambda" => {
                let engine = match name {
                    "dompdf" => PhpEngine::Dompdf,
                    "lambda" => PhpEngine::Lambda,
                    _ => PhpEngine::Browsershot,
                };
                let mut driver = PhpBridgeDriver::new(engine, &self.php.autoload);
                driver.php = self.php.binary.clone();
                driver.config = if engine == PhpEngine::Dompdf {
                    serde_json::to_value(&self.php.dompdf)?
                } else {
                    serde_json::to_value(&self.php.browsershot)?
                };
                Ok(Arc::new(driver))
            }
            _ => Err(Error::Invalid(format!("unknown driver: {name}"))),
        }
    }
}

impl std::fmt::Debug for PdfConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfConfig")
            .field("driver", &self.driver)
            .field("cache", &self.cache)
            .field("chrome", &self.chrome)
            .field("weasyprint", &self.weasyprint)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for CloudflareConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudflareConfig")
            .field("account_id", &self.account_id)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for GotenbergConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GotenbergConfig").finish_non_exhaustive()
    }
}
