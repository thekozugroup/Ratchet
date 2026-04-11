use anyhow::{bail, Context, Result};
use clap::Subcommand;
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::reader::Reader;
use quick_xml::writer::Writer;
use serde::Serialize;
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
