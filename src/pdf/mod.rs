use anyhow::{bail, Context, Result};
use clap::Subcommand;
use lopdf::content::{Content, Operation};
use lopdf::dictionary;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

#[derive(Subcommand)]
pub enum PdfAction {
    /// Merge multiple PDF files into one
    Merge {
        /// Input PDF files
        #[arg(long, required = true, num_args = 2..)]
        inputs: Vec<PathBuf>,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Split a PDF into individual pages
    Split {
        /// Input PDF file
        input: PathBuf,
        /// Output directory
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Rotate pages in a PDF
    Rotate {
        /// Input PDF file
        input: PathBuf,
        /// Comma-separated page numbers (1-indexed). If omitted, all pages are rotated.
        #[arg(long)]
        pages: Option<String>,
        /// Rotation angle (must be multiple of 90)
        #[arg(long)]
        angle: i64,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Extract text from a PDF
    ExtractText {
        /// Input PDF file
        input: PathBuf,
        /// Optional page range (e.g., "1-5")
        #[arg(long)]
        pages: Option<String>,
    },
    /// Show PDF metadata
    Metadata {
        /// Input PDF file
        input: PathBuf,
    },
    /// Add a text watermark to a PDF
    Watermark {
        /// Input PDF file
        input: PathBuf,
        /// Watermark text
        #[arg(long)]
        text: String,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Encrypt a PDF with passwords
    Encrypt {
        /// Input PDF file
        input: PathBuf,
        /// User password
        #[arg(long)]
        user_password: String,
        /// Owner password
        #[arg(long)]
        owner_password: String,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Decrypt a password-protected PDF
    Decrypt {
        /// Input PDF file
        input: PathBuf,
        /// Password
        #[arg(long)]
        password: String,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Create a new PDF from text content
    Create {
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
        /// Document title
        #[arg(long)]
        title: String,
        /// Text content
        #[arg(long)]
        content: String,
    },
    /// Extract embedded images from a PDF (pure Rust)
    ExtractImages {
        /// Input PDF file
        input: PathBuf,
        /// Output directory for extracted images
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Extract tables from PDF using text position heuristics (pure Rust)
    ExtractTables {
        /// Input PDF file
        input: PathBuf,
        /// Output format: csv or json
        #[arg(long, default_value = "csv")]
        format: String,
        /// Optional page range (e.g., "1-3")
        #[arg(long)]
        pages: Option<String>,
    },
    /// Convert PDF pages to images (requires pdftoppm from poppler)
    ToImages {
        /// Input PDF file
        input: PathBuf,
        /// Output directory
        #[arg(short, long)]
        output: PathBuf,
        /// Image format: png or jpg
        #[arg(long, default_value = "png")]
        format: String,
        /// DPI resolution
        #[arg(long, default_value = "150")]
        dpi: u32,
    },
    /// Fill PDF form fields from JSON data (pure Rust)
    FillForm {
        /// Input PDF file
        input: PathBuf,
        /// JSON data as string, e.g. '{"name":"John"}'
        #[arg(long)]
        data: String,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// OCR a scanned PDF to produce a searchable PDF (requires tesseract + pdftoppm)
    Ocr {
        /// Input PDF file
        input: PathBuf,
        /// Output searchable PDF
        #[arg(short, long)]
        output: PathBuf,
    },
}

pub fn run(action: PdfAction) -> Result<()> {
    match action {
        PdfAction::Merge { inputs, output } => merge_pdfs(&inputs, &output),
        PdfAction::Split { input, output } => split_pdf(&input, &output),
        PdfAction::Rotate {
            input,
            pages,
            angle,
            output,
        } => rotate_pdf(&input, pages.as_deref(), angle, &output),
        PdfAction::ExtractText { input, pages } => extract_text(&input, pages.as_deref()),
        PdfAction::Metadata { input } => show_metadata(&input),
        PdfAction::Watermark {
            input,
            text,
            output,
        } => add_watermark(&input, &text, &output),
        PdfAction::Encrypt {
            input,
            user_password,
            owner_password,
            output,
        } => encrypt_pdf(&input, &user_password, &owner_password, &output),
        PdfAction::Decrypt {
            input,
            password,
            output,
        } => decrypt_pdf(&input, &password, &output),
        PdfAction::Create {
            output,
            title,
            content,
        } => create_pdf(&output, &title, &content),
        PdfAction::ExtractImages { input, output } => extract_images(&input, &output),
        PdfAction::ExtractTables {
            input,
            format,
            pages,
        } => extract_tables(&input, &format, pages.as_deref()),
        PdfAction::ToImages {
            input,
            output,
            format,
            dpi,
        } => to_images(&input, &output, &format, dpi),
        PdfAction::FillForm {
            input,
            data,
            output,
        } => fill_form(&input, &data, &output),
        PdfAction::Ocr { input, output } => ocr_pdf(&input, &output),
    }
}

fn merge_pdfs(inputs: &[PathBuf], output: &PathBuf) -> Result<()> {
    if inputs.len() < 2 {
        bail!("At least two input files are required for merging");
    }

    let mut max_id = 1u32;
    let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut document = Document::with_version("1.5");

    for input in inputs {
        let mut doc =
            Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        let pages = doc.get_pages();
        for (_, object_id) in pages {
            if let Ok(object) = doc.get_object(object_id) {
                documents_pages.insert(object_id, object.clone());
            }
        }

        for (object_id, object) in doc.objects {
            match object.type_name() {
                Ok("Catalog") | Ok("Pages") | Ok("Page") => {}
                _ => {
                    documents_objects.insert(object_id, object);
                }
            }
        }
    }

    // Insert all non-page/catalog/pages objects
    for (object_id, object) in documents_objects {
        document.objects.insert(object_id, object);
    }

    // Create a new Pages object
    let pages_id = document.new_object_id();

    // Update page parents and insert pages
    for (object_id, object) in documents_pages.iter() {
        if let Ok(dictionary) = object.as_dict() {
            let mut dictionary = dictionary.clone();
            dictionary.set("Parent", pages_id);
            document
                .objects
                .insert(*object_id, Object::Dictionary(dictionary));
        }
    }

    let kids: Vec<Object> = documents_pages
        .keys()
        .map(|id| Object::Reference(*id))
        .collect();
    let count = kids.len() as u32;

    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => kids,
        "Count" => count,
    };
    document
        .objects
        .insert(pages_id, Object::Dictionary(pages));

    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);

    document.max_id = document.objects.keys().max().map(|(id, _)| *id).unwrap_or(0);
    document.renumber_objects();
    document.compress();

    document
        .save(&output)
        .with_context(|| format!("Failed to save {}", output.display()))?;
    println!("Merged {} files into {}", inputs.len(), output.display());
    Ok(())
}

fn split_pdf(input: &PathBuf, output_dir: &PathBuf) -> Result<()> {
    let doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    std::fs::create_dir_all(output_dir)
        .with_context(|| format!("Failed to create directory {}", output_dir.display()))?;

    let pages = doc.get_pages();
    let total_pages = pages.len();

    for (page_num, page_id) in &pages {
        let mut new_doc = Document::with_version("1.5");

        // Collect all objects referenced by this page
        let mut objects_to_copy: Vec<ObjectId> = vec![*page_id];

        // Get content object IDs
        let content_ids = doc.get_page_contents(*page_id);
        objects_to_copy.extend(&content_ids);

        // Copy the page object
        if let Ok(page_obj) = doc.get_object(*page_id) {
            let page_obj = page_obj.clone();
            // Copy all referenced objects recursively
            copy_object_recursive(&doc, &mut new_doc, &page_obj);

            let new_page_id = new_doc.add_object(page_obj);
            let pages_id = new_doc.new_object_id();

            // Update parent reference
            if let Ok(Object::Dictionary(ref mut dict)) = new_doc.get_object_mut(new_page_id) {
                dict.set("Parent", pages_id);
            }

            let pages_dict = dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(new_page_id)],
                "Count" => 1,
            };
            new_doc
                .objects
                .insert(pages_id, Object::Dictionary(pages_dict));

            let catalog_id = new_doc.add_object(dictionary! {
                "Type" => "Catalog",
                "Pages" => pages_id,
            });
            new_doc.trailer.set("Root", catalog_id);

            let output_file = output_dir.join(format!("page_{}.pdf", page_num));
            new_doc
                .save(&output_file)
                .with_context(|| format!("Failed to save {}", output_file.display()))?;
        }
    }

    println!(
        "Split {} into {} pages in {}",
        input.display(),
        total_pages,
        output_dir.display()
    );
    Ok(())
}

/// Recursively copy all objects referenced by the given object from src to dest.
fn copy_object_recursive(src: &Document, dest: &mut Document, object: &Object) {
    match object {
        Object::Reference(id) => {
            if !dest.objects.contains_key(id) {
                if let Ok(obj) = src.get_object(*id) {
                    let obj = obj.clone();
                    dest.objects.insert(*id, obj.clone());
                    copy_object_recursive(src, dest, &obj);
                }
            }
        }
        Object::Array(arr) => {
            for item in arr {
                copy_object_recursive(src, dest, item);
            }
        }
        Object::Dictionary(dict) => {
            for (_, value) in dict.iter() {
                copy_object_recursive(src, dest, value);
            }
        }
        Object::Stream(stream) => {
            for (_, value) in stream.dict.iter() {
                copy_object_recursive(src, dest, value);
            }
        }
        _ => {}
    }
}

fn rotate_pdf(input: &PathBuf, pages_str: Option<&str>, angle: i64, output: &PathBuf) -> Result<()> {
    if angle % 90 != 0 {
        bail!("Angle must be a multiple of 90");
    }

    let mut doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    let all_pages = doc.get_pages();

    let target_pages: Vec<u32> = match pages_str {
        Some(s) => s
            .split(',')
            .map(|s| {
                s.trim()
                    .parse::<u32>()
                    .with_context(|| format!("Invalid page number: {}", s.trim()))
            })
            .collect::<Result<Vec<_>>>()?,
        None => {
            let mut pages: Vec<u32> = all_pages.keys().copied().collect();
            pages.sort();
            pages
        }
    };

    for page_num in &target_pages {
        if let Some(&page_id) = all_pages.get(page_num) {
            let page_dict = doc
                .get_object_mut(page_id)
                .and_then(|obj| obj.as_dict_mut())
                .map_err(|e| anyhow::anyhow!("Failed to get page {}: {:?}", page_num, e))?;

            let current_rotation = page_dict
                .get(b"Rotate")
                .and_then(|obj| obj.as_i64())
                .unwrap_or(0);

            page_dict.set("Rotate", (current_rotation + angle) % 360);
        } else {
            bail!("Page {} not found in document", page_num);
        }
    }

    doc.save(&output)
        .with_context(|| format!("Failed to save {}", output.display()))?;
    println!(
        "Rotated pages {:?} by {} degrees -> {}",
        target_pages,
        angle,
        output.display()
    );
    Ok(())
}

fn parse_page_range(range_str: &str, max_page: u32) -> Result<Vec<u32>> {
    let mut pages = Vec::new();
    for part in range_str.split(',') {
        let part = part.trim();
        if part.contains('-') {
            let bounds: Vec<&str> = part.split('-').collect();
            if bounds.len() != 2 {
                bail!("Invalid range: {}", part);
            }
            let start: u32 = bounds[0]
                .parse()
                .with_context(|| format!("Invalid page number: {}", bounds[0]))?;
            let end: u32 = bounds[1]
                .parse()
                .with_context(|| format!("Invalid page number: {}", bounds[1]))?;
            if start < 1 || end > max_page || start > end {
                bail!("Invalid range {}-{} (document has {} pages)", start, end, max_page);
            }
            for p in start..=end {
                pages.push(p);
            }
        } else {
            let p: u32 = part
                .parse()
                .with_context(|| format!("Invalid page number: {}", part))?;
            if p < 1 || p > max_page {
                bail!("Page {} out of range (document has {} pages)", p, max_page);
            }
            pages.push(p);
        }
    }
    Ok(pages)
}

fn extract_text(input: &PathBuf, pages: Option<&str>) -> Result<()> {
    let doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    let all_pages = doc.get_pages();
    let max_page = all_pages.keys().max().copied().unwrap_or(0);

    let page_numbers: Vec<u32> = match pages {
        Some(range) => parse_page_range(range, max_page)?,
        None => (1..=max_page).collect(),
    };

    let text = doc
        .extract_text(&page_numbers)
        .map_err(|e| anyhow::anyhow!("Failed to extract text: {:?}", e))?;

    println!("{}", text);
    Ok(())
}

fn show_metadata(input: &PathBuf) -> Result<()> {
    let doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    println!("File: {}", input.display());
    println!("PDF Version: {}", doc.version);
    println!("Pages: {}", doc.get_pages().len());
    println!("Encrypted: {}", doc.is_encrypted());

    // Try to read the Info dictionary from trailer
    if let Ok(Object::Reference(info_ref)) = doc.trailer.get(b"Info") {
        if let Ok(info_obj) = doc.get_object(*info_ref) {
            if let Ok(info_dict) = info_obj.as_dict() {
                let fields = [
                    ("Title", b"Title" as &[u8]),
                    ("Author", b"Author"),
                    ("Subject", b"Subject"),
                    ("Creator", b"Creator"),
                    ("Producer", b"Producer"),
                    ("CreationDate", b"CreationDate"),
                    ("ModDate", b"ModDate"),
                ];
                for (label, key) in &fields {
                    if let Ok(val) = info_dict.get(*key) {
                        let text = match val {
                            Object::String(bytes, _) => {
                                String::from_utf8_lossy(bytes).into_owned()
                            }
                            _ => format!("{:?}", val),
                        };
                        println!("{}: {}", label, text);
                    }
                }
            }
        }
    }

    Ok(())
}

fn add_watermark(input: &PathBuf, text: &str, output: &PathBuf) -> Result<()> {
    let mut doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    let pages: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();

    // Add a Helvetica font for the watermark
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });

    for (_page_num, page_id) in &pages {
        // Add font to page resources
        let font_name = b"F_WM".to_vec();

        // Get or create resources dictionary for the page
        if let Ok(page_obj) = doc.get_object_mut(*page_id) {
            if let Ok(page_dict) = page_obj.as_dict_mut() {
                // Try to get existing Resources or create new ones
                let has_resources = page_dict.get(b"Resources").is_ok();
                if !has_resources {
                    page_dict.set(
                        "Resources",
                        Object::Dictionary(Dictionary::new()),
                    );
                }
            }
        }

        // Build watermark content stream operations
        // Use gray color, large font, rotated 45 degrees
        let watermark_ops = Content {
            operations: vec![
                Operation::new("q", vec![]),
                // Set transparency
                Operation::new("gs", vec!["GS_WM".into()]),
                // Set gray fill color
                Operation::new("rg", vec![0.75.into(), 0.75.into(), 0.75.into()]),
                // Begin text
                Operation::new("BT", vec![]),
                // Set font
                Operation::new("Tf", vec![Object::Name(font_name.clone()), 60.into()]),
                // Set text matrix: rotate 45 degrees and position at center
                // cos(45)=0.707, sin(45)=0.707
                Operation::new(
                    "Tm",
                    vec![
                        Object::Real(0.707),
                        Object::Real(0.707),
                        Object::Real(-0.707),
                        Object::Real(0.707),
                        200.into(),
                        100.into(),
                    ],
                ),
                // Render text
                Operation::new("Tj", vec![Object::string_literal(text)]),
                // End text
                Operation::new("ET", vec![]),
                Operation::new("Q", vec![]),
            ],
        };

        let watermark_content = watermark_ops
            .encode()
            .map_err(|e| anyhow::anyhow!("Failed to encode watermark: {:?}", e))?;

        // Add the ExtGState for transparency
        let gs_dict = dictionary! {
            "Type" => "ExtGState",
            "CA" => Object::Real(0.3),
            "ca" => Object::Real(0.3),
        };
        let gs_id = doc.add_object(gs_dict);

        // Add watermark content stream
        let watermark_stream_id = doc.add_object(Stream::new(
            dictionary! {},
            watermark_content,
        ));

        // Now update the page to reference the watermark
        if let Ok(page_obj) = doc.get_object_mut(*page_id) {
            if let Ok(page_dict) = page_obj.as_dict_mut() {
                // Add font and ExtGState to resources
                let resources = page_dict
                    .get_mut(b"Resources")
                    .ok()
                    .and_then(|r| r.as_dict_mut().ok());

                if let Some(res) = resources {
                    // Add font dict
                    let font_dict = if let Ok(existing) = res.get(b"Font") {
                        if let Ok(d) = existing.as_dict() {
                            let mut d = d.clone();
                            d.set(font_name.clone(), Object::Reference(font_id));
                            d
                        } else {
                            let mut d = Dictionary::new();
                            d.set(font_name.clone(), Object::Reference(font_id));
                            d
                        }
                    } else {
                        let mut d = Dictionary::new();
                        d.set(font_name.clone(), Object::Reference(font_id));
                        d
                    };
                    res.set("Font", Object::Dictionary(font_dict));

                    // Add ExtGState dict
                    let gs_state_dict = if let Ok(existing) = res.get(b"ExtGState") {
                        if let Ok(d) = existing.as_dict() {
                            let mut d = d.clone();
                            d.set("GS_WM", Object::Reference(gs_id));
                            d
                        } else {
                            let mut d = Dictionary::new();
                            d.set("GS_WM", Object::Reference(gs_id));
                            d
                        }
                    } else {
                        let mut d = Dictionary::new();
                        d.set("GS_WM", Object::Reference(gs_id));
                        d
                    };
                    res.set("ExtGState", Object::Dictionary(gs_state_dict));
                }

                // Append watermark content stream to page Contents
                let existing_contents = page_dict.get(b"Contents").ok().cloned();
                match existing_contents {
                    Some(Object::Reference(content_ref)) => {
                        page_dict.set(
                            "Contents",
                            Object::Array(vec![
                                Object::Reference(content_ref),
                                Object::Reference(watermark_stream_id),
                            ]),
                        );
                    }
                    Some(Object::Array(mut arr)) => {
                        arr.push(Object::Reference(watermark_stream_id));
                        page_dict.set("Contents", Object::Array(arr));
                    }
                    _ => {
                        page_dict.set("Contents", Object::Reference(watermark_stream_id));
                    }
                }
            }
        }
    }

    doc.save(&output)
        .with_context(|| format!("Failed to save {}", output.display()))?;
    println!(
        "Added watermark \"{}\" to {} pages -> {}",
        text,
        pages.len(),
        output.display()
    );
    Ok(())
}

/// Minimal RC4 implementation for PDF encryption (Standard Security Handler Rev 2).
struct Rc4 {
    state: [u8; 256],
}

impl Rc4 {
    fn new(key: &[u8]) -> Self {
        let mut state = [0u8; 256];
        for i in 0..256 {
            state[i] = i as u8;
        }
        let mut j: u8 = 0;
        for i in 0..256 {
            j = j
                .wrapping_add(state[i])
                .wrapping_add(key[i % key.len()]);
            state.swap(i, j as usize);
        }
        Self { state }
    }

    fn process(&mut self, data: &[u8]) -> Vec<u8> {
        let mut i: u8 = 0;
        let mut j: u8 = 0;
        data.iter()
            .map(|&byte| {
                i = i.wrapping_add(1);
                j = j.wrapping_add(self.state[i as usize]);
                self.state.swap(i as usize, j as usize);
                let k = self.state
                    [(self.state[i as usize].wrapping_add(self.state[j as usize])) as usize];
                byte ^ k
            })
            .collect()
    }
}

/// PDF padding bytes (Table 3.1 in PDF spec).
const PAD_BYTES: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01,
    0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53,
    0x69, 0x7A,
];

/// Pad or truncate a password to exactly 32 bytes using PDF padding.
fn pad_password(password: &[u8]) -> [u8; 32] {
    let mut padded = [0u8; 32];
    let len = password.len().min(32);
    padded[..len].copy_from_slice(&password[..len]);
    if len < 32 {
        padded[len..].copy_from_slice(&PAD_BYTES[..32 - len]);
    }
    padded
}

/// Compute the O (owner password) value per PDF spec Algorithm 3.3 (Rev 2).
fn compute_o_value(owner_password: &[u8], user_password: &[u8]) -> Vec<u8> {
    let padded_owner = pad_password(owner_password);
    let hash = md5::compute(&padded_owner);
    let key = &hash[..5]; // 40-bit key for Rev 2
    let padded_user = pad_password(user_password);
    let mut rc4 = Rc4::new(key);
    rc4.process(&padded_user)
}

/// Compute the encryption key per PDF spec Algorithm 3.2.
fn compute_encryption_key(
    user_password: &[u8],
    o_value: &[u8],
    permissions: i32,
    file_id: &[u8],
) -> Vec<u8> {
    let padded = pad_password(user_password);
    let mut digest_input = Vec::new();
    digest_input.extend_from_slice(&padded);
    digest_input.extend_from_slice(o_value);
    digest_input.extend_from_slice(&permissions.to_le_bytes());
    digest_input.extend_from_slice(file_id);
    let hash = md5::compute(&digest_input);
    hash[..5].to_vec() // 40-bit key for Rev 2
}

/// Compute the U (user password) value per PDF spec Algorithm 3.4 (Rev 2).
fn compute_u_value(encryption_key: &[u8]) -> Vec<u8> {
    let mut rc4 = Rc4::new(encryption_key);
    rc4.process(&PAD_BYTES)
}

/// Encrypt a single object's string/stream data using RC4.
fn encrypt_object_data(key: &[u8], obj_id: (u32, u16), data: &[u8]) -> Vec<u8> {
    // Per PDF spec Algorithm 3.1: extend key with object number and generation
    let mut extended_key = key.to_vec();
    extended_key.extend_from_slice(&obj_id.0.to_le_bytes()[..3]);
    extended_key.extend_from_slice(&obj_id.1.to_le_bytes()[..2]);
    let hash = md5::compute(&extended_key);
    let key_len = (key.len() + 5).min(16);
    let mut rc4 = Rc4::new(&hash[..key_len]);
    rc4.process(data)
}

/// Recursively encrypt all strings and streams in an object.
fn encrypt_object_in_place(
    doc: &mut Document,
    key: &[u8],
    obj_id: ObjectId,
) {
    if let Ok(obj) = doc.get_object(obj_id) {
        let obj = obj.clone();
        let encrypted = encrypt_object_recursive(key, obj_id, &obj);
        doc.objects.insert(obj_id, encrypted);
    }
}

fn encrypt_object_recursive(key: &[u8], obj_id: ObjectId, obj: &Object) -> Object {
    match obj {
        Object::String(bytes, format) => {
            let encrypted = encrypt_object_data(key, obj_id, bytes);
            Object::String(encrypted, *format)
        }
        Object::Stream(stream) => {
            let encrypted_content = encrypt_object_data(key, obj_id, &stream.content);
            let mut new_stream = stream.clone();
            new_stream.content = encrypted_content;
            // Also encrypt strings in the stream dictionary
            let mut new_dict = Dictionary::new();
            for (k, v) in stream.dict.iter() {
                new_dict.set(k.clone(), encrypt_object_recursive(key, obj_id, v));
            }
            new_stream.dict = new_dict;
            Object::Stream(new_stream)
        }
        Object::Array(arr) => {
            let encrypted: Vec<Object> = arr
                .iter()
                .map(|item| encrypt_object_recursive(key, obj_id, item))
                .collect();
            Object::Array(encrypted)
        }
        Object::Dictionary(dict) => {
            let mut new_dict = Dictionary::new();
            for (k, v) in dict.iter() {
                new_dict.set(k.clone(), encrypt_object_recursive(key, obj_id, v));
            }
            Object::Dictionary(new_dict)
        }
        other => other.clone(),
    }
}

fn encrypt_pdf(
    input: &PathBuf,
    user_password: &str,
    owner_password: &str,
    output: &PathBuf,
) -> Result<()> {
    let mut doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    if doc.is_encrypted() {
        bail!("Document is already encrypted");
    }

    // Generate a file ID if not present
    let file_id: Vec<u8> = {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let seed = format!("{}_{}", input.display(), now.as_nanos());
        md5::compute(seed.as_bytes()).to_vec()
    };

    // Permissions: allow everything except extraction (-3904 = 0xFFFF0CC0 typical)
    let permissions: i32 = -3904;

    // Compute O value
    let o_value = compute_o_value(owner_password.as_bytes(), user_password.as_bytes());

    // Compute encryption key
    let encryption_key =
        compute_encryption_key(user_password.as_bytes(), &o_value, permissions, &file_id);

    // Compute U value
    let u_value = compute_u_value(&encryption_key);

    // Encrypt all objects (except the Encrypt dict itself which we add after)
    let obj_ids: Vec<ObjectId> = doc.objects.keys().cloned().collect();
    for obj_id in obj_ids {
        encrypt_object_in_place(&mut doc, &encryption_key, obj_id);
    }

    // Create the Encrypt dictionary
    let encrypt_dict = dictionary! {
        "Filter" => "Standard",
        "V" => 1,
        "R" => 2,
        "O" => Object::String(o_value, lopdf::StringFormat::Literal),
        "U" => Object::String(u_value, lopdf::StringFormat::Literal),
        "P" => permissions,
        "Length" => 40,
    };
    let encrypt_id = doc.add_object(encrypt_dict);

    // Set the Encrypt reference in the trailer
    doc.trailer.set("Encrypt", Object::Reference(encrypt_id));

    // Set file ID in trailer
    doc.trailer.set(
        "ID",
        Object::Array(vec![
            Object::String(file_id.clone(), lopdf::StringFormat::Literal),
            Object::String(file_id, lopdf::StringFormat::Literal),
        ]),
    );

    doc.save(&output)
        .with_context(|| format!("Failed to save {}", output.display()))?;
    println!("Encrypted PDF saved to {}", output.display());
    Ok(())
}

fn decrypt_pdf(input: &PathBuf, password: &str, output: &PathBuf) -> Result<()> {
    let mut doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    if !doc.is_encrypted() {
        bail!("Document is not encrypted");
    }

    doc.decrypt(password)
        .map_err(|e| anyhow::anyhow!("Decryption failed: {:?}", e))?;

    doc.save(&output)
        .with_context(|| format!("Failed to save {}", output.display()))?;
    println!("Decrypted PDF saved to {}", output.display());
    Ok(())
}

fn create_pdf(output: &PathBuf, title: &str, content: &str) -> Result<()> {
    use printpdf::*;
    use std::fs::File;
    use std::io::BufWriter;

    let (doc, page1, layer1) = PdfDocument::new(title, Mm(210.0), Mm(297.0), "Layer 1");

    let current_layer = doc.get_page(page1).get_layer(layer1);

    let font = doc
        .add_builtin_font(BuiltinFont::Helvetica)
        .map_err(|e| anyhow::anyhow!("Failed to add font: {:?}", e))?;

    // Split content into lines and render them
    let font_size = 12.0;
    let line_height = 16.0;
    let margin_left = 20.0;
    let mut y_pos = 277.0; // Start near top of A4 page (297 - 20mm margin)

    for line in content.lines() {
        if y_pos < 20.0 {
            // Would need a new page for proper pagination
            break;
        }
        current_layer.use_text(line, font_size, Mm(margin_left), Mm(y_pos), &font);
        y_pos -= line_height;
    }

    let file = File::create(output)
        .with_context(|| format!("Failed to create {}", output.display()))?;
    doc.save(&mut BufWriter::new(file))
        .map_err(|e| anyhow::anyhow!("Failed to save PDF: {:?}", e))?;
    println!("Created PDF: {}", output.display());
    Ok(())
}

// ---------------------------------------------------------------------------
// ExtractImages — pure Rust via lopdf
// ---------------------------------------------------------------------------

fn extract_images(input: &PathBuf, output_dir: &PathBuf) -> Result<()> {
    let doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    std::fs::create_dir_all(output_dir)
        .with_context(|| format!("Failed to create directory {}", output_dir.display()))?;

    let mut count = 0u32;

    for (id, object) in &doc.objects {
        if let Object::Stream(ref stream) = *object {
            let dict = &stream.dict;
            // Check if this stream is an image XObject
            let is_image = dict
                .get(b"Subtype")
                .ok()
                .and_then(|v| v.as_name().ok())
                .map(|n| n == b"Image")
                .unwrap_or(false);

            if !is_image {
                continue;
            }

            // Get the filter to determine image format
            let filter = dict
                .get(b"Filter")
                .ok()
                .and_then(|v| match v {
                    Object::Name(n) => Some(n.clone()),
                    Object::Array(arr) => {
                        arr.last().and_then(|o| {
                            if let Object::Name(n) = o {
                                Some(n.clone())
                            } else {
                                None
                            }
                        })
                    }
                    _ => None,
                })
                .unwrap_or_default();

            let filter_name = String::from_utf8_lossy(&filter).to_string();

            // Try to get decompressed content
            let mut data = stream.content.clone();
            // lopdf streams may need decompression; try decompress via the document
            if let Ok(decompressed) = stream.decompressed_content() {
                data = decompressed;
            }

            count += 1;

            match filter_name.as_str() {
                "DCTDecode" => {
                    // Raw JPEG data — save directly
                    let path = output_dir.join(format!("image_{}_{}.jpg", id.0, count));
                    std::fs::write(&path, &data)
                        .with_context(|| format!("Failed to write {}", path.display()))?;
                }
                "FlateDecode" | "" => {
                    // Attempt to reconstruct a PNG from raw pixel data
                    let width = dict
                        .get(b"Width")
                        .ok()
                        .and_then(|v| v.as_i64().ok())
                        .unwrap_or(0) as u32;
                    let height = dict
                        .get(b"Height")
                        .ok()
                        .and_then(|v| v.as_i64().ok())
                        .unwrap_or(0) as u32;
                    let bpc = dict
                        .get(b"BitsPerComponent")
                        .ok()
                        .and_then(|v| v.as_i64().ok())
                        .unwrap_or(8) as u32;

                    let color_space = dict
                        .get(b"ColorSpace")
                        .ok()
                        .and_then(|v| v.as_name().ok())
                        .map(|n| String::from_utf8_lossy(n).to_string())
                        .unwrap_or_default();

                    let channels: u32 = if color_space.contains("RGB") {
                        3
                    } else if color_space.contains("CMYK") {
                        4
                    } else {
                        // DeviceGray or unknown — try to infer
                        1
                    };

                    if width > 0 && height > 0 && bpc == 8 {
                        let path = output_dir.join(format!("image_{}_{}.png", id.0, count));
                        let expected_len = (width * height * channels) as usize;

                        if data.len() >= expected_len {
                            let color_type = match channels {
                                3 => image::ColorType::Rgb8,
                                4 => image::ColorType::Rgba8,
                                _ => image::ColorType::L8,
                            };
                            if let Err(e) =
                                image::save_buffer(&path, &data[..expected_len], width, height, color_type)
                            {
                                eprintln!(
                                    "Warning: could not save image {}_{} as PNG: {}",
                                    id.0, count, e
                                );
                                // Fallback: save raw bytes
                                let raw_path =
                                    output_dir.join(format!("image_{}_{}.raw", id.0, count));
                                std::fs::write(&raw_path, &data)?;
                            }
                        } else {
                            // Size mismatch — save raw
                            let raw_path =
                                output_dir.join(format!("image_{}_{}.raw", id.0, count));
                            std::fs::write(&raw_path, &data)?;
                        }
                    } else {
                        // Cannot interpret pixel data — save raw
                        let raw_path = output_dir.join(format!("image_{}_{}.raw", id.0, count));
                        std::fs::write(&raw_path, &data)?;
                    }
                }
                "JPXDecode" => {
                    let path = output_dir.join(format!("image_{}_{}.jp2", id.0, count));
                    std::fs::write(&path, &data)?;
                }
                "CCITTFaxDecode" => {
                    let path = output_dir.join(format!("image_{}_{}.tiff", id.0, count));
                    std::fs::write(&path, &data)?;
                }
                _ => {
                    let path = output_dir.join(format!("image_{}_{}.raw", id.0, count));
                    std::fs::write(&path, &data)?;
                }
            }
        }
    }

    println!(
        "Extracted {} images from {} -> {}",
        count,
        input.display(),
        output_dir.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// ExtractTables — pure Rust heuristic table extraction
// ---------------------------------------------------------------------------

/// A text fragment with its (x, y) position on the page.
#[derive(Debug, Clone)]
struct TextFragment {
    x: f64,
    y: f64,
    text: String,
}

fn extract_tables(input: &PathBuf, format: &str, pages: Option<&str>) -> Result<()> {
    if format != "csv" && format != "json" {
        bail!("Format must be 'csv' or 'json'");
    }

    let doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    let all_pages = doc.get_pages();
    let max_page = all_pages.keys().max().copied().unwrap_or(0);

    let page_numbers: Vec<u32> = match pages {
        Some(range) => parse_page_range(range, max_page)?,
        None => (1..=max_page).collect(),
    };

    for page_num in &page_numbers {
        let page_id = match all_pages.get(page_num) {
            Some(id) => *id,
            None => continue,
        };

        let fragments = extract_text_fragments(&doc, page_id)?;
        if fragments.is_empty() {
            continue;
        }

        let rows = group_into_rows(&fragments, 3.0);
        let columns = detect_column_boundaries(&rows);
        let table = build_table(&rows, &columns);

        if table.is_empty() {
            continue;
        }

        println!("--- Page {} ---", page_num);
        match format {
            "csv" => {
                for row in &table {
                    let escaped: Vec<String> = row
                        .iter()
                        .map(|cell| {
                            if cell.contains(',') || cell.contains('"') || cell.contains('\n') {
                                format!("\"{}\"", cell.replace('"', "\"\""))
                            } else {
                                cell.clone()
                            }
                        })
                        .collect();
                    println!("{}", escaped.join(","));
                }
            }
            "json" => {
                let json = serde_json::to_string_pretty(&table)
                    .with_context(|| "Failed to serialize table to JSON")?;
                println!("{}", json);
            }
            _ => unreachable!(),
        }
    }

    eprintln!(
        "Note: Table extraction is heuristic and works best on simple grid-based tables."
    );
    Ok(())
}

/// Parse content stream operators to extract positioned text fragments.
fn extract_text_fragments(doc: &Document, page_id: ObjectId) -> Result<Vec<TextFragment>> {
    let content_ids = doc.get_page_contents(page_id);
    let mut fragments: Vec<TextFragment> = Vec::new();

    let mut cur_x: f64 = 0.0;
    let mut cur_y: f64 = 0.0;

    for content_id in &content_ids {
        let data = match doc.get_object(*content_id) {
            Ok(Object::Stream(ref stream)) => {
                stream.decompressed_content().unwrap_or_else(|_| stream.content.clone())
            }
            _ => continue,
        };

        let content = Content::decode(&data);
        let operations = match content {
            Ok(c) => c.operations,
            Err(_) => continue,
        };

        for op in &operations {
            match op.operator.as_str() {
                "Td" | "TD" => {
                    // Translate text position
                    if op.operands.len() >= 2 {
                        if let (Some(tx), Some(ty)) = (
                            operand_as_f64(&op.operands[0]),
                            operand_as_f64(&op.operands[1]),
                        ) {
                            cur_x += tx;
                            cur_y += ty;
                        }
                    }
                }
                "Tm" => {
                    // Set text matrix — positions are in operands [4] and [5]
                    if op.operands.len() >= 6 {
                        if let (Some(tx), Some(ty)) = (
                            operand_as_f64(&op.operands[4]),
                            operand_as_f64(&op.operands[5]),
                        ) {
                            cur_x = tx;
                            cur_y = ty;
                        }
                    }
                }
                "BT" => {
                    cur_x = 0.0;
                    cur_y = 0.0;
                }
                "Tj" => {
                    if let Some(text) = extract_string_operand(&op.operands) {
                        if !text.trim().is_empty() {
                            fragments.push(TextFragment {
                                x: cur_x,
                                y: cur_y,
                                text,
                            });
                        }
                    }
                }
                "TJ" => {
                    // Array of strings and numbers
                    if let Some(Object::Array(arr)) = op.operands.first() {
                        let mut combined = String::new();
                        for item in arr {
                            match item {
                                Object::String(bytes, _) => {
                                    combined.push_str(&String::from_utf8_lossy(bytes));
                                }
                                _ => {}
                            }
                        }
                        if !combined.trim().is_empty() {
                            fragments.push(TextFragment {
                                x: cur_x,
                                y: cur_y,
                                text: combined,
                            });
                        }
                    }
                }
                "T*" => {
                    // Move to start of next line (use default leading)
                    cur_y -= 12.0; // approximate
                }
                _ => {}
            }
        }
    }

    Ok(fragments)
}

fn operand_as_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}

fn extract_string_operand(operands: &[Object]) -> Option<String> {
    operands.first().and_then(|obj| match obj {
        Object::String(bytes, _) => Some(String::from_utf8_lossy(bytes).to_string()),
        _ => None,
    })
}

/// Group text fragments into rows by y-coordinate proximity.
fn group_into_rows(fragments: &[TextFragment], tolerance: f64) -> Vec<Vec<&TextFragment>> {
    if fragments.is_empty() {
        return Vec::new();
    }

    let mut sorted: Vec<&TextFragment> = fragments.iter().collect();
    sorted.sort_by(|a, b| b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal));

    let mut rows: Vec<Vec<&TextFragment>> = Vec::new();
    let mut current_row: Vec<&TextFragment> = vec![sorted[0]];
    let mut current_y = sorted[0].y;

    for frag in sorted.iter().skip(1) {
        if (current_y - frag.y).abs() <= tolerance {
            current_row.push(frag);
        } else {
            current_row.sort_by(|a, b| {
                a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal)
            });
            rows.push(current_row);
            current_row = vec![frag];
            current_y = frag.y;
        }
    }
    if !current_row.is_empty() {
        current_row
            .sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        rows.push(current_row);
    }

    rows
}

/// Detect column boundaries from x-position clusters across all rows.
fn detect_column_boundaries(rows: &[Vec<&TextFragment>]) -> Vec<f64> {
    let mut all_x: Vec<f64> = Vec::new();
    for row in rows {
        for frag in row {
            all_x.push(frag.x);
        }
    }
    all_x.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    all_x.dedup_by(|a, b| (*a - *b).abs() < 5.0);
    all_x
}

/// Assign each fragment to the nearest column and build a 2D table.
fn build_table(rows: &[Vec<&TextFragment>], columns: &[f64]) -> Vec<Vec<String>> {
    if columns.is_empty() {
        return Vec::new();
    }

    rows.iter()
        .map(|row| {
            let mut cells = vec![String::new(); columns.len()];
            for frag in row {
                // Find nearest column
                let col_idx = columns
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        (frag.x - *a)
                            .abs()
                            .partial_cmp(&(frag.x - *b).abs())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                if !cells[col_idx].is_empty() {
                    cells[col_idx].push(' ');
                }
                cells[col_idx].push_str(frag.text.trim());
            }
            cells
        })
        .collect()
}

// ---------------------------------------------------------------------------
// ToImages — shells out to pdftoppm
// ---------------------------------------------------------------------------

fn to_images(input: &PathBuf, output_dir: &PathBuf, format: &str, dpi: u32) -> Result<()> {
    if which::which("pdftoppm").is_err() {
        bail!("pdftoppm not found. Install poppler: brew install poppler");
    }

    std::fs::create_dir_all(output_dir)
        .with_context(|| format!("Failed to create directory {}", output_dir.display()))?;

    let format_flag = match format {
        "jpg" | "jpeg" => "-jpeg",
        _ => "-png",
    };

    let output_prefix = output_dir.join("page");

    let status = Command::new("pdftoppm")
        .arg(format_flag)
        .arg("-r")
        .arg(dpi.to_string())
        .arg(input.as_os_str())
        .arg(output_prefix.as_os_str())
        .status()
        .with_context(|| "Failed to execute pdftoppm")?;

    if !status.success() {
        bail!("pdftoppm exited with status {}", status);
    }

    println!(
        "Converted {} to images ({}dpi, {}) -> {}",
        input.display(),
        dpi,
        format,
        output_dir.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// FillForm — pure Rust via lopdf
// ---------------------------------------------------------------------------

fn fill_form(input: &PathBuf, data: &str, output: &PathBuf) -> Result<()> {
    let values: serde_json::Map<String, serde_json::Value> = serde_json::from_str(data)
        .with_context(|| "Invalid JSON data. Expected object like {\"field\":\"value\"}")?;

    let mut doc =
        Document::load(input).with_context(|| format!("Failed to load {}", input.display()))?;

    // Find the AcroForm in the document catalog
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|r| r.as_reference().ok())
        .ok_or_else(|| anyhow::anyhow!("No document catalog found"))?;

    // Get AcroForm field references
    let field_ids: Vec<ObjectId> = {
        let catalog = doc
            .get_object(catalog_id)?
            .as_dict()
            .map_err(|e| anyhow::anyhow!("Catalog is not a dictionary: {:?}", e))?
            .clone();

        let acroform = catalog
            .get(b"AcroForm")
            .map_err(|_| anyhow::anyhow!("No AcroForm found in document — PDF has no form fields"))?;

        let acroform_dict = match acroform {
            Object::Reference(r) => doc
                .get_object(*r)?
                .as_dict()
                .map_err(|e| anyhow::anyhow!("AcroForm is not a dictionary: {:?}", e))?
                .clone(),
            Object::Dictionary(d) => d.clone(),
            _ => bail!("Unexpected AcroForm type"),
        };

        let fields = acroform_dict
            .get(b"Fields")
            .map_err(|_| anyhow::anyhow!("AcroForm has no Fields array"))?;

        match fields {
            Object::Array(arr) => arr
                .iter()
                .filter_map(|o| o.as_reference().ok())
                .collect(),
            _ => bail!("Fields is not an array"),
        }
    };

    let mut filled_count = 0u32;

    for field_id in &field_ids {
        let field_name = {
            let obj = doc.get_object(*field_id)?;
            let dict = obj
                .as_dict()
                .map_err(|e| anyhow::anyhow!("Field is not a dict: {:?}", e))?;
            dict.get(b"T")
                .ok()
                .and_then(|v| match v {
                    Object::String(bytes, _) => {
                        Some(String::from_utf8_lossy(bytes).to_string())
                    }
                    _ => None,
                })
                .unwrap_or_default()
        };

        if let Some(json_val) = values.get(&field_name) {
            let value_str = match json_val {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };

            if let Ok(obj) = doc.get_object_mut(*field_id) {
                if let Ok(dict) = obj.as_dict_mut() {
                    dict.set(
                        "V",
                        Object::String(
                            value_str.as_bytes().to_vec(),
                            lopdf::StringFormat::Literal,
                        ),
                    );
                    filled_count += 1;
                }
            }
        }
    }

    // Set NeedAppearances on the AcroForm so readers regenerate visual appearances
    {
        let catalog = doc
            .get_object(catalog_id)?
            .as_dict()
            .map_err(|e| anyhow::anyhow!("Catalog error: {:?}", e))?
            .clone();

        let acroform_ref = catalog.get(b"AcroForm").ok().and_then(|v| v.as_reference().ok());

        if let Some(af_id) = acroform_ref {
            if let Ok(obj) = doc.get_object_mut(af_id) {
                if let Ok(dict) = obj.as_dict_mut() {
                    dict.set("NeedAppearances", Object::Boolean(true));
                }
            }
        } else {
            // AcroForm is inline in catalog — update catalog directly
            if let Ok(obj) = doc.get_object_mut(catalog_id) {
                if let Ok(cat_dict) = obj.as_dict_mut() {
                    if let Ok(Object::Dictionary(ref mut af_dict)) = cat_dict.get_mut(b"AcroForm") {
                        af_dict.set("NeedAppearances", Object::Boolean(true));
                    }
                }
            }
        }
    }

    doc.save(&output)
        .with_context(|| format!("Failed to save {}", output.display()))?;
    println!(
        "Filled {} form field(s) -> {}",
        filled_count,
        output.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// OCR — chains pdftoppm + tesseract + merge
// ---------------------------------------------------------------------------

fn ocr_pdf(input: &PathBuf, output: &PathBuf) -> Result<()> {
    if which::which("pdftoppm").is_err() {
        bail!("pdftoppm not found. Install poppler: brew install poppler");
    }
    if which::which("tesseract").is_err() {
        bail!("tesseract not found. Install: brew install tesseract");
    }

    let tmp_dir = tempfile::tempdir().with_context(|| "Failed to create temp directory")?;
    let tmp_path = tmp_dir.path();

    // Step 1: Convert PDF pages to PNG images via pdftoppm
    let img_prefix = tmp_path.join("page");
    let status = Command::new("pdftoppm")
        .arg("-png")
        .arg("-r")
        .arg("300")
        .arg(input.as_os_str())
        .arg(img_prefix.as_os_str())
        .status()
        .with_context(|| "Failed to execute pdftoppm")?;

    if !status.success() {
        bail!("pdftoppm failed with status {}", status);
    }

    // Collect generated image files
    let mut image_files: Vec<PathBuf> = std::fs::read_dir(tmp_path)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .map(|ext| ext == "png")
                .unwrap_or(false)
        })
        .collect();
    image_files.sort();

    if image_files.is_empty() {
        bail!("pdftoppm produced no images");
    }

    // Step 2: Run tesseract on each image to produce individual PDFs
    let mut pdf_outputs: Vec<PathBuf> = Vec::new();
    for (i, img) in image_files.iter().enumerate() {
        let base = tmp_path.join(format!("ocr_page_{}", i));
        let status = Command::new("tesseract")
            .arg(img.as_os_str())
            .arg(base.as_os_str())
            .arg("pdf")
            .status()
            .with_context(|| format!("Failed to run tesseract on {}", img.display()))?;

        if !status.success() {
            bail!("tesseract failed on {}", img.display());
        }
        pdf_outputs.push(base.with_extension("pdf"));
    }

    // Step 3: Merge the individual OCR PDFs
    if pdf_outputs.len() == 1 {
        std::fs::copy(&pdf_outputs[0], output)?;
    } else {
        merge_pdfs(&pdf_outputs, output)?;
    }

    println!(
        "OCR complete: {} page(s) -> {}",
        pdf_outputs.len(),
        output.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_page_range_single_pages() {
        assert_eq!(parse_page_range("1", 10).unwrap(), vec![1]);
        assert_eq!(parse_page_range("2", 10).unwrap(), vec![2]);
        assert_eq!(parse_page_range("1,3,5", 10).unwrap(), vec![1, 3, 5]);
        assert_eq!(parse_page_range(" 1 , 3 , 5 ", 10).unwrap(), vec![1, 3, 5]);
    }

    #[test]
    fn test_parse_page_range_ranges() {
        assert_eq!(parse_page_range("1-3", 10).unwrap(), vec![1, 2, 3]);
        assert_eq!(parse_page_range("1-3,5-7", 10).unwrap(), vec![1, 2, 3, 5, 6, 7]);
        assert_eq!(parse_page_range(" 1-3 , 5-7 ", 10).unwrap(), vec![1, 2, 3, 5, 6, 7]);
    }

    #[test]
    fn test_parse_page_range_mixed() {
        assert_eq!(parse_page_range("1,3-5,7", 10).unwrap(), vec![1, 3, 4, 5, 7]);
    }

    #[test]
    fn test_parse_page_range_out_of_bounds() {
        assert!(parse_page_range("11", 10).is_err());
        assert!(parse_page_range("1-11", 10).is_err());
        assert!(parse_page_range("10-11", 10).is_err());
    }

    #[test]
    fn test_parse_page_range_invalid_format() {
        assert!(parse_page_range("a", 10).is_err());
        assert!(parse_page_range("1-", 10).is_err());
        assert!(parse_page_range("-1", 10).is_err());
        assert!(parse_page_range("1-2-3", 10).is_err());
        assert!(parse_page_range("2-1", 10).is_err());
        assert!(parse_page_range("0", 10).is_err());
        assert!(parse_page_range("0-5", 10).is_err());
    }
}
