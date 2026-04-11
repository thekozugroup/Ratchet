use anyhow::{bail, Context, Result};
use clap::Subcommand;
use lopdf::content::{Content, Operation};
use lopdf::dictionary;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeMap;
use std::path::PathBuf;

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
