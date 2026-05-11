use anyhow::{bail, Context, Result};
use clap::Subcommand;
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::reader::Reader;
use quick_xml::writer::Writer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::ZipArchive;

#[derive(Subcommand)]
pub enum DocxAction {
    /// Extract text as markdown with headings and lists
    Read {
        /// Input .docx file
        input: PathBuf,
    },
    /// Show document info as JSON (word count, metadata)
    Info {
        /// Input .docx file
        input: PathBuf,
    },
    /// Extract ZIP contents, pretty-print XML, merge adjacent runs
    Unpack {
        /// Input .docx file
        input: PathBuf,
        /// Output directory
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Repack directory into .docx
    Pack {
        /// Input directory (previously unpacked)
        input: PathBuf,
        /// Output .docx file
        #[arg(short, long)]
        output: PathBuf,
        /// Original .docx to copy missing files from
        #[arg(long)]
        original: Option<PathBuf>,
    },
    /// Validate .docx for common XML issues
    Validate {
        /// Input .docx file
        input: PathBuf,
    },
    /// Create a new .docx from structured JSON
    Create {
        /// Output .docx file
        #[arg(short, long)]
        output: PathBuf,
        /// JSON data describing paragraphs, headings, and tables
        #[arg(long)]
        data: String,
    },
    /// Insert a table into an existing .docx
    AddTable {
        /// Input .docx file
        input: PathBuf,
        /// JSON data with headers and rows
        #[arg(long)]
        data: String,
        /// Output .docx file
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Embed an image into an existing .docx
    InsertImage {
        /// Input .docx file
        input: PathBuf,
        /// Path to the image file
        #[arg(long)]
        image: PathBuf,
        /// Image width in EMUs / 9525 (pixels). Default 300
        #[arg(long, default_value = "300")]
        width: u32,
        /// Output .docx file
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add a header to all pages of an existing .docx
    AddHeader {
        /// Input .docx file
        input: PathBuf,
        /// Header text
        #[arg(long)]
        text: String,
        /// Output .docx file
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert .docx to PDF via LibreOffice
    ToPdf {
        /// Input .docx file
        input: PathBuf,
        /// Output .pdf file
        #[arg(short, long)]
        output: PathBuf,
    },
}

pub fn run(action: DocxAction) -> Result<()> {
    match action {
        DocxAction::Read { input } => cmd_read(&input),
        DocxAction::Info { input } => cmd_info(&input),
        DocxAction::Unpack { input, output } => cmd_unpack(&input, &output),
        DocxAction::Pack {
            input,
            output,
            original,
        } => cmd_pack(&input, &output, original.as_deref()),
        DocxAction::Validate { input } => cmd_validate(&input),
        DocxAction::Create { output, data } => cmd_create(&output, &data),
        DocxAction::AddTable {
            input,
            data,
            output,
        } => cmd_add_table(&input, &data, &output),
        DocxAction::InsertImage {
            input,
            image,
            width,
            output,
        } => cmd_insert_image(&input, &image, width, &output),
        DocxAction::AddHeader {
            input,
            text,
            output,
        } => cmd_add_header(&input, &text, &output),
        DocxAction::ToPdf { input, output } => cmd_to_pdf(&input, &output),
    }
}

// ── Read ──

fn cmd_read(path: &Path) -> Result<()> {
    let data = fs::read(path).context("Failed to read input file")?;
    let mut archive = ZipArchive::new(Cursor::new(&data)).context("Invalid ZIP/DOCX")?;
    let xml = read_zip_entry(&mut archive, "word/document.xml")?;
    let markdown = xml_to_markdown(&xml)?;
    print!("{markdown}");
    Ok(())
}

fn xml_to_markdown(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut in_paragraph = false;
    let mut in_run = false;
    let mut in_text = false;
    let mut heading_level: Option<u8> = None;
    let mut is_list_item = false;
    let mut para_text = String::new();
    let mut depth = 0u32;
    let mut in_del = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"p" => {
                        in_paragraph = true;
                        heading_level = None;
                        is_list_item = false;
                        para_text.clear();
                        depth = 0;
                    }
                    b"r" if in_paragraph => {
                        in_run = true;
                    }
                    b"t" if in_run => {
                        in_text = true;
                    }
                    b"pStyle" if in_paragraph && depth <= 1 => {
                        if let Some(val) = get_attr(e, b"w:val") {
                            heading_level = parse_heading_level(&val);
                        }
                    }
                    b"numPr" if in_paragraph => {
                        is_list_item = true;
                    }
                    b"del" => {
                        in_del = true;
                    }
                    b"pPr" => {
                        depth += 1;
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"p" => {
                        if in_paragraph {
                            let text = para_text.trim_end();
                            if !text.is_empty() {
                                if is_list_item {
                                    out.push_str("- ");
                                    out.push_str(text);
                                } else if let Some(level) = heading_level {
                                    for _ in 0..level {
                                        out.push('#');
                                    }
                                    out.push(' ');
                                    out.push_str(text);
                                } else {
                                    out.push_str(text);
                                }
                                out.push('\n');
                                out.push('\n');
                            }
                            in_paragraph = false;
                        }
                    }
                    b"r" => {
                        in_run = false;
                        in_text = false;
                    }
                    b"t" => {
                        in_text = false;
                    }
                    b"del" => {
                        in_del = false;
                    }
                    b"pPr" => {
                        depth = depth.saturating_sub(1);
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"pStyle" if in_paragraph => {
                        if let Some(val) = get_attr(e, b"w:val") {
                            heading_level = parse_heading_level(&val);
                        }
                    }
                    b"numPr" if in_paragraph => {
                        is_list_item = true;
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                if in_text && !in_del {
                    let text = e.unescape().unwrap_or_default();
                    para_text.push_str(&text);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => bail!("XML parse error: {e}"),
            _ => {}
        }
    }
    Ok(out)
}

fn parse_heading_level(style: &str) -> Option<u8> {
    let s = style.to_lowercase();
    if let Some(rest) = s.strip_prefix("heading") {
        rest.trim().parse::<u8>().ok().filter(|&n| n >= 1 && n <= 6)
    } else {
        None
    }
}

// ── Info ──

#[derive(Serialize)]
struct DocxInfo {
    word_count: usize,
    paragraph_count: usize,
    character_count: usize,
    character_count_with_spaces: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    metadata: BTreeMap<String, String>,
}

fn cmd_info(path: &Path) -> Result<()> {
    let data = fs::read(path).context("Failed to read input file")?;
    let mut archive = ZipArchive::new(Cursor::new(&data)).context("Invalid ZIP/DOCX")?;
    let xml = read_zip_entry(&mut archive, "word/document.xml")?;
    let markdown = xml_to_markdown(&xml)?;

    let mut word_count = 0usize;
    let mut paragraph_count = 0usize;
    let mut char_count = 0usize;
    let mut char_count_spaces = 0usize;

    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        paragraph_count += 1;
        // Strip markdown prefix for counting
        let text = trimmed
            .strip_prefix("- ")
            .or_else(|| {
                let t = trimmed.trim_start_matches('#');
                if t.len() < trimmed.len() {
                    t.strip_prefix(' ')
                } else {
                    None
                }
            })
            .unwrap_or(trimmed);
        char_count_spaces += text.chars().count();
        char_count += text.chars().filter(|c| !c.is_whitespace()).count();
        word_count += text.split_whitespace().count();
    }

    let metadata = extract_core_metadata(&mut archive);

    let info = DocxInfo {
        word_count,
        paragraph_count,
        character_count: char_count,
        character_count_with_spaces: char_count_spaces,
        metadata,
    };
    println!("{}", serde_json::to_string_pretty(&info)?);
    Ok(())
}

fn extract_core_metadata(archive: &mut ZipArchive<Cursor<&Vec<u8>>>) -> BTreeMap<String, String> {
    let mut meta = BTreeMap::new();
    let xml = match read_zip_entry(archive, "docProps/core.xml") {
        Ok(x) => x,
        Err(_) => return meta,
    };
    let mut reader = Reader::from_str(&xml);
    let mut current_tag: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let qname = e.name();
                let local = String::from_utf8_lossy(local_name(qname.as_ref())).to_string();
                current_tag = Some(local);
            }
            Ok(Event::Text(ref e)) => {
                if let Some(ref tag) = current_tag {
                    if let Ok(text) = e.unescape() {
                        let t = text.trim().to_string();
                        if !t.is_empty() {
                            meta.insert(tag.clone(), t);
                        }
                    }
                }
            }
            Ok(Event::End(_)) => {
                current_tag = None;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    meta
}

// ── Unpack ──

fn cmd_unpack(input: &Path, output: &Path) -> Result<()> {
    let data = fs::read(input).context("Failed to read input file")?;
    let mut archive = ZipArchive::new(Cursor::new(&data)).context("Invalid ZIP/DOCX")?;

    fs::create_dir_all(output)?;
    let canonical_output = fs::canonicalize(output)
        .with_context(|| format!("Failed to resolve output directory '{}'", output.display()))?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name = file.name().to_string();

        // Zip Slip protection: reject entries with path traversal components
        if name.contains("..") {
            bail!(
                "Refusing to extract '{}': path contains '..' component (possible zip slip attack)",
                name
            );
        }

        let dest = canonical_output.join(&name);

        // Belt-and-suspenders: verify resolved path is inside output directory
        if let Ok(canonical_dest) = fs::canonicalize(&dest).or_else(|_| {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
                let cp = fs::canonicalize(parent)?;
                Ok::<PathBuf, std::io::Error>(cp.join(dest.file_name().unwrap_or_default()))
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::Other, "no parent"))
            }
        }) {
            if !canonical_dest.starts_with(&canonical_output) {
                bail!(
                    "Refusing to extract '{}': resolved path escapes output directory",
                    name
                );
            }
        }

        if file.is_dir() {
            fs::create_dir_all(&dest)?;
            continue;
        }

        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;

        if name.ends_with(".xml") || name.ends_with(".rels") {
            let xml_str = String::from_utf8_lossy(&buf);
            let pretty = pretty_print_xml(&xml_str)?;
            let processed = if name == "word/document.xml" {
                merge_adjacent_runs(&pretty)?
            } else {
                pretty
            };
            fs::write(&dest, processed)?;
        } else {
            fs::write(&dest, &buf)?;
        }
    }

    eprintln!("Unpacked to {}", output.display());
    Ok(())
}

fn pretty_print_xml(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);

    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(event) => writer.write_event(event)?,
            Err(e) => bail!("XML parse error during pretty-print: {e}"),
        }
    }

    let result = writer.into_inner().into_inner();
    Ok(String::from_utf8(result)?)
}

fn compact_xml(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut in_text_element = false; // true when inside <w:t>

    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                if local == b"t" {
                    in_text_element = true;
                }
                writer.write_event(Event::Start(e.clone()))?;
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                if local == b"t" {
                    in_text_element = false;
                }
                writer.write_event(Event::End(e.clone()))?;
            }
            Ok(Event::Text(ref e)) => {
                if in_text_element {
                    // Inside <w:t>: the pretty-printer may have added newlines and
                    // indentation around the actual text content. Collapse all
                    // whitespace sequences that contain a newline into nothing,
                    // but preserve original spaces within the text.
                    let raw = e.unescape().unwrap_or_default();
                    // Split by newline-containing whitespace runs, trim each segment,
                    // then rejoin. This removes pretty-print indentation while
                    // preserving intentional spaces.
                    let mut result = String::new();
                    let mut chars = raw.chars().peekable();
                    let mut in_indent_ws = false;
                    let mut ws_buf = String::new();
                    while let Some(c) = chars.next() {
                        if c == '\n' || c == '\r' {
                            in_indent_ws = true;
                            ws_buf.clear();
                        } else if in_indent_ws && (c == ' ' || c == '\t') {
                            // Skip indentation after newline
                        } else {
                            if in_indent_ws {
                                in_indent_ws = false;
                            }
                            result.push(c);
                        }
                    }
                    writer.write_event(Event::Text(BytesText::new(&result)))?;
                } else {
                    // Outside text elements: skip pure whitespace (indentation)
                    let raw = e.unescape().unwrap_or_default();
                    if raw.trim().is_empty() {
                        continue;
                    }
                    writer.write_event(Event::Text(e.clone()))?;
                }
            }
            Ok(event) => writer.write_event(event)?,
            Err(e) => bail!("XML parse error during compact: {e}"),
        }
    }

    let result = writer.into_inner().into_inner();
    Ok(String::from_utf8(result)?)
}

fn merge_adjacent_runs(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);

    let mut pending_runs: Vec<(Option<String>, String)> = Vec::new(); // (rPr xml, text)
    let mut in_run = false;
    let mut run_depth = 0u32;
    let mut current_rpr: Option<String> = None;
    let mut current_text = String::new();
    let mut capturing_rpr = false;
    let mut rpr_buf: Vec<u8> = Vec::new();
    let mut in_paragraph = false;

    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"p" => {
                        in_paragraph = true;
                        pending_runs.clear();
                        writer.write_event(Event::Start(e.clone()))?;
                    }
                    b"r" if in_paragraph && !in_run => {
                        in_run = true;
                        run_depth = 0;
                        current_rpr = None;
                        current_text.clear();
                    }
                    b"rPr" if in_run && run_depth == 0 => {
                        capturing_rpr = true;
                        rpr_buf.clear();
                        let mut w = Writer::new(Cursor::new(&mut rpr_buf));
                        w.write_event(Event::Start(e.clone()))?;
                    }
                    b"t" if in_run && !capturing_rpr => {
                        // skip start tag, we'll capture text
                    }
                    _ if in_run => {
                        if capturing_rpr {
                            let mut w = Writer::new(Cursor::new(&mut rpr_buf));
                            w.write_event(Event::Start(e.clone()))?;
                        }
                        run_depth += 1;
                    }
                    _ => {
                        flush_runs(&mut pending_runs, &mut writer)?;
                        writer.write_event(Event::Start(e.clone()))?;
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"p" => {
                        flush_runs(&mut pending_runs, &mut writer)?;
                        in_paragraph = false;
                        writer.write_event(Event::End(e.clone()))?;
                    }
                    b"r" if in_run => {
                        pending_runs.push((current_rpr.take(), current_text.clone()));
                        current_text.clear();
                        in_run = false;
                    }
                    b"rPr" if capturing_rpr => {
                        let mut w = Writer::new(Cursor::new(&mut rpr_buf));
                        w.write_event(Event::End(e.clone()))?;
                        current_rpr = Some(String::from_utf8_lossy(&rpr_buf).to_string());
                        capturing_rpr = false;
                    }
                    b"t" if in_run && !capturing_rpr => {
                        // skip end tag
                    }
                    _ if in_run => {
                        if capturing_rpr {
                            let mut w = Writer::new(Cursor::new(&mut rpr_buf));
                            w.write_event(Event::End(e.clone()))?;
                        }
                        run_depth = run_depth.saturating_sub(1);
                    }
                    _ => {
                        flush_runs(&mut pending_runs, &mut writer)?;
                        writer.write_event(Event::End(e.clone()))?;
                    }
                }
            }
            Ok(Event::Text(ref e)) => {
                if in_run && !capturing_rpr {
                    if let Ok(text) = e.unescape() {
                        current_text.push_str(&text);
                    }
                } else if capturing_rpr {
                    let mut w = Writer::new(Cursor::new(&mut rpr_buf));
                    w.write_event(Event::Text(e.clone()))?;
                } else {
                    writer.write_event(Event::Text(e.clone()))?;
                }
            }
            Ok(event) => {
                if capturing_rpr {
                    let mut w = Writer::new(Cursor::new(&mut rpr_buf));
                    w.write_event(event)?;
                } else if !in_run {
                    writer.write_event(event)?;
                }
            }
            Err(e) => bail!("XML parse error during run merge: {e}"),
        }
    }

    let result = writer.into_inner().into_inner();
    Ok(String::from_utf8(result)?)
}

fn flush_runs(runs: &mut Vec<(Option<String>, String)>, writer: &mut Writer<Cursor<Vec<u8>>>) -> Result<()> {
    if runs.is_empty() {
        return Ok(());
    }

    // Group consecutive runs with same rPr
    let mut merged: Vec<(Option<String>, String)> = Vec::new();
    for (rpr, text) in runs.drain(..) {
        if let Some(last) = merged.last_mut() {
            if last.0 == rpr {
                last.1.push_str(&text);
                continue;
            }
        }
        merged.push((rpr, text));
    }

    for (rpr, text) in merged {
        writer.write_event(Event::Start(BytesStart::new("w:r")))?;

        if let Some(ref rpr_xml) = rpr {
            // Write the rPr element by re-parsing it
            let mut rpr_reader = Reader::from_str(rpr_xml);
            loop {
                match rpr_reader.read_event() {
                    Ok(Event::Eof) => break,
                    Ok(ev) => writer.write_event(ev)?,
                    Err(_) => break,
                }
            }
        }

        let needs_preserve = text.starts_with(' ') || text.ends_with(' ') || text.contains("  ");
        let mut t_start = BytesStart::new("w:t");
        if needs_preserve {
            t_start.push_attribute(("xml:space", "preserve"));
        }
        writer.write_event(Event::Start(t_start))?;
        writer.write_event(Event::Text(BytesText::new(&text)))?;
        writer.write_event(Event::End(BytesEnd::new("w:t")))?;

        writer.write_event(Event::End(BytesEnd::new("w:r")))?;
    }

    Ok(())
}

// ── Pack ──

fn cmd_pack(input: &Path, output: &Path, original: Option<&Path>) -> Result<()> {
    if !input.is_dir() {
        bail!("{} is not a directory", input.display());
    }

    let file = fs::File::create(output).context("Failed to create output file")?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let mut packed_files = std::collections::HashSet::new();

    // Pack all files from the directory
    pack_directory(input, input, &mut zip, options, &mut packed_files)?;

    // If original provided, copy any missing files
    if let Some(orig_path) = original {
        let orig_data = fs::read(orig_path).context("Failed to read original file")?;
        let mut orig_archive = ZipArchive::new(Cursor::new(&orig_data))?;

        for i in 0..orig_archive.len() {
            let mut entry = orig_archive.by_index(i)?;
            let name = entry.name().to_string();

            if packed_files.contains(&name) || entry.is_dir() {
                continue;
            }

            zip.start_file(&name, options)?;
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            zip.write_all(&buf)?;
            packed_files.insert(name);
        }
    }

    zip.finish()?;
    eprintln!("Created {}", output.display());
    Ok(())
}

fn pack_directory(
    base: &Path,
    dir: &Path,
    zip: &mut zip::ZipWriter<fs::File>,
    options: SimpleFileOptions,
    packed: &mut std::collections::HashSet<String>,
) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.path());

    for entry in entries {
        let path = entry.path();
        let rel = path.strip_prefix(base)?.to_string_lossy().to_string();

        if path.is_dir() {
            pack_directory(base, &path, zip, options, packed)?;
        } else {
            zip.start_file(&rel, options)?;
            let data = fs::read(&path)?;
            // Compact XML files to remove pretty-print whitespace
            if rel.ends_with(".xml") || rel.ends_with(".rels") {
                let xml_str = String::from_utf8_lossy(&data);
                let compacted = compact_xml(&xml_str)?;
                zip.write_all(compacted.as_bytes())?;
            } else {
                zip.write_all(&data)?;
            }
            packed.insert(rel);
        }
    }
    Ok(())
}

// ── Validate ──

fn cmd_validate(path: &Path) -> Result<()> {
    let data = fs::read(path).context("Failed to read input file")?;
    let mut archive = ZipArchive::new(Cursor::new(&data)).context("Invalid ZIP/DOCX")?;
    let mut issues: Vec<String> = Vec::new();

    let key_files = [
        "[Content_Types].xml",
        "word/document.xml",
        "_rels/.rels",
    ];

    // Check key files exist and are well-formed XML
    for name in &key_files {
        match read_zip_entry(&mut archive, name) {
            Ok(xml) => {
                if let Err(e) = validate_xml_wellformed(&xml) {
                    issues.push(format!("{name}: malformed XML: {e}"));
                }
            }
            Err(_) => {
                issues.push(format!("{name}: missing from archive"));
            }
        }
    }

    // Detailed validation of document.xml
    if let Ok(xml) = read_zip_entry(&mut archive, "word/document.xml") {
        validate_document_xml(&xml, &mut issues);
    }

    // Check optional files
    for optional in ["word/styles.xml", "word/settings.xml"] {
        if let Ok(xml) = read_zip_entry(&mut archive, optional) {
            if let Err(e) = validate_xml_wellformed(&xml) {
                issues.push(format!("{optional}: malformed XML: {e}"));
            }
        }
    }

    if issues.is_empty() {
        println!("No issues found.");
    } else {
        println!("Found {} issue(s):", issues.len());
        for (i, issue) in issues.iter().enumerate() {
            println!("  {}. {issue}", i + 1);
        }
    }
    Ok(())
}

fn validate_xml_wellformed(xml: &str) -> Result<()> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(e) => bail!("{e}"),
        }
    }
}

fn validate_document_xml(xml: &str, issues: &mut Vec<String>) {
    let mut reader = Reader::from_str(xml);
    let mut line_approx = 1usize;

    let ppr_order = [
        "pStyle", "keepNext", "keepLines", "pageBreakBefore", "widowControl",
        "numPr", "suppressLineNumbers", "pBdr", "shd", "tabs",
        "suppressAutoHyphens", "spacing", "ind", "jc", "outlineLvl", "rPr",
    ];

    let mut in_ppr = false;
    let mut last_ppr_index: Option<usize> = None;
    let mut in_run = false;

    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Err(e) => {
                issues.push(format!("XML parse error near line {line_approx}: {e}"));
                break;
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"pPr" => {
                        in_ppr = true;
                        last_ppr_index = None;
                    }
                    b"r" => {
                        in_run = true;
                    }
                    b"t" if in_run => {
                        // Check xml:space on w:t with text content handled below
                    }
                    b"rsidR" | b"rsidRDefault" | b"rsidP" | b"rsidRPr" => {
                        if let Some(val) = get_attr(e, b"w:val")
                            .or_else(|| get_attr_unqualified(e, local))
                        {
                            validate_rsid(&val, local, line_approx, issues);
                        }
                    }
                    _ if in_ppr => {
                        let local_str = String::from_utf8_lossy(local).to_string();
                        if let Some(idx) = ppr_order.iter().position(|&s| s == local_str) {
                            if let Some(prev) = last_ppr_index {
                                if idx < prev {
                                    issues.push(format!(
                                        "word/document.xml near line {line_approx}: <w:{local_str}> is out of order in <w:pPr>"
                                    ));
                                }
                            }
                            last_ppr_index = Some(idx);
                        }
                    }
                    _ => {}
                }

                // Check for RSID attributes on any element
                for attr in e.attributes().flatten() {
                    let aname = String::from_utf8_lossy(local_name(attr.key.as_ref())).to_string();
                    if aname.starts_with("rsid") {
                        let val = String::from_utf8_lossy(&attr.value).to_string();
                        validate_rsid(&val, aname.as_bytes(), line_approx, issues);
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                match local {
                    b"pPr" => {
                        in_ppr = false;
                    }
                    b"r" => {
                        in_run = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                let text_bytes: &[u8] = e.as_ref();
                for &b in text_bytes {
                    if b == b'\n' {
                        line_approx += 1;
                    }
                }
            }
            _ => {}
        }
    }

    // Second pass: check xml:space="preserve" on w:t elements
    validate_wt_space_preserve(xml, issues);
}

fn validate_wt_space_preserve(xml: &str, issues: &mut Vec<String>) {
    let mut reader = Reader::from_str(xml);
    let mut wt_start: Option<(bool, usize)> = None; // (has_preserve, approx_line)
    let mut line_approx = 1usize;

    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Err(_) => break,
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                if local == b"t" {
                    let has_preserve = e.attributes().flatten().any(|a| {
                        let key = String::from_utf8_lossy(a.key.as_ref());
                        let val = String::from_utf8_lossy(&a.value);
                        (key == "xml:space" || key == "space") && val == "preserve"
                    });
                    wt_start = Some((has_preserve, line_approx));
                }
            }
            Ok(Event::Text(ref e)) => {
                if let Some((has_preserve, line)) = wt_start {
                    if let Ok(text) = e.unescape() {
                        let t = text.as_ref();
                        if (t.starts_with(' ') || t.ends_with(' ') || t.starts_with('\t') || t.ends_with('\t'))
                            && !has_preserve
                        {
                            issues.push(format!(
                                "word/document.xml near line {line}: <w:t> has leading/trailing whitespace but missing xml:space=\"preserve\""
                            ));
                        }
                    }
                }
                let tb: &[u8] = e.as_ref();
                for &b in tb {
                    if b == b'\n' {
                        line_approx += 1;
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                if local == b"t" {
                    wt_start = None;
                }
            }
            _ => {}
        }
    }
}

fn validate_rsid(val: &str, attr_name: &[u8], line: usize, issues: &mut Vec<String>) {
    let name = String::from_utf8_lossy(attr_name);
    if val.len() != 8 || !val.chars().all(|c| c.is_ascii_hexdigit()) {
        issues.push(format!(
            "word/document.xml near line {line}: invalid RSID value \"{val}\" on {name} (expected 8-digit hex)"
        ));
    }
}

// ── Create ──

#[derive(Deserialize)]
struct CreateData {
    paragraphs: Vec<CreateBlock>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum CreateBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        text: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

fn cmd_create(output: &Path, data: &str) -> Result<()> {
    let parsed: CreateData =
        serde_json::from_str(data).context("Failed to parse --data JSON")?;

    let mut doc = docx_rs::Docx::new();

    for block in parsed.paragraphs {
        match block {
            CreateBlock::Heading { level, text } => {
                let lvl = level.clamp(1, 6);
                let style_id = format!("Heading{lvl}");
                let p = docx_rs::Paragraph::new()
                    .add_run(docx_rs::Run::new().add_text(text))
                    .style(&style_id);
                doc = doc.add_paragraph(p);
            }
            CreateBlock::Paragraph { text } => {
                let p = docx_rs::Paragraph::new()
                    .add_run(docx_rs::Run::new().add_text(text));
                doc = doc.add_paragraph(p);
            }
            CreateBlock::Table { headers, rows } => {
                let header_cells: Vec<docx_rs::TableCell> = headers
                    .iter()
                    .map(|h| {
                        docx_rs::TableCell::new().add_paragraph(
                            docx_rs::Paragraph::new()
                                .add_run(docx_rs::Run::new().add_text(h).bold()),
                        )
                    })
                    .collect();
                let mut table = docx_rs::Table::new(vec![docx_rs::TableRow::new(header_cells)]);
                for row_data in &rows {
                    let cells: Vec<docx_rs::TableCell> = row_data
                        .iter()
                        .map(|cell| {
                            docx_rs::TableCell::new().add_paragraph(
                                docx_rs::Paragraph::new()
                                    .add_run(docx_rs::Run::new().add_text(cell)),
                            )
                        })
                        .collect();
                    table = table.add_row(docx_rs::TableRow::new(cells));
                }
                doc = doc.add_table(table);
            }
        }
    }

    let file = fs::File::create(output)
        .with_context(|| format!("Failed to create {}", output.display()))?;
    doc.build().pack(file).context("Failed to pack DOCX")?;
    eprintln!("Created {}", output.display());
    Ok(())
}

// ── AddTable ──

#[derive(Deserialize)]
struct TableData {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
}

fn cmd_add_table(input: &Path, data: &str, output: &Path) -> Result<()> {
    let table_data: TableData =
        serde_json::from_str(data).context("Failed to parse --data JSON")?;

    let input_bytes = fs::read(input).context("Failed to read input file")?;
    let mut archive = ZipArchive::new(Cursor::new(&input_bytes)).context("Invalid ZIP/DOCX")?;

    // Build the table XML
    let table_xml = build_table_xml(&table_data.headers, &table_data.rows);

    // Read and modify document.xml
    let doc_xml = read_zip_entry(&mut archive, "word/document.xml")?;
    let modified = doc_xml.replace("</w:body>", &format!("{table_xml}</w:body>"));

    // Repack
    repack_with_modified_entry(&input_bytes, "word/document.xml", modified.as_bytes(), output)?;
    eprintln!("Created {}", output.display());
    Ok(())
}

fn build_table_xml(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut xml = String::from("<w:tbl><w:tblPr><w:tblBorders>");
    for border in &["top", "left", "bottom", "right", "insideH", "insideV"] {
        xml.push_str(&format!(
            r#"<w:{border} w:val="single" w:sz="4" w:space="0" w:color="auto"/>"#
        ));
    }
    xml.push_str("</w:tblBorders></w:tblPr>");

    // Header row
    xml.push_str("<w:tr>");
    for h in headers {
        xml.push_str("<w:tc><w:p><w:pPr><w:rPr><w:b/></w:rPr></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>");
        xml.push_str(&escape_xml(h));
        xml.push_str("</w:t></w:r></w:p></w:tc>");
    }
    xml.push_str("</w:tr>");

    // Data rows
    for row in rows {
        xml.push_str("<w:tr>");
        for cell in row {
            xml.push_str("<w:tc><w:p><w:r><w:t>");
            xml.push_str(&escape_xml(cell));
            xml.push_str("</w:t></w:r></w:p></w:tc>");
        }
        xml.push_str("</w:tr>");
    }
    xml.push_str("</w:tbl>");
    xml
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

// ── InsertImage ──

fn cmd_insert_image(input: &Path, image_path: &Path, width_px: u32, output: &Path) -> Result<()> {
    let input_bytes = fs::read(input).context("Failed to read input file")?;
    let image_bytes = fs::read(image_path).context("Failed to read image file")?;

    let ext = image_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_lowercase();
    let content_type = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tiff" | "tif" => "image/tiff",
        _ => "image/png",
    };
    let media_filename = format!("image1.{ext}");
    let media_path = format!("word/media/{media_filename}");
    let rid = "rIdImage1";

    let mut archive = ZipArchive::new(Cursor::new(&input_bytes)).context("Invalid ZIP/DOCX")?;

    // 1. Modify document.xml.rels to add image relationship
    let rels_xml = read_zip_entry(&mut archive, "word/_rels/document.xml.rels")?;
    let new_rel = format!(
        r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/{media_filename}"/>"#
    );
    let modified_rels = rels_xml.replace("</Relationships>", &format!("{new_rel}</Relationships>"));

    // 2. Modify [Content_Types].xml to add image content type
    let ct_xml = read_zip_entry(&mut archive, "[Content_Types].xml")?;
    let ct_entry = format!(r#"<Default Extension="{ext}" ContentType="{content_type}"/>"#);
    let modified_ct = if ct_xml.contains(&format!("Extension=\"{ext}\"")) {
        ct_xml.clone()
    } else {
        ct_xml.replace("</Types>", &format!("{ct_entry}</Types>"))
    };

    // 3. Build drawing XML for the image
    let emu_width = width_px as u64 * 9525;
    // Assume a default aspect ratio height (same as width for simplicity; real impl would read image dimensions)
    let emu_height = emu_width; // square fallback
    let drawing_xml = format!(
        r#"<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{emu_width}" cy="{emu_height}"/><wp:docPr id="1" name="Picture 1"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="1" name="{media_filename}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{emu_width}" cy="{emu_height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    );

    // 4. Insert drawing into document.xml before </w:body>
    let doc_xml = read_zip_entry(&mut archive, "word/document.xml")?;
    let modified_doc = doc_xml.replace("</w:body>", &format!("{drawing_xml}</w:body>"));

    // 5. Repack with all modifications
    let out_file = fs::File::create(output)
        .with_context(|| format!("Failed to create {}", output.display()))?;
    let mut zip_writer = zip::ZipWriter::new(out_file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut archive2 = ZipArchive::new(Cursor::new(&input_bytes))?;
    for i in 0..archive2.len() {
        let mut entry = archive2.by_index(i)?;
        let name = entry.name().to_string();

        zip_writer.start_file(&name, options)?;
        match name.as_str() {
            "word/document.xml" => {
                zip_writer.write_all(modified_doc.as_bytes())?;
            }
            "word/_rels/document.xml.rels" => {
                zip_writer.write_all(modified_rels.as_bytes())?;
            }
            "[Content_Types].xml" => {
                zip_writer.write_all(modified_ct.as_bytes())?;
            }
            _ => {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                zip_writer.write_all(&buf)?;
            }
        }
    }

    // Add the image file
    zip_writer.start_file(&media_path, options)?;
    zip_writer.write_all(&image_bytes)?;

    zip_writer.finish()?;
    eprintln!("Created {}", output.display());
    Ok(())
}

// ── AddHeader ──

fn cmd_add_header(input: &Path, header_text: &str, output: &Path) -> Result<()> {
    let input_bytes = fs::read(input).context("Failed to read input file")?;
    let mut archive = ZipArchive::new(Cursor::new(&input_bytes)).context("Invalid ZIP/DOCX")?;

    let rid = "rIdHeader1";

    // 1. Create header1.xml
    let header_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:p><w:pPr><w:pStyle w:val="Header"/></w:pPr><w:r><w:t>{}</w:t></w:r></w:p></w:hdr>"#,
        escape_xml(header_text)
    );

    // 2. Add relationship in document.xml.rels
    let rels_xml = read_zip_entry(&mut archive, "word/_rels/document.xml.rels")?;
    let new_rel = format!(
        r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>"#
    );
    let modified_rels = rels_xml.replace("</Relationships>", &format!("{new_rel}</Relationships>"));

    // 3. Add headerReference to sectPr in document.xml
    let doc_xml = read_zip_entry(&mut archive, "word/document.xml")?;
    let header_ref = format!(r#"<w:headerReference w:type="default" r:id="{rid}"/>"#);
    let modified_doc = if doc_xml.contains("<w:sectPr") {
        // Insert headerReference as first child of sectPr
        if doc_xml.contains("<w:sectPr>") {
            doc_xml.replace("<w:sectPr>", &format!("<w:sectPr>{header_ref}"))
        } else {
            // sectPr has attributes - insert after the closing >
            let mut result = String::new();
            let mut found = false;
            let needle = "<w:sectPr";
            let mut i = 0;
            while i < doc_xml.len() {
                if !found && doc_xml[i..].starts_with(needle) {
                    // Find the closing > of this tag
                    if let Some(close) = doc_xml[i..].find('>') {
                        let tag_end = i + close + 1;
                        // Check if it's self-closing
                        if doc_xml[i..tag_end].ends_with("/>") {
                            // Convert self-closing to open tag with header ref
                            result.push_str(&doc_xml[i..tag_end - 2]);
                            result.push('>');
                            result.push_str(&header_ref);
                            result.push_str("</w:sectPr>");
                        } else {
                            result.push_str(&doc_xml[i..tag_end]);
                            result.push_str(&header_ref);
                        }
                        i = tag_end;
                        found = true;
                        continue;
                    }
                }
                if i < doc_xml.len() {
                    result.push(doc_xml.as_bytes()[i] as char);
                }
                i += 1;
            }
            result
        }
    } else {
        // No sectPr exists, add one before </w:body>
        doc_xml.replace(
            "</w:body>",
            &format!("<w:sectPr>{header_ref}</w:sectPr></w:body>"),
        )
    };

    // 4. Update [Content_Types].xml
    let ct_xml = read_zip_entry(&mut archive, "[Content_Types].xml")?;
    let ct_override = r#"<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>"#;
    let modified_ct = if ct_xml.contains("header1.xml") {
        ct_xml.clone()
    } else {
        ct_xml.replace("</Types>", &format!("{ct_override}</Types>"))
    };

    // 5. Repack
    let out_file = fs::File::create(output)
        .with_context(|| format!("Failed to create {}", output.display()))?;
    let mut zip_writer = zip::ZipWriter::new(out_file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut archive2 = ZipArchive::new(Cursor::new(&input_bytes))?;
    for i in 0..archive2.len() {
        let mut entry = archive2.by_index(i)?;
        let name = entry.name().to_string();

        zip_writer.start_file(&name, options)?;
        match name.as_str() {
            "word/document.xml" => {
                zip_writer.write_all(modified_doc.as_bytes())?;
            }
            "word/_rels/document.xml.rels" => {
                zip_writer.write_all(modified_rels.as_bytes())?;
            }
            "[Content_Types].xml" => {
                zip_writer.write_all(modified_ct.as_bytes())?;
            }
            _ => {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                zip_writer.write_all(&buf)?;
            }
        }
    }

    // Add header1.xml
    zip_writer.start_file("word/header1.xml", options)?;
    zip_writer.write_all(header_xml.as_bytes())?;

    zip_writer.finish()?;
    eprintln!("Created {}", output.display());
    Ok(())
}

// ── ToPdf ──

fn cmd_to_pdf(input: &Path, output: &Path) -> Result<()> {
    // Verify LibreOffice is available
    which::which("soffice").context(
        "LibreOffice (soffice) not found in PATH. Install LibreOffice to use docx-to-pdf conversion.",
    )?;

    let input_abs = fs::canonicalize(input)
        .with_context(|| format!("Failed to resolve input path: {}", input.display()))?;

    // Use a temp directory for the conversion output
    let tmp_dir = tempfile::tempdir().context("Failed to create temp directory")?;
    let outdir = tmp_dir.path().to_string_lossy().to_string();
    let input_str = input_abs.to_string_lossy().to_string();

    let status = std::process::Command::new("soffice")
        .args([
            "--headless",
            "--convert-to",
            "pdf",
            "--outdir",
            &outdir,
            &input_str,
        ])
        .status()
        .context("Failed to run soffice")?;

    if !status.success() {
        bail!("LibreOffice conversion failed with exit code: {}", status);
    }

    // Find the generated PDF in the temp dir
    let stem = input_abs
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let generated_pdf = tmp_dir.path().join(format!("{stem}.pdf"));

    if !generated_pdf.exists() {
        bail!(
            "Expected PDF not found at {}",
            generated_pdf.display()
        );
    }

    fs::copy(&generated_pdf, output).with_context(|| {
        format!(
            "Failed to copy PDF to {}",
            output.display()
        )
    })?;

    eprintln!("Created {}", output.display());
    Ok(())
}

// ── Repack helper ──

/// Repack a DOCX replacing a single entry with new content.
fn repack_with_modified_entry(
    original_bytes: &[u8],
    target_entry: &str,
    new_content: &[u8],
    output: &Path,
) -> Result<()> {
    let out_file = fs::File::create(output)
        .with_context(|| format!("Failed to create {}", output.display()))?;
    let mut zip_writer = zip::ZipWriter::new(out_file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut archive = ZipArchive::new(Cursor::new(original_bytes))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        zip_writer.start_file(&name, options)?;
        if name == target_entry {
            zip_writer.write_all(new_content)?;
        } else {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            zip_writer.write_all(&buf)?;
        }
    }
    zip_writer.finish()?;
    Ok(())
}

// ── Helpers ──

fn read_zip_entry(archive: &mut ZipArchive<Cursor<&Vec<u8>>>, name: &str) -> Result<String> {
    let mut file = archive
        .by_name(name)
        .with_context(|| format!("Missing {name} in archive"))?;
    let mut buf = String::new();
    file.read_to_string(&mut buf)?;
    Ok(buf)
}

fn local_name(full: &[u8]) -> &[u8] {
    match full.iter().position(|&b| b == b':') {
        Some(pos) => &full[pos + 1..],
        None => full,
    }
}

fn get_attr(e: &BytesStart, name: &[u8]) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        if a.key.as_ref() == name {
            Some(String::from_utf8_lossy(&a.value).to_string())
        } else {
            None
        }
    })
}

fn get_attr_unqualified(e: &BytesStart, local: &[u8]) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        if local_name(a.key.as_ref()) == local {
            Some(String::from_utf8_lossy(&a.value).to_string())
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_heading_level() {
        assert_eq!(parse_heading_level("heading 1"), Some(1));
        assert_eq!(parse_heading_level("Heading 2"), Some(2));
        assert_eq!(parse_heading_level("HEADING 6"), Some(6));
        assert_eq!(parse_heading_level("heading1"), Some(1));

        // Out of bounds
        assert_eq!(parse_heading_level("heading 0"), None);
        assert_eq!(parse_heading_level("heading 7"), None);

        // Invalid
        assert_eq!(parse_heading_level("not a heading"), None);
        assert_eq!(parse_heading_level("heading abc"), None);
        assert_eq!(parse_heading_level("heading"), None);
        assert_eq!(parse_heading_level("heading-1"), None);
    }
}
