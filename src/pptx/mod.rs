mod templates;

use anyhow::{Context, Result};
use clap::Subcommand;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Subcommand)]
pub enum PptxAction {
    /// Extract all text content from a PPTX file as markdown
    Read {
        /// Input PPTX file
        input: PathBuf,
    },
    /// Show slide count, dimensions, and metadata as JSON
    Info {
        /// Input PPTX file
        input: PathBuf,
    },
    /// Extract PPTX (ZIP) contents to a directory, pretty-printing XML files
    Unpack {
        /// Input PPTX file
        input: PathBuf,
        /// Output directory
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Repack a directory into a PPTX file
    Pack {
        /// Input directory (previously unpacked PPTX)
        input: PathBuf,
        /// Output PPTX file
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Create a new presentation from JSON slide data
    Create {
        /// Output PPTX file
        #[arg(short, long)]
        output: PathBuf,
        /// JSON array of slides: [{"title":"...","body":"..."},...]
        #[arg(long)]
        slides: String,
    },
    /// Append a slide to an existing presentation
    AddSlide {
        /// Input PPTX file
        input: PathBuf,
        /// Slide title text
        #[arg(long)]
        title: String,
        /// Slide body text
        #[arg(long)]
        body: String,
        /// Output PPTX file
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert a PPTX to PDF via LibreOffice
    ToPdf {
        /// Input PPTX file
        input: PathBuf,
        /// Output PDF file
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert a PPTX to individual slide images
    ToImages {
        /// Input PPTX file
        input: PathBuf,
        /// Output directory for images
        #[arg(short, long)]
        output: PathBuf,
        /// Image format: png or jpg
        #[arg(long, default_value = "png")]
        format: String,
        /// DPI resolution
        #[arg(long, default_value = "150")]
        dpi: u32,
    },
}

pub fn run(action: PptxAction) -> Result<()> {
    match action {
        PptxAction::Read { input } => cmd_read(&input),
        PptxAction::Info { input } => cmd_info(&input),
        PptxAction::Unpack { input, output } => cmd_unpack(&input, &output),
        PptxAction::Pack { input, output } => cmd_pack(&input, &output),
        PptxAction::Create { output, slides } => cmd_create(&output, &slides),
        PptxAction::AddSlide {
            input,
            title,
            body,
            output,
        } => cmd_add_slide(&input, &title, &body, &output),
        PptxAction::ToPdf { input, output } => cmd_to_pdf(&input, &output),
        PptxAction::ToImages {
            input,
            output,
            format,
            dpi,
        } => cmd_to_images(&input, &output, &format, dpi),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Extract the local name from a potentially namespace-prefixed tag name.
/// e.g. b"p:sp" -> b"sp", b"a:t" -> b"t", b"body" -> b"body"
fn local_name(full: &[u8]) -> &[u8] {
    match full.iter().position(|&b| b == b':') {
        Some(pos) => &full[pos + 1..],
        None => full,
    }
}

/// Collect sorted slide entry names from a ZIP archive.
fn slide_entries(archive: &zip::ZipArchive<std::fs::File>) -> Vec<String> {
    let mut slides: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            let name = archive.name_for_index(i)?.to_string();
            if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") && !name.contains("/_rels/") {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    slides.sort_by(|a, b| {
        let num_a = extract_slide_number(a);
        let num_b = extract_slide_number(b);
        num_a.cmp(&num_b)
    });
    slides
}

fn extract_slide_number(name: &str) -> u32 {
    // ppt/slides/slide3.xml -> 3
    name.trim_start_matches("ppt/slides/slide")
        .trim_end_matches(".xml")
        .parse::<u32>()
        .unwrap_or(0)
}

/// Extract text runs from a single slide XML, returning a Vec of paragraphs
/// (each paragraph is the concatenation of its <a:t> text runs).
fn extract_slide_text(xml_bytes: &[u8]) -> Result<Vec<String>> {
    let mut reader = Reader::from_reader(xml_bytes);
    reader.config_mut().trim_text_start = false;
    reader.config_mut().trim_text_end = false;

    let mut paragraphs: Vec<String> = Vec::new();
    let mut current_paragraph = String::new();
    let mut in_shape = false;
    let mut in_text_run = false; // inside <a:t>
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"sp" => in_shape = true,
                    b"t" if in_shape => in_text_run = true,
                    b"p" if in_shape => {
                        // New paragraph within shape — flush previous if non-empty
                        if !current_paragraph.is_empty() {
                            paragraphs.push(std::mem::take(&mut current_paragraph));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"sp" => {
                        in_shape = false;
                        if !current_paragraph.is_empty() {
                            paragraphs.push(std::mem::take(&mut current_paragraph));
                        }
                    }
                    b"t" => in_text_run = false,
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                if in_text_run {
                    let text = e.unescape().unwrap_or_default();
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        current_paragraph.push_str(trimmed);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(anyhow::anyhow!("XML parse error: {}", e)),
            _ => {}
        }
        buf.clear();
    }

    // Flush any remaining paragraph
    if !current_paragraph.is_empty() {
        paragraphs.push(current_paragraph);
    }

    Ok(paragraphs)
}

/// Pretty-print XML with 2-space indentation.
fn pretty_print_xml(xml_bytes: &[u8]) -> Result<String> {
    let mut reader = Reader::from_reader(xml_bytes);
    reader.config_mut().trim_text_start = true;
    reader.config_mut().trim_text_end = true;

    let mut output = String::new();
    let mut buf = Vec::new();
    let mut depth: usize = 0;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Decl(ref e)) => {
                let decl_bytes = e.as_ref();
                output.push_str("<?xml ");
                output.push_str(&String::from_utf8_lossy(decl_bytes));
                output.push_str("?>\n");
            }
            Ok(Event::Start(ref e)) => {
                let indent = "  ".repeat(depth);
                output.push_str(&indent);
                output.push('<');
                output.push_str(&String::from_utf8_lossy(e.as_ref()));
                output.push_str(">\n");
                depth += 1;
            }
            Ok(Event::End(ref e)) => {
                depth = depth.saturating_sub(1);
                let indent = "  ".repeat(depth);
                output.push_str(&indent);
                output.push_str("</");
                let name_bytes = e.name().as_ref().to_vec();
                output.push_str(&String::from_utf8_lossy(&name_bytes));
                output.push_str(">\n");
            }
            Ok(Event::Empty(ref e)) => {
                let indent = "  ".repeat(depth);
                output.push_str(&indent);
                output.push('<');
                output.push_str(&String::from_utf8_lossy(e.as_ref()));
                output.push_str("/>\n");
            }
            Ok(Event::Text(ref e)) => {
                let text = e.unescape().unwrap_or_default();
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let indent = "  ".repeat(depth);
                    output.push_str(&indent);
                    output.push_str(trimmed);
                    output.push('\n');
                }
            }
            Ok(Event::Comment(ref e)) => {
                let indent = "  ".repeat(depth);
                output.push_str(&indent);
                output.push_str("<!--");
                output.push_str(&String::from_utf8_lossy(e.as_ref()));
                output.push_str("-->\n");
            }
            Ok(Event::CData(ref e)) => {
                let indent = "  ".repeat(depth);
                output.push_str(&indent);
                output.push_str("<![CDATA[");
                output.push_str(&String::from_utf8_lossy(e.as_ref()));
                output.push_str("]]>\n");
            }
            Ok(Event::PI(ref e)) => {
                let indent = "  ".repeat(depth);
                output.push_str(&indent);
                output.push_str("<?");
                output.push_str(&String::from_utf8_lossy(e.as_ref()));
                output.push_str("?>\n");
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(anyhow::anyhow!("XML pretty-print error: {}", e)),
            _ => {}
        }
        buf.clear();
    }

    Ok(output)
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn cmd_read(input: &Path) -> Result<()> {
    let file = fs::File::open(input)
        .with_context(|| format!("Failed to open '{}'", input.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("'{}' is not a valid ZIP/PPTX file", input.display()))?;

    let slides = slide_entries(&archive);

    for (i, slide_name) in slides.iter().enumerate() {
        let mut slide_file = archive.by_name(slide_name)
            .with_context(|| format!("Failed to read '{}' from archive", slide_name))?;
        let mut xml_bytes = Vec::new();
        slide_file.read_to_end(&mut xml_bytes)?;

        let paragraphs = extract_slide_text(&xml_bytes)?;
        if !paragraphs.is_empty() {
            println!("## Slide {}\n", i + 1);
            for para in &paragraphs {
                println!("{}\n", para);
            }
        }
    }

    Ok(())
}

#[derive(Serialize)]
struct PptxInfo {
    file: String,
    slide_count: usize,
    width_emu: Option<i64>,
    height_emu: Option<i64>,
    width_inches: Option<f64>,
    height_inches: Option<f64>,
    title: Option<String>,
    creator: Option<String>,
    last_modified_by: Option<String>,
    description: Option<String>,
}

fn cmd_info(input: &Path) -> Result<()> {
    let file = fs::File::open(input)
        .with_context(|| format!("Failed to open '{}'", input.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("'{}' is not a valid ZIP/PPTX file", input.display()))?;

    let slides = slide_entries(&archive);
    let slide_count = slides.len();

    // Parse slide dimensions from ppt/presentation.xml
    let (mut width_emu, mut height_emu) = (None, None);
    if let Ok(mut pres_file) = archive.by_name("ppt/presentation.xml") {
        let mut xml_bytes = Vec::new();
        pres_file.read_to_end(&mut xml_bytes)?;
        let mut reader = Reader::from_reader(xml_bytes.as_slice());
        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e)) => {
                    let name_bytes = e.name().as_ref().to_vec();
                    let local = local_name(&name_bytes);
                    if local == b"sldSz" {
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
                            let val = String::from_utf8_lossy(&attr.value).to_string();
                            if key == "cx" {
                                width_emu = val.parse::<i64>().ok();
                            } else if key == "cy" {
                                height_emu = val.parse::<i64>().ok();
                            }
                        }
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
            buf.clear();
        }
    }

    // Parse core properties from docProps/core.xml
    let (mut title, mut creator, mut last_modified_by, mut description) =
        (None, None, None, None);
    if let Ok(mut core_file) = archive.by_name("docProps/core.xml") {
        let mut xml_bytes = Vec::new();
        core_file.read_to_end(&mut xml_bytes)?;
        let mut reader = Reader::from_reader(xml_bytes.as_slice());
        let mut buf = Vec::new();
        let mut current_element: Option<String> = None;
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(ref e)) => {
                    let name_bytes = e.name().as_ref().to_vec();
                    let local = local_name(&name_bytes);
                    let local_str = String::from_utf8_lossy(local).to_string();
                    match local_str.as_str() {
                        "title" | "creator" | "lastModifiedBy" | "description" => {
                            current_element = Some(local_str);
                        }
                        _ => current_element = None,
                    }
                }
                Ok(Event::Text(ref e)) => {
                    if let Some(ref elem) = current_element {
                        let text = e.unescape().unwrap_or_default().to_string();
                        if !text.trim().is_empty() {
                            match elem.as_str() {
                                "title" => title = Some(text),
                                "creator" => creator = Some(text),
                                "lastModifiedBy" => last_modified_by = Some(text),
                                "description" => description = Some(text),
                                _ => {}
                            }
                        }
                    }
                }
                Ok(Event::End(_)) => current_element = None,
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
            buf.clear();
        }
    }

    let emu_to_inches = |emu: i64| -> f64 { emu as f64 / 914400.0 };

    let info = PptxInfo {
        file: input.display().to_string(),
        slide_count,
        width_emu,
        height_emu,
        width_inches: width_emu.map(emu_to_inches),
        height_inches: height_emu.map(emu_to_inches),
        title,
        creator,
        last_modified_by,
        description,
    };

    println!("{}", serde_json::to_string_pretty(&info)?);
    Ok(())
}

fn cmd_unpack(input: &Path, output: &Path) -> Result<()> {
    let file = fs::File::open(input)
        .with_context(|| format!("Failed to open '{}'", input.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("'{}' is not a valid ZIP/PPTX file", input.display()))?;

    let canonical_output = fs::canonicalize(output)
        .or_else(|_| {
            fs::create_dir_all(output)?;
            fs::canonicalize(output)
        })
        .with_context(|| format!("Failed to resolve output directory '{}'", output.display()))?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let entry_name = entry.name().to_string();

        // Zip Slip protection: reject entries with path traversal components
        if entry_name.contains("..") {
            anyhow::bail!(
                "Refusing to extract '{}': path contains '..' component (possible zip slip attack)",
                entry_name
            );
        }

        let out_path = canonical_output.join(&entry_name);

        // Belt-and-suspenders: verify resolved path is inside output directory
        if let Ok(canonical_out) = fs::canonicalize(&out_path).or_else(|_| {
            // File doesn't exist yet; canonicalize parent instead
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
                let cp = fs::canonicalize(parent)?;
                Ok::<std::path::PathBuf, std::io::Error>(cp.join(out_path.file_name().unwrap_or_default()))
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::Other, "no parent"))
            }
        }) {
            if !canonical_out.starts_with(&canonical_output) {
                anyhow::bail!(
                    "Refusing to extract '{}': resolved path escapes output directory",
                    entry_name
                );
            }
        }

        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
            continue;
        }

        // Ensure parent directory exists
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut raw_bytes = Vec::new();
        entry.read_to_end(&mut raw_bytes)?;

        // Pretty-print XML files, write others as-is
        if entry_name.ends_with(".xml") || entry_name.ends_with(".rels") {
            match pretty_print_xml(&raw_bytes) {
                Ok(pretty) => {
                    let mut out_file = fs::File::create(&out_path)?;
                    out_file.write_all(pretty.as_bytes())?;
                }
                Err(_) => {
                    // If XML parsing fails, write raw bytes
                    let mut out_file = fs::File::create(&out_path)?;
                    out_file.write_all(&raw_bytes)?;
                }
            }
        } else {
            let mut out_file = fs::File::create(&out_path)?;
            out_file.write_all(&raw_bytes)?;
        }
    }

    eprintln!(
        "Unpacked '{}' to '{}'",
        input.display(),
        output.display()
    );
    Ok(())
}

fn cmd_pack(input: &Path, output: &Path) -> Result<()> {
    if !input.is_dir() {
        anyhow::bail!("'{}' is not a directory", input.display());
    }

    // Ensure parent of output exists
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let out_file = fs::File::create(output)
        .with_context(|| format!("Failed to create '{}'", output.display()))?;
    let mut zip_writer = zip::ZipWriter::new(out_file);

    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    // Walk the directory recursively and add files
    fn walk_dir(
        base: &Path,
        current: &Path,
        zip_writer: &mut zip::ZipWriter<fs::File>,
        options: zip::write::SimpleFileOptions,
    ) -> Result<()> {
        let mut entries: Vec<_> = fs::read_dir(current)?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let path = entry.path();
            let relative = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");

            if path.is_dir() {
                walk_dir(base, &path, zip_writer, options)?;
            } else {
                let mut file_bytes = Vec::new();
                fs::File::open(&path)?.read_to_end(&mut file_bytes)?;
                zip_writer.start_file(&relative, options)?;
                zip_writer.write_all(&file_bytes)?;
            }
        }
        Ok(())
    }

    walk_dir(input, input, &mut zip_writer, options)?;
    zip_writer.finish()?;

    eprintln!(
        "Packed '{}' into '{}'",
        input.display(),
        output.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Slide JSON schema
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SlideInput {
    title: String,
    #[serde(default)]
    body: String,
}

// ---------------------------------------------------------------------------
// Create
// ---------------------------------------------------------------------------

fn cmd_create(output: &Path, slides_json: &str) -> Result<()> {
    let slides: Vec<SlideInput> =
        serde_json::from_str(slides_json).with_context(|| "Invalid JSON for --slides")?;

    if slides.is_empty() {
        anyhow::bail!("At least one slide is required");
    }

    // Ensure parent of output exists
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let out_file = fs::File::create(output)
        .with_context(|| format!("Failed to create '{}'", output.display()))?;
    let mut zip = zip::ZipWriter::new(out_file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let slide_count = slides.len();

    // [Content_Types].xml
    zip.start_file("[Content_Types].xml", opts)?;
    zip.write_all(templates::content_types_xml(slide_count).as_bytes())?;

    // _rels/.rels
    zip.start_file("_rels/.rels", opts)?;
    zip.write_all(templates::rels_xml().as_bytes())?;

    // ppt/presentation.xml
    zip.start_file("ppt/presentation.xml", opts)?;
    zip.write_all(templates::presentation_xml(slide_count).as_bytes())?;

    // ppt/_rels/presentation.xml.rels
    zip.start_file("ppt/_rels/presentation.xml.rels", opts)?;
    zip.write_all(templates::presentation_rels_xml(slide_count).as_bytes())?;

    // ppt/slideMasters/slideMaster1.xml
    zip.start_file("ppt/slideMasters/slideMaster1.xml", opts)?;
    zip.write_all(templates::slide_master_xml().as_bytes())?;

    // ppt/slideMasters/_rels/slideMaster1.xml.rels
    zip.start_file("ppt/slideMasters/_rels/slideMaster1.xml.rels", opts)?;
    zip.write_all(templates::slide_master_rels_xml().as_bytes())?;

    // ppt/slideLayouts/slideLayout1.xml
    zip.start_file("ppt/slideLayouts/slideLayout1.xml", opts)?;
    zip.write_all(templates::slide_layout_xml().as_bytes())?;

    // ppt/slideLayouts/_rels/slideLayout1.xml.rels
    zip.start_file("ppt/slideLayouts/_rels/slideLayout1.xml.rels", opts)?;
    zip.write_all(templates::slide_layout_rels_xml().as_bytes())?;

    // ppt/theme/theme1.xml
    zip.start_file("ppt/theme/theme1.xml", opts)?;
    zip.write_all(templates::theme_xml().as_bytes())?;

    // Slides
    for (i, slide) in slides.iter().enumerate() {
        let num = i + 1;
        zip.start_file(format!("ppt/slides/slide{num}.xml"), opts)?;
        zip.write_all(templates::slide_xml(&slide.title, &slide.body).as_bytes())?;

        zip.start_file(format!("ppt/slides/_rels/slide{num}.xml.rels"), opts)?;
        zip.write_all(templates::slide_rels_xml().as_bytes())?;
    }

    zip.finish()?;
    eprintln!(
        "Created '{}' with {} slide(s)",
        output.display(),
        slide_count
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// AddSlide
// ---------------------------------------------------------------------------

fn cmd_add_slide(input: &Path, title: &str, body: &str, output: &Path) -> Result<()> {
    let file = fs::File::open(input)
        .with_context(|| format!("Failed to open '{}'", input.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("'{}' is not a valid ZIP/PPTX file", input.display()))?;

    // Count existing slides
    let existing_slides = slide_entries(&archive);
    let existing_count = existing_slides.len();
    let new_num = existing_count + 1;

    // Ensure parent of output exists
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let out_file = fs::File::create(output)
        .with_context(|| format!("Failed to create '{}'", output.display()))?;
    let mut zip = zip::ZipWriter::new(out_file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    // Copy all existing entries, replacing presentation.xml, presentation.xml.rels, and [Content_Types].xml
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;

        match name.as_str() {
            "[Content_Types].xml" => {
                zip.start_file(&name, opts)?;
                zip.write_all(
                    patch_content_types_add_slide(&data, new_num)?.as_bytes(),
                )?;
            }
            "ppt/presentation.xml" => {
                zip.start_file(&name, opts)?;
                zip.write_all(
                    patch_presentation_add_slide(&data, new_num)?.as_bytes(),
                )?;
            }
            "ppt/_rels/presentation.xml.rels" => {
                zip.start_file(&name, opts)?;
                zip.write_all(
                    patch_presentation_rels_add_slide(&data, new_num)?.as_bytes(),
                )?;
            }
            _ => {
                zip.start_file(&name, opts)?;
                zip.write_all(&data)?;
            }
        }
    }

    // Add the new slide
    zip.start_file(format!("ppt/slides/slide{new_num}.xml"), opts)?;
    zip.write_all(templates::slide_xml(title, body).as_bytes())?;

    // Add slide rels
    zip.start_file(
        format!("ppt/slides/_rels/slide{new_num}.xml.rels"),
        opts,
    )?;
    zip.write_all(templates::slide_rels_xml().as_bytes())?;

    zip.finish()?;
    eprintln!(
        "Added slide {} to '{}' -> '{}'",
        new_num,
        input.display(),
        output.display()
    );
    Ok(())
}

/// Patch [Content_Types].xml to add a new slide override.
fn patch_content_types_add_slide(xml_bytes: &[u8], slide_num: usize) -> Result<String> {
    let mut content = String::from_utf8_lossy(xml_bytes).to_string();
    let new_override = format!(
        r#"<Override PartName="/ppt/slides/slide{slide_num}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
    );
    // Insert before closing </Types>
    if let Some(pos) = content.rfind("</Types>") {
        content.insert_str(pos, &format!("  {new_override}\n"));
    } else {
        anyhow::bail!("Could not find </Types> in [Content_Types].xml");
    }
    Ok(content)
}

/// Patch ppt/presentation.xml to add a new slide reference.
fn patch_presentation_add_slide(xml_bytes: &[u8], _slide_num: usize) -> Result<String> {
    let mut content = String::from_utf8_lossy(xml_bytes).to_string();

    // Find the highest existing rId and sldId
    let mut max_rid: usize = 0;
    let mut max_sld_id: usize = 255;

    // Parse existing rId values from sldId elements
    for cap in content.match_indices("r:id=\"rId") {
        let start = cap.0 + 8; // after r:id="rId
        if let Some(end) = content[start..].find('"') {
            if let Ok(n) = content[start..start + end].parse::<usize>() {
                if n > max_rid {
                    max_rid = n;
                }
            }
        }
    }

    // Parse existing sldId id values
    for cap in content.match_indices("id=\"") {
        let start = cap.0 + 4;
        if let Some(end) = content[start..].find('"') {
            if let Ok(n) = content[start..start + end].parse::<usize>() {
                if n > max_sld_id && n < 2147483648 {
                    max_sld_id = n;
                }
            }
        }
    }

    let new_rid = max_rid + 1;
    let new_sld_id = max_sld_id + 1;

    let new_entry = format!(
        r#"<p:sldId id="{new_sld_id}" r:id="rId{new_rid}"/>"#
    );

    // Insert before </p:sldIdLst>
    if let Some(pos) = content.find("</p:sldIdLst>") {
        content.insert_str(pos, &format!("    {new_entry}\n  "));
    } else {
        anyhow::bail!("Could not find </p:sldIdLst> in presentation.xml");
    }
    Ok(content)
}

/// Patch ppt/_rels/presentation.xml.rels to add a slide relationship.
fn patch_presentation_rels_add_slide(xml_bytes: &[u8], slide_num: usize) -> Result<String> {
    let mut content = String::from_utf8_lossy(xml_bytes).to_string();

    // Find the highest existing rId
    let mut max_rid: usize = 0;
    for cap in content.match_indices("Id=\"rId") {
        let start = cap.0 + 7; // after Id="rId
        if let Some(end) = content[start..].find('"') {
            if let Ok(n) = content[start..start + end].parse::<usize>() {
                if n > max_rid {
                    max_rid = n;
                }
            }
        }
    }

    let new_rid = max_rid + 1;
    let new_rel = format!(
        r#"<Relationship Id="rId{new_rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{slide_num}.xml"/>"#
    );

    // Insert before </Relationships>
    if let Some(pos) = content.rfind("</Relationships>") {
        content.insert_str(pos, &format!("  {new_rel}\n"));
    } else {
        anyhow::bail!("Could not find </Relationships> in presentation.xml.rels");
    }
    Ok(content)
}

// ---------------------------------------------------------------------------
// ToPdf
// ---------------------------------------------------------------------------

fn find_libreoffice() -> Option<PathBuf> {
    // Check common locations
    let candidates = [
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
        "/usr/bin/soffice",
        "/usr/local/bin/soffice",
        "/usr/bin/libreoffice",
    ];
    for c in &candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    // Try PATH
    if let Ok(output) = Command::new("which").arg("soffice").output() {
        if output.status.success() {
            let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path_str.is_empty() {
                return Some(PathBuf::from(path_str));
            }
        }
    }
    None
}

fn cmd_to_pdf(input: &Path, output: &Path) -> Result<()> {
    let soffice = find_libreoffice().ok_or_else(|| {
        anyhow::anyhow!(
            "LibreOffice not found. Install: brew install --cask libreoffice"
        )
    })?;

    let input_abs = fs::canonicalize(input)
        .with_context(|| format!("Failed to resolve '{}'", input.display()))?;

    // Ensure output parent exists
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    // LibreOffice outputs to a directory with the same base name but .pdf extension
    let temp_dir = tempfile::tempdir()?;
    let status = Command::new(&soffice)
        .args([
            "--headless",
            "--convert-to",
            "pdf",
            "--outdir",
        ])
        .arg(temp_dir.path())
        .arg(&input_abs)
        .status()
        .with_context(|| "Failed to run LibreOffice")?;

    if !status.success() {
        anyhow::bail!("LibreOffice conversion failed with exit code {:?}", status.code());
    }

    // Find the generated PDF in temp dir
    let stem = input_abs
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let pdf_in_temp = temp_dir.path().join(format!("{stem}.pdf"));

    if !pdf_in_temp.exists() {
        anyhow::bail!(
            "Expected PDF '{}' was not created by LibreOffice",
            pdf_in_temp.display()
        );
    }

    fs::copy(&pdf_in_temp, output).with_context(|| {
        format!("Failed to copy PDF to '{}'", output.display())
    })?;

    eprintln!(
        "Converted '{}' to '{}'",
        input.display(),
        output.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// ToImages
// ---------------------------------------------------------------------------

fn cmd_to_images(input: &Path, output: &Path, format: &str, dpi: u32) -> Result<()> {
    let fmt = match format.to_lowercase().as_str() {
        "png" => "png",
        "jpg" | "jpeg" => "jpeg",
        other => anyhow::bail!("Unsupported format '{}'. Use png or jpg.", other),
    };

    let soffice = find_libreoffice().ok_or_else(|| {
        anyhow::anyhow!(
            "LibreOffice not found. Install: brew install --cask libreoffice"
        )
    })?;

    // Check for pdftoppm
    let pdftoppm_available = Command::new("which")
        .arg("pdftoppm")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);

    if !pdftoppm_available {
        anyhow::bail!(
            "pdftoppm not found. Install: brew install poppler"
        );
    }

    let input_abs = fs::canonicalize(input)
        .with_context(|| format!("Failed to resolve '{}'", input.display()))?;

    fs::create_dir_all(output)?;
    let output_abs = fs::canonicalize(output)?;

    // Step 1: Convert PPTX to PDF via LibreOffice
    let temp_dir = tempfile::tempdir()?;
    let status = Command::new(&soffice)
        .args(["--headless", "--convert-to", "pdf", "--outdir"])
        .arg(temp_dir.path())
        .arg(&input_abs)
        .status()
        .with_context(|| "Failed to run LibreOffice")?;

    if !status.success() {
        anyhow::bail!("LibreOffice conversion failed");
    }

    let stem = input_abs
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let pdf_path = temp_dir.path().join(format!("{stem}.pdf"));

    if !pdf_path.exists() {
        anyhow::bail!("LibreOffice did not produce expected PDF");
    }

    // Step 2: Convert PDF to images via pdftoppm
    let output_prefix = output_abs.join("slide");

    let mut cmd = Command::new("pdftoppm");
    cmd.arg("-r").arg(dpi.to_string());

    if fmt == "png" {
        cmd.arg("-png");
    } else {
        cmd.arg("-jpeg");
    }

    cmd.arg(&pdf_path).arg(&output_prefix);

    let status = cmd
        .status()
        .with_context(|| "Failed to run pdftoppm")?;

    if !status.success() {
        anyhow::bail!("pdftoppm conversion failed");
    }

    eprintln!(
        "Converted '{}' to images in '{}'",
        input.display(),
        output.display()
    );
    Ok(())
}
