use super::{PdfDriver, identity};
use crate::{Error, Format, Orientation, PdfOptions, RenderRequest, Result, Unit};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fulgur::{AssetBundle, Engine, Margin, PageSize, image::ImageRender};
use laravel::config::Env;
use serde::{Deserialize, Serialize};
use skrifa::{FontRef, MetadataProvider, string::StringId};
use std::path::{Path, PathBuf};

const FONT_EXTENSIONS: [&str; 5] = ["ttf", "otf", "ttc", "otc", "woff2"];
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "svg"];
const DATA_URL: &str = "data:image/";
const INLINE_IMAGE: &str = "inline-images/";

/// Font and asset directories for [`FulgurDriver`]. Documents can read nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FulgurConfig {
    /// Directory of TrueType, OpenType or WOFF2 fonts, embedded as subsets. Required.
    pub font_directory: Option<PathBuf>,
    /// Directory whose stylesheets and images documents may load by relative URL.
    /// Unset denies all file access.
    pub asset_directory: Option<PathBuf>,
}

impl FulgurConfig {
    /// Read `LARAVEL_PDF_FULGUR_FONT_DIR` and `LARAVEL_PDF_FULGUR_ASSET_DIR`.
    pub fn from_env(env: &Env) -> Self {
        Self {
            font_directory: env.get("LARAVEL_PDF_FULGUR_FONT_DIR"),
            asset_directory: env.get("LARAVEL_PDF_FULGUR_ASSET_DIR"),
        }
    }
}

/// Renders document-oriented HTML and CSS in process with [Fulgur](https://github.com/fulgur-rs/fulgur).
///
/// No browser, subprocess, network access or system fonts are used. Remote URLs are never
/// fetched, and local files load only from the configured asset directory.
#[derive(Debug, Clone, Default)]
pub struct FulgurDriver {
    /// Font and asset directories.
    pub config: FulgurConfig,
}

impl FulgurDriver {
    /// Render with the fonts and assets in the configured directories.
    pub fn new(config: FulgurConfig) -> Self {
        Self { config }
    }

    fn engine(&self, options: &PdfOptions, assets: AssetBundle) -> Result<Engine> {
        let mut builder = Engine::builder()
            .page_size(page_size(options))
            .system_fonts(false)
            .assets(assets)
            .tagged(options.tagged)
            .bookmarks(options.document_outline);
        if let Some(margins) = options.margins {
            builder = builder.margin(Margin {
                top: points(margins.top, margins.unit),
                right: points(margins.right, margins.unit),
                bottom: points(margins.bottom, margins.unit),
                left: points(margins.left, margins.unit),
            });
        }
        if let Some(directory) = &self.config.asset_directory {
            builder = builder.base_path(directory.canonicalize()?);
        }
        Ok(builder.build())
    }

    fn assets(&self) -> Result<AssetBundle> {
        let mut bundle = self.fonts()?;
        if let Some(directory) = &self.config.asset_directory {
            let root = directory.canonicalize()?;
            add_images(&mut bundle, &root, &root)?;
        }
        Ok(bundle)
    }

    fn fonts(&self) -> Result<AssetBundle> {
        let directory =
            self.config.font_directory.as_deref().ok_or_else(|| {
                Error::Invalid("the Fulgur driver requires a font directory".into())
            })?;
        let mut paths = std::fs::read_dir(directory)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        paths.retain(|path| is_font(path));
        if paths.is_empty() {
            return Err(Error::Invalid(
                "the Fulgur font directory contains no fonts".into(),
            ));
        }
        paths.sort();
        let mut bundle = AssetBundle::new();
        let mut families: Vec<String> = Vec::new();
        for path in paths {
            let data = std::fs::read(&path)?;
            for family in family_names(&data) {
                if !families.contains(&family) {
                    families.push(family);
                }
            }
            bundle.add_font_bytes(data).map_err(backend)?;
        }
        if !families.is_empty() {
            let families = families
                .iter()
                .map(|family| format!("\"{}\"", family.replace('\\', "\\\\").replace('"', "\\\"")))
                .collect::<Vec<_>>()
                .join(", ");
            bundle.add_css(format!(":where(:root) {{ font-family: {families}; }}"));
        }
        Ok(bundle)
    }
}

impl PdfDriver for FulgurDriver {
    fn generate_pdf(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        request.options.validate()?;
        if request.header_html.is_some() || request.footer_html.is_some() {
            return Err(Error::Unsupported(
                "header or footer HTML on Fulgur; use @page margin boxes in the document",
            ));
        }
        let options = &request.options;
        if options.readiness.is_some()
            || options.scale.is_some()
            || options.page_ranges.is_some()
            || !options.browser_options.is_empty()
        {
            return Err(Error::Unsupported(
                "readiness, scale, page ranges or browser options on Fulgur",
            ));
        }
        let mut assets = self.assets()?;
        let html = inline_data_images(&request.html, &mut assets);
        self.engine(options, assets)?.render(&html).map_err(backend)
    }
    fn cache_identity(&self) -> String {
        identity("fulgur", &self.config)
    }
}

fn backend(error: fulgur::Error) -> Error {
    Error::Backend(error.to_string())
}

fn family_names(data: &[u8]) -> Vec<String> {
    FontRef::fonts(data)
        .flatten()
        .filter_map(|font| {
            [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME]
                .into_iter()
                .find_map(|id| font.localized_strings(id).english_or_first())
                .map(|name| name.chars().collect())
        })
        .collect()
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| {
        extensions
            .iter()
            .any(|candidate| extension.eq_ignore_ascii_case(candidate))
    })
}

fn is_font(path: &Path) -> bool {
    path.is_file() && has_extension(path, &FONT_EXTENSIONS)
}

fn add_images(bundle: &mut AssetBundle, root: &Path, directory: &Path) -> Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            add_images(bundle, root, &path)?;
            continue;
        }
        if !has_extension(&path, &IMAGE_EXTENSIONS) {
            continue;
        }
        let Ok(target) = path.canonicalize() else {
            continue;
        };
        if !target.starts_with(root) || !target.is_file() {
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let name = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        bundle.add_image_file(name, &target).map_err(backend)?;
    }
    Ok(())
}

fn inline_data_images(html: &str, bundle: &mut AssetBundle) -> String {
    let mut output = String::with_capacity(html.len());
    let mut sizes = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find(DATA_URL) {
        output.push_str(&rest[..start]);
        let url = &rest[start..];
        match decode_data_image(url) {
            Some((length, bytes)) => {
                output.push_str(&format!("{INLINE_IMAGE}{}", sizes.len()));
                sizes.push(
                    ImageRender::detect_format(&bytes)
                        .and_then(|format| ImageRender::decode_dimensions(&bytes, format)),
                );
                bundle.add_image(format!("{INLINE_IMAGE}{}", sizes.len() - 1), bytes);
                rest = &url[length..];
            }
            None => {
                output.push_str(DATA_URL);
                rest = &url[DATA_URL.len()..];
            }
        }
    }
    output.push_str(rest);
    if sizes.is_empty() {
        output
    } else {
        size_inline_images(&output, &sizes)
    }
}

fn decode_data_image(url: &str) -> Option<(usize, Vec<u8>)> {
    let header = url.find(";base64,")?;
    if !url[DATA_URL.len()..header]
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte))
    {
        return None;
    }
    let payload = &url[header + 8..];
    let end = payload
        .find(|character: char| !(character.is_ascii_alphanumeric() || "+/=".contains(character)))
        .unwrap_or(payload.len());
    let bytes = STANDARD.decode(&payload[..end]).ok()?;
    Some((header + 8 + end, bytes))
}

fn size_inline_images(html: &str, sizes: &[Option<(u32, u32)>]) -> String {
    let lowercase = html.to_ascii_lowercase();
    let mut output = String::with_capacity(html.len());
    let mut position = 0;
    while let Some(offset) = lowercase[position..].find("<img") {
        let start = position + offset;
        let end = lowercase[start..]
            .find('>')
            .map_or(html.len(), |end| start + end);
        let tag = &lowercase[start..end];
        output.push_str(&html[position..start]);
        match inline_image_size(tag, sizes) {
            Some((width, height))
                if !has_attribute(tag, "width") && !has_attribute(tag, "height") =>
            {
                output.push_str(&format!("<img width=\"{width}\" height=\"{height}\""));
                output.push_str(&html[start + 4..end]);
            }
            _ => output.push_str(&html[start..end]),
        }
        position = end;
    }
    output.push_str(&html[position..]);
    output
}

fn has_attribute(tag: &str, name: &str) -> bool {
    tag.match_indices(name).any(|(position, _)| {
        tag[..position]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace)
            && tag[position + name.len()..].trim_start().starts_with('=')
    })
}

fn inline_image_size(tag: &str, sizes: &[Option<(u32, u32)>]) -> Option<(u32, u32)> {
    let index = &tag[tag.find(INLINE_IMAGE)? + INLINE_IMAGE.len()..];
    let digits = index
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(index.len());
    sizes
        .get(index[..digits].parse::<usize>().ok()?)
        .copied()
        .flatten()
}

fn points(value: f64, unit: Unit) -> f32 {
    (unit.inches(value) * 72.0) as f32
}

fn page_size(options: &PdfOptions) -> PageSize {
    let (width, height) = match options.paper_size {
        Some(paper) => (
            points(paper.width, paper.unit),
            points(paper.height, paper.unit),
        ),
        None => format_size(options.format.unwrap_or(Format::Letter)),
    };
    match options.orientation {
        Orientation::Portrait => PageSize { width, height },
        Orientation::Landscape => PageSize {
            width: height,
            height: width,
        },
    }
}

fn format_size(format: Format) -> (f32, f32) {
    let (width, height, unit) = match format {
        Format::Letter => (8.5, 11.0, Unit::Inch),
        Format::Legal => (8.5, 14.0, Unit::Inch),
        Format::Tabloid => (11.0, 17.0, Unit::Inch),
        Format::Ledger => (17.0, 11.0, Unit::Inch),
        Format::A0 => (841.0, 1189.0, Unit::Millimeter),
        Format::A1 => (594.0, 841.0, Unit::Millimeter),
        Format::A2 => (420.0, 594.0, Unit::Millimeter),
        Format::A3 => (297.0, 420.0, Unit::Millimeter),
        Format::A4 => (210.0, 297.0, Unit::Millimeter),
        Format::A5 => (148.0, 210.0, Unit::Millimeter),
        Format::A6 => (105.0, 148.0, Unit::Millimeter),
    };
    (points(width, unit), points(height, unit))
}
