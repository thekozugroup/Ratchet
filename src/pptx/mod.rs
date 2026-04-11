use anyhow::{Context, Result};
use clap::Subcommand;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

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
}

pub fn run(action: PptxAction) -> Result<()> {
    match action {
        PptxAction::Read { input } => cmd_read(&input),
        PptxAction::Info { input } => cmd_info(&input),
        PptxAction::Unpack { input, output } => cmd_unpack(&input, &output),
        PptxAction::Pack { input, output } => cmd_pack(&input, &output),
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
