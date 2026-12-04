//! In-process Fulgur rendering: option mapping, isolation, pagination, Arabic text and visual regressions.

use hayro::{
    PixmapSettings, RenderCache, RenderSettings,
    hayro_interpret::InterpreterSettings,
    hayro_syntax::Pdf,
    vello_cpu::{Pixmap, color::palette::css::WHITE},
};
use laravel::{Application, container};
use spatie_pdf::{
    drivers::{FulgurConfig, FulgurDriver, PdfDriver},
    *,
};
use std::{
    collections::BTreeMap,
    net::TcpListener,
    path::{Path, PathBuf},
};

const MILLIMETER: f64 = 72.0 / 25.4;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fulgur")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).unwrap()
}

fn driver() -> FulgurDriver {
    FulgurDriver::new(FulgurConfig {
        font_directory: Some(fixtures().join("fonts")),
        asset_directory: None,
    })
}

fn with_assets(directory: &Path) -> FulgurDriver {
    FulgurDriver::new(FulgurConfig {
        asset_directory: Some(directory.to_path_buf()),
        ..driver().config
    })
}

fn pages(bytes: &[u8]) -> Vec<(f64, f64)> {
    let document = lopdf::Document::load_mem(bytes).unwrap();
    document
        .get_pages()
        .values()
        .map(|id| {
            let page = document.get_dictionary(*id).unwrap();
            let media = page.get(b"MediaBox").unwrap().as_array().unwrap();
            let number = |index: usize| media[index].as_float().unwrap() as f64;
            (number(2) - number(0), number(3) - number(1))
        })
        .collect()
}

fn assert_size(bytes: &[u8], width: f64, height: f64) {
    for (actual_width, actual_height) in pages(bytes) {
        assert!(
            (actual_width - width).abs() < 0.05 && (actual_height - height).abs() < 0.05,
            "expected {width}x{height} pt, rendered {actual_width}x{actual_height} pt"
        );
    }
}

fn rasterize(bytes: &[u8], scale: f32) -> Vec<Pixmap> {
    let pdf = Pdf::new(bytes.to_vec()).unwrap();
    let cache = RenderCache::new();
    let settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    pdf.pages()
        .iter()
        .map(|page| {
            hayro::render(
                page,
                &cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &settings,
            )
        })
        .collect()
}

fn luma(pixmap: &Pixmap, x: u16, y: u16) -> u8 {
    let pixel = pixmap.sample(x, y);
    ((u16::from(pixel.r) * 3 + u16::from(pixel.g) * 6 + u16::from(pixel.b)) / 10) as u8
}

fn dark_bounds(pixmap: &Pixmap) -> (u16, u16, u16, u16) {
    let (mut left, mut top, mut right, mut bottom) = (u16::MAX, u16::MAX, 0, 0);
    for y in 0..pixmap.height() {
        for x in 0..pixmap.width() {
            if luma(pixmap, x, y) < 128 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    (left, top, right, bottom)
}

#[tokio::test]
async fn maps_standard_formats_and_orientation_to_exact_page_sizes() -> Result<()> {
    let cases = [
        (None, 612.0, 792.0),
        (Some(Format::Letter), 612.0, 792.0),
        (Some(Format::Legal), 612.0, 1008.0),
        (Some(Format::Tabloid), 792.0, 1224.0),
        (Some(Format::Ledger), 1224.0, 792.0),
        (Some(Format::A0), 841.0 * MILLIMETER, 1189.0 * MILLIMETER),
        (Some(Format::A1), 594.0 * MILLIMETER, 841.0 * MILLIMETER),
        (Some(Format::A2), 420.0 * MILLIMETER, 594.0 * MILLIMETER),
        (Some(Format::A3), 297.0 * MILLIMETER, 420.0 * MILLIMETER),
        (Some(Format::A4), 210.0 * MILLIMETER, 297.0 * MILLIMETER),
        (Some(Format::A5), 148.0 * MILLIMETER, 210.0 * MILLIMETER),
        (Some(Format::A6), 105.0 * MILLIMETER, 148.0 * MILLIMETER),
    ];
    for (format, width, height) in cases {
        let builder = pdf(driver()).html("<p>Invoice</p>");
        let builder = match format {
            Some(format) => builder.format(format),
            None => builder,
        };
        assert_size(&builder.generate_pdf_content().await?, width, height);
        assert_size(
            &builder.landscape().generate_pdf_content().await?,
            height,
            width,
        );
    }
    Ok(())
}

#[tokio::test]
async fn maps_custom_paper_sizes_in_every_unit() -> Result<()> {
    let cases = [
        (
            160.0,
            220.0,
            Unit::Millimeter,
            160.0 * MILLIMETER,
            220.0 * MILLIMETER,
        ),
        (
            16.0,
            22.0,
            Unit::Centimeter,
            160.0 * MILLIMETER,
            220.0 * MILLIMETER,
        ),
        (5.5, 8.5, Unit::Inch, 396.0, 612.0),
        (480.0, 640.0, Unit::Pixel, 360.0, 480.0),
    ];
    for (width, height, unit, expected_width, expected_height) in cases {
        let builder = pdf(driver())
            .html("<p>Receipt</p>")
            .format(Format::A3)
            .paper_size(width, height, unit);
        assert_size(
            &builder.generate_pdf_content().await?,
            expected_width,
            expected_height,
        );
        assert_size(
            &builder.landscape().generate_pdf_content().await?,
            expected_height,
            expected_width,
        );
    }
    Ok(())
}

#[tokio::test]
async fn maps_margins_to_the_printable_area() -> Result<()> {
    let bytes = pdf(driver())
        .html("<body style='margin:0'><div style='height:400mm;background:#000'></div></body>")
        .paper_size(148.0, 210.0, Unit::Millimeter)
        .margins(15.0, 10.0, 20.0, 25.0, Unit::Millimeter)
        .generate_pdf_content()
        .await?;
    let page = &rasterize(&bytes, 1.0)[0];
    let (left, top, right, bottom) = dark_bounds(page);
    let expected = [
        (left, 25.0 * MILLIMETER),
        (top, 15.0 * MILLIMETER),
        (right, (148.0 - 10.0) * MILLIMETER),
        (bottom, (210.0 - 20.0) * MILLIMETER),
    ];
    for (actual, edge) in expected {
        assert!(
            (f64::from(actual) - edge).abs() <= 1.5,
            "edge at {actual} px, expected {edge:.1} pt"
        );
    }
    let inches = pdf(driver())
        .html("<body style='margin:0'><div style='height:20px;background:#000'></div></body>")
        .format(Format::Letter)
        .margins(1.0, 0.5, 1.0, 0.5, Unit::Inch)
        .generate_pdf_content()
        .await?;
    let (left, top, right, _) = dark_bounds(&rasterize(&inches, 1.0)[0]);
    assert!((f64::from(left) - 36.0).abs() <= 1.5);
    assert!((f64::from(top) - 72.0).abs() <= 1.5);
    assert!((f64::from(right) - 576.0).abs() <= 1.5);
    Ok(())
}

#[tokio::test]
async fn rejects_options_it_cannot_honour() -> Result<()> {
    let invoice = pdf(driver()).html("<p>Invoice</p>");
    let mut browser = BTreeMap::new();
    browser.insert("preferCSSPageSize".to_owned(), serde_json::json!(true));
    let unsupported = [
        invoice.clone().header_html("<p>Header</p>"),
        invoice.clone().footer_html("<p>Footer</p>"),
        invoice.clone().scale(0.8),
        invoice.clone().page_ranges("1"),
        invoice.clone().wait_until_ready(),
        invoice
            .clone()
            .browser_options(|options| options.extend(browser)),
    ];
    for builder in unsupported {
        let error = builder.generate_pdf_content().await.unwrap_err();
        assert!(matches!(error, Error::Unsupported(_)), "{error}");
    }
    assert!(matches!(
        driver().generate_png(&invoice.request()?),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        invoice
            .clone()
            .paper_size(0.0, 10.0, Unit::Inch)
            .generate_pdf_content()
            .await,
        Err(Error::Invalid(_))
    ));
    Ok(())
}

#[tokio::test]
async fn requires_fonts_from_the_configured_directory() -> Result<()> {
    let empty = tempfile::tempdir()?;
    let configurations = [
        FulgurConfig::default(),
        FulgurConfig {
            font_directory: Some(empty.path().to_path_buf()),
            asset_directory: None,
        },
    ];
    for config in configurations {
        let error = pdf(FulgurDriver::new(config))
            .html("<p>Invoice</p>")
            .generate_pdf_content()
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Invalid(_)), "{error}");
    }
    let missing = FulgurConfig {
        font_directory: Some(empty.path().join("missing")),
        asset_directory: None,
    };
    assert!(matches!(
        pdf(FulgurDriver::new(missing))
            .html("<p>Invoice</p>")
            .generate_pdf_content()
            .await,
        Err(Error::Io(_))
    ));
    let bytes = pdf(driver())
        .html("<p style='font-family:\"Noto Naskh Arabic\"'>فاتورة</p><p style='font-family:\"Noto Sans\"'>Invoice</p>")
        .generate_pdf_content()
        .await?;
    let document = lopdf::Document::load_mem(&bytes)?;
    let mut fonts: Vec<String> = document
        .objects
        .values()
        .filter_map(|object| object.as_dict().ok())
        .filter(|dictionary| dictionary.has(b"FontFile2"))
        .map(|descriptor| {
            String::from_utf8_lossy(descriptor.get(b"FontName").unwrap().as_name().unwrap())
                .into_owned()
        })
        .collect();
    fonts.sort_by_key(|name| name.split_once('+').map(|(_, family)| family.to_owned()));
    assert_eq!(fonts.len(), 2, "{fonts:?}");
    assert!(fonts[0].ends_with("+NotoNaskhArabic-Regular"), "{fonts:?}");
    assert!(fonts[1].ends_with("+NotoSans-Regular"), "{fonts:?}");
    Ok(())
}

#[tokio::test]
async fn documents_without_a_font_family_use_the_configured_fonts() -> Result<()> {
    let bytes = pdf(driver())
        .html("<p>Invoice فاتورة</p>")
        .generate_pdf_content()
        .await?;
    let page = &rasterize(&bytes, 1.0)[0];
    let (left, _, right, _) = dark_bounds(page);
    assert!(right > left && right - left > 40, "no text was drawn");
    Ok(())
}

#[tokio::test]
async fn never_fetches_remote_urls() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let origin = format!("http://{}", listener.local_addr()?);
    let assets = tempfile::tempdir()?;
    let html = format!(
        "<html><head><link rel='stylesheet' href='{origin}/style.css'><style>@import url('{origin}/import.css'); @font-face {{ font-family: Remote; src: url('{origin}/font.woff2'); }} body {{ background-image: url('{origin}/background.png'); }}</style></head><body><img src='{origin}/logo.png'><p style='font-family: Remote'>Invoice</p></body></html>"
    );
    for driver in [driver(), with_assets(assets.path())] {
        let bytes = pdf(driver)
            .html(html.clone())
            .generate_pdf_content()
            .await?;
        assert_eq!(pages(&bytes).len(), 1);
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    Ok(())
}

#[tokio::test]
async fn loads_local_assets_only_from_the_asset_directory() -> Result<()> {
    let root = tempfile::tempdir()?;
    let assets = root.path().join("assets");
    std::fs::create_dir(&assets)?;
    let breaking = "h1 { break-after: page; }";
    std::fs::write(assets.join("inside.css"), breaking)?;
    std::fs::write(root.path().join("outside.css"), breaking)?;
    let outside = url(&root.path().join("outside.css"));
    let render = async |driver: FulgurDriver, href: &str| -> Result<usize> {
        let html = format!("<link rel='stylesheet' href='{href}'><h1>Invoice</h1><p>Total</p>");
        Ok(pages(&pdf(driver).html(html).generate_pdf_content().await?).len())
    };
    #[cfg(not(windows))]
    {
        assert_eq!(render(with_assets(&assets), "inside.css").await?, 2);
        assert_eq!(
            render(with_assets(&assets), &url(&assets.join("inside.css"))).await?,
            2
        );
    }
    assert_eq!(render(with_assets(&assets), "../outside.css").await?, 1);
    assert_eq!(render(with_assets(&assets), &outside).await?, 1);
    assert_eq!(render(driver(), &url(&assets.join("inside.css"))).await?, 1);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.path().join("outside.css"), assets.join("link.css"))?;
        assert_eq!(render(with_assets(&assets), "link.css").await?, 1);
    }
    Ok(())
}

fn url(path: &Path) -> String {
    let path = path.canonicalize().unwrap();
    let path = path.to_string_lossy().replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{}", path.trim_start_matches("//?/"))
    }
}

fn png(width: u16, height: u16) -> Vec<u8> {
    let mut pixmap = Pixmap::new(width, height);
    for pixel in pixmap.data_mut() {
        pixel.r = 200;
        pixel.a = 255;
    }
    pixmap.into_png().unwrap()
}

fn images(bytes: &[u8]) -> Vec<(i64, i64)> {
    let document = lopdf::Document::load_mem(bytes).unwrap();
    document
        .objects
        .values()
        .filter_map(|object| object.as_stream().ok())
        .filter(|stream| {
            stream
                .dict
                .get(b"Subtype")
                .and_then(lopdf::Object::as_name)
                .is_ok_and(|name| name == b"Image")
        })
        .map(|stream| {
            let dimension = |key: &[u8]| stream.dict.get(key).unwrap().as_i64().unwrap();
            (dimension(b"Width"), dimension(b"Height"))
        })
        .collect()
}

#[tokio::test]
async fn embeds_images_passed_as_data_urls() -> Result<()> {
    let logo = inlined_image(&png(40, 20), "image/png")?;
    let background = logo
        .trim_start_matches("<img src=\"")
        .trim_end_matches("\">")
        .to_owned();
    let cases = [
        format!("<p>Invoice</p>{logo}"),
        logo.replace("<img ", "<img style='width:80px;height:40px' "),
        format!(
            "<div style=\"width:40px;height:20px;background-image:url('{background}')\"></div>"
        ),
    ];
    for html in cases {
        let bytes = pdf(driver())
            .html(html.clone())
            .generate_pdf_content()
            .await?;
        assert_eq!(images(&bytes), vec![(40, 20)], "{html}");
    }
    let sized = pdf(driver())
        .html(format!("<body style='margin:0'>{logo}</body>"))
        .margins(0.0, 0.0, 0.0, 0.0, Unit::Millimeter)
        .generate_pdf_content()
        .await?;
    let (left, top, right, bottom) = dark_bounds(&rasterize(&sized, 1.0)[0]);
    assert_eq!((right - left, bottom - top), (30, 15));
    Ok(())
}

#[tokio::test]
async fn embeds_images_from_the_asset_directory_only() -> Result<()> {
    let root = tempfile::tempdir()?;
    let assets = root.path().join("assets");
    std::fs::create_dir_all(assets.join("images"))?;
    std::fs::write(assets.join("images/logo.png"), png(40, 20))?;
    std::fs::write(root.path().join("secret.png"), png(30, 30))?;
    let inside = [
        "<img src='images/logo.png'>".to_owned(),
        "<img src='./images/logo.png' style='width:80px'>".to_owned(),
        "<div style=\"width:40px;height:20px;background-image:url('images/logo.png')\"></div>"
            .to_owned(),
    ];
    for html in inside {
        let bytes = pdf(with_assets(&assets))
            .html(html.clone())
            .generate_pdf_content()
            .await?;
        assert_eq!(images(&bytes), vec![(40, 20)], "{html}");
    }
    let outside = [
        "<img src='../secret.png'>".to_owned(),
        format!("<img src='{}'>", url(&root.path().join("secret.png"))),
        "<div style=\"width:30px;height:30px;background-image:url('../secret.png')\"></div>"
            .to_owned(),
    ];
    for html in outside {
        let bytes = pdf(with_assets(&assets))
            .html(html)
            .generate_pdf_content()
            .await?;
        assert!(images(&bytes).is_empty());
    }
    let bytes = pdf(driver())
        .html(format!(
            "<img src='{}'>",
            url(&assets.join("images/logo.png"))
        ))
        .generate_pdf_content()
        .await?;
    assert!(images(&bytes).is_empty());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.path().join("secret.png"), assets.join("linked.png"))?;
        let bytes = pdf(with_assets(&assets))
            .html("<img src='linked.png'>")
            .generate_pdf_content()
            .await?;
        assert!(images(&bytes).is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn maps_tagging_and_document_outline() -> Result<()> {
    let html = "<html lang='en'><body><h1>Invoice</h1><p>Total</p><h2>Terms</h2></body></html>";
    let plain = lopdf::Document::load_mem(&pdf(driver()).html(html).generate_pdf_content().await?)?;
    assert!(!plain.catalog()?.has(b"StructTreeRoot"));
    assert!(!plain.catalog()?.has(b"Outlines"));
    let bytes = pdf(driver())
        .html(html)
        .tagged()
        .document_outline()
        .generate_pdf_content()
        .await?;
    let document = lopdf::Document::load_mem(&bytes)?;
    assert!(document.catalog()?.has(b"StructTreeRoot"));
    assert!(document.catalog()?.has(b"Outlines"));
    Ok(())
}

#[tokio::test]
async fn paginates_long_tables_and_honours_page_breaks() -> Result<()> {
    let bytes = pdf(driver())
        .html(fixture("table-rtl.html"))
        .format(Format::A4)
        .generate_pdf_content()
        .await?;
    assert_eq!(pages(&bytes).len(), 4);
    let landscape = pdf(driver())
        .html(fixture("table-rtl.html"))
        .format(Format::Letter)
        .landscape()
        .generate_pdf_content()
        .await?;
    assert!(pages(&landscape).len() > 4);
    Ok(())
}

#[tokio::test]
async fn caches_by_font_and_asset_directories() {
    let assets = tempfile::tempdir().unwrap();
    let identity = driver().cache_identity();
    assert!(identity.starts_with("fulgur:"));
    assert_eq!(identity, driver().cache_identity());
    assert_ne!(identity, with_assets(assets.path()).cache_identity());
}

fn application() -> Application {
    let fonts = fixtures().join("fonts");
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("LARAVEL_PDF_DRIVER", "fulgur"),
            ("LARAVEL_PDF_FULGUR_FONT_DIR", fonts.to_str().unwrap()),
            ("LARAVEL_PDF_FULGUR_ASSET_DIR", env!("CARGO_MANIFEST_DIR")),
        ])
        .with_providers(|providers| {
            providers.add(service_provider(PdfFactory::new(PdfBuilder::new(
                testing::FakeDriver,
            ))));
        })
        .create()
}

#[laravel::test(app = crate::application)]
async fn provider_configures_the_fulgur_driver_from_the_environment(
    _app: Application,
) -> Result<()> {
    let config = laravel::config().section::<FulgurConfig>().clone();
    assert_eq!(config.font_directory, Some(fixtures().join("fonts")));
    assert_eq!(
        config.asset_directory,
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")))
    );
    let factory = container::resolve::<PdfFactory>().await?;
    let invoice = factory.html("<p>Invoice</p>").format(Format::A5);
    assert_eq!(
        invoice.queued("invoice.pdf")?.driver,
        FulgurDriver::new(config).cache_identity()
    );
    assert_size(
        &invoice.generate_pdf_content().await?,
        148.0 * MILLIMETER,
        210.0 * MILLIMETER,
    );
    assert!(factory.driver("fulgur").is_ok());
    Ok(())
}

struct Reference {
    name: &'static str,
    builder: PdfBuilder,
}

fn references() -> Vec<Reference> {
    let rtl = fixture("invoice-rtl.html");
    vec![
        Reference {
            name: "invoice-rtl-a4",
            builder: pdf(driver()).html(rtl.clone()).format(Format::A4),
        },
        Reference {
            name: "invoice-ltr-a4",
            builder: pdf(driver())
                .html(fixture("invoice-ltr.html"))
                .format(Format::A4),
        },
        Reference {
            name: "invoice-rtl-letter-landscape",
            builder: pdf(driver())
                .html(rtl.clone())
                .format(Format::Letter)
                .landscape()
                .margins(0.5, 0.75, 0.5, 0.75, Unit::Inch),
        },
        Reference {
            name: "invoice-rtl-custom",
            builder: pdf(driver())
                .html(rtl)
                .paper_size(160.0, 220.0, Unit::Millimeter)
                .margins(15.0, 10.0, 20.0, 25.0, Unit::Millimeter),
        },
        Reference {
            name: "table-rtl-a4",
            builder: pdf(driver())
                .html(fixture("table-rtl.html"))
                .format(Format::A4),
        },
    ]
}

fn difference(expected: &Pixmap, actual: &Pixmap) -> f64 {
    let mut differing = 0usize;
    for y in 0..expected.height() {
        for x in 0..expected.width() {
            if luma(expected, x, y).abs_diff(luma(actual, x, y)) > 64 {
                differing += 1;
            }
        }
    }
    differing as f64 / (f64::from(expected.width()) * f64::from(expected.height()))
}

#[tokio::test]
async fn renders_like_the_reference_images() -> Result<()> {
    let directory = fixtures().join("reference");
    let update = std::env::var_os("UPDATE_FULGUR_REFERENCES").is_some();
    let failures = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fulgur-references");
    let mut mismatches = Vec::new();
    for reference in references() {
        let bytes = reference.builder.generate_pdf_content().await?;
        let rendered = rasterize(&bytes, 1.0);
        let existing = std::fs::read_dir(&directory)?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.starts_with(&format!("{}-", reference.name)))
            .count();
        if update {
            for (index, page) in rendered.into_iter().enumerate() {
                let path = directory.join(format!("{}-{}.png", reference.name, index + 1));
                std::fs::write(path, page.into_png().unwrap())?;
            }
            continue;
        }
        assert_eq!(rendered.len(), existing, "page count of {}", reference.name);
        for (index, page) in rendered.into_iter().enumerate() {
            let name = format!("{}-{}.png", reference.name, index + 1);
            let expected =
                Pixmap::from_png(std::io::Cursor::new(std::fs::read(directory.join(&name))?))
                    .unwrap();
            let dimensions = (page.width(), page.height());
            let ratio = if dimensions == (expected.width(), expected.height()) {
                difference(&expected, &page)
            } else {
                1.0
            };
            if ratio > 0.000_05 {
                std::fs::create_dir_all(&failures)?;
                std::fs::write(failures.join(&name), page.into_png().unwrap())?;
                mismatches.push(format!("{name}: {:.2}% of pixels differ", ratio * 100.0));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} (actual images in {})",
        mismatches.join(", "),
        failures.display()
    );
    Ok(())
}

fn pdftotext(bytes: &[u8]) -> String {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("document.pdf");
    std::fs::write(&path, bytes).unwrap();
    let output = std::process::Command::new("pdftotext")
        .args(["-enc", "UTF-8"])
        .arg(path)
        .arg("-")
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()
}

fn compact(text: &str) -> String {
    text.chars()
        .filter(|character| {
            !character.is_whitespace()
                && !matches!(character, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect()
}

fn visible_text(html: &str) -> String {
    let body = &html[html.find("<body>").unwrap()..];
    let mut text = String::new();
    let mut in_tag = false;
    for character in body.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    text
}

fn arabic_counts(text: &str) -> BTreeMap<char, usize> {
    let mut counts = BTreeMap::new();
    for character in text
        .chars()
        .filter(|character| ('\u{0600}'..='\u{06ff}').contains(character))
    {
        *counts.entry(character).or_default() += 1;
    }
    counts
}

fn is_presentation_form(character: char) -> bool {
    matches!(character, '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
}

#[tokio::test]
#[ignore = "requires pdftotext"]
async fn pdftotext_extracts_arabic_as_logical_unicode() -> Result<()> {
    let html = fixture("invoice-rtl.html");
    let text = pdftotext(
        &pdf(driver())
            .html(html.clone())
            .format(Format::A4)
            .generate_pdf_content()
            .await?,
    );
    assert!(!text.chars().any(is_presentation_form), "{text}");
    assert_eq!(arabic_counts(&text), arabic_counts(&visible_text(&html)));
    let compacted = compact(&text);
    for expected in [
        "فاتورة ضريبية",
        "فاتورة رقم INV-2026-0042 بتاريخ 03/12/2026",
        "شركة لا حدود للتجارة",
        "Example Trading LLC",
        "billing@example.com",
        "ورق طباعة A4 عدد 500 ورقة",
        "حبر طابعة HP 305 أسود",
        "لوحة مفاتيح Logitech K120 عربي/إنجليزي",
        "PAP-500",
        "سعر الوحدة",
        "الإجمالي المستحق",
        "92.70",
        "القيمة المضافة",
    ] {
        assert!(
            compacted.contains(&compact(expected)),
            "missing {expected}: {text}"
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires pdftotext"]
async fn pdftotext_extracts_the_english_twin() -> Result<()> {
    let text = pdftotext(
        &pdf(driver())
            .html(fixture("invoice-ltr.html"))
            .format(Format::A4)
            .generate_pdf_content()
            .await?,
    );
    for expected in [
        "Tax invoice",
        "Invoice number INV-2026-0042 dated 03/12/2026",
        "Muhammad · No · Because · Except · Peace be upon you",
        "Amount due: 92.70 USD including 15% VAT",
        "Unit price (USD)",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires pdftotext"]
async fn pdftotext_finds_repeated_headers_on_every_table_page() -> Result<()> {
    let text = pdftotext(
        &pdf(driver())
            .html(fixture("table-rtl.html"))
            .format(Format::A4)
            .generate_pdf_content()
            .await?,
    );
    let pages: Vec<String> = text
        .split('\u{c}')
        .filter(|page| !page.trim().is_empty())
        .map(compact)
        .collect();
    assert_eq!(pages.len(), 4);
    for (index, page) in pages[..3].iter().enumerate() {
        for header in ["الصنف", "الرمز", "الكمية", "سعرالوحدة", "الإجمالي"]
        {
            assert!(page.contains(header), "page {} lacks {header}", index + 1);
        }
    }
    assert!(pages[3].contains("الشروطوالأحكام"));
    assert!(!pages[3].contains("PAP-500"));
    assert_eq!(text.matches("PAP-500").count(), 14);
    Ok(())
}

#[tokio::test]
#[ignore = "blocked on LaurenzV/krilla#501: spaces inside Arabic words and reversed marks"]
async fn marked_arabic_words_extract_in_order() -> Result<()> {
    let text = pdftotext(
        &pdf(driver())
            .html(fixture("invoice-rtl.html"))
            .format(Format::A4)
            .generate_pdf_content()
            .await?,
    );
    for expected in ["فاتورة ضريبية", "مُحَمَّد", "السَّلَامُ عَلَيْكُمْ", "لأن"]
    {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    let table = pdftotext(
        &pdf(driver())
            .html(fixture("table-rtl.html"))
            .format(Format::A4)
            .generate_pdf_content()
            .await?,
    );
    assert!(table.contains("صفحة 1 من 4"), "{table}");
    Ok(())
}
