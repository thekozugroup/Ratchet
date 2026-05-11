use anyhow::{bail, Context, Result};
use calamine::{open_workbook, Data, Range, Reader, Xlsx};
use clap::Subcommand;
use rust_xlsxwriter::Workbook;
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

#[derive(Subcommand)]
pub enum XlsxAction {
    /// Create a new XLSX file from JSON data
    Create {
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
        /// JSON data: {"sheets":[{"name":"Sheet1","headers":["A","B"],"rows":[["1","2"]]}]}
        #[arg(long)]
        data: String,
    },
    /// Read an XLSX file and output its contents
    Read {
        /// Input XLSX file
        input: PathBuf,
        /// Output format: json (default), csv, table
        #[arg(long, default_value = "json")]
        format: String,
        /// Sheet name to read (reads first sheet if not specified)
        #[arg(long)]
        sheet: Option<String>,
        /// Cell range to read (e.g., A1:B2)
        #[arg(long)]
        range: Option<String>,
    },
    /// Show information about an XLSX file
    Info {
        /// Input XLSX file
        input: PathBuf,
    },
    /// Convert an XLSX file to CSV
    ToCsv {
        /// Input XLSX file
        input: PathBuf,
        /// Output CSV file path
        #[arg(short, long)]
        output: PathBuf,
        /// Sheet name to convert (converts first sheet if not specified)
        #[arg(long)]
        sheet: Option<String>,
    },
    /// Create an XLSX file from a CSV file
    FromCsv {
        /// Input CSV file
        input: PathBuf,
        /// Output XLSX file path
        #[arg(short, long)]
        output: PathBuf,
        /// Sheet name (defaults to "Sheet1")
        #[arg(long, default_value = "Sheet1")]
        sheet: Option<String>,
    },
    /// Modify a cell value or formula in an existing XLSX
    Edit {
        /// Input XLSX file
        input: PathBuf,
        /// Cell reference (e.g., A1, B2)
        #[arg(long)]
        cell: String,
        /// Value to set
        #[arg(long, conflicts_with = "formula")]
        value: Option<String>,
        /// Formula to set (e.g., =SUM(A1:A10))
        #[arg(long, conflicts_with = "value")]
        formula: Option<String>,
        /// Sheet name (edits first sheet if not specified)
        #[arg(long)]
        sheet: Option<String>,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Apply formatting to a cell
    Format {
        /// Input XLSX file
        input: PathBuf,
        /// Cell reference (e.g., A1)
        #[arg(long)]
        cell: String,
        /// Make text bold
        #[arg(long)]
        bold: bool,
        /// Make text italic
        #[arg(long)]
        italic: bool,
        /// Font color as hex (e.g., 0000FF for blue)
        #[arg(long)]
        font_color: Option<String>,
        /// Background color as hex (e.g., FFFF00 for yellow)
        #[arg(long)]
        bg_color: Option<String>,
        /// Font size in points
        #[arg(long)]
        font_size: Option<f64>,
        /// Sheet name (formats first sheet if not specified)
        #[arg(long)]
        sheet: Option<String>,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add a new sheet to an existing workbook
    AddSheet {
        /// Input XLSX file
        input: PathBuf,
        /// Name for the new sheet
        #[arg(long)]
        name: String,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Recalculate formulas via LibreOffice
    Recalc {
        /// Input XLSX file
        input: PathBuf,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Freeze rows and/or columns
    FreezePanes {
        /// Input XLSX file
        input: PathBuf,
        /// Number of rows to freeze from the top
        #[arg(long, default_value = "0")]
        row: u32,
        /// Number of columns to freeze from the left
        #[arg(long, default_value = "0")]
        col: u32,
        /// Sheet name (freezes first sheet if not specified)
        #[arg(long)]
        sheet: Option<String>,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Apply conditional formatting rule to a range
    ConditionalFormat {
        /// Input XLSX file
        input: PathBuf,
        /// Cell range (e.g., A1:A100)
        #[arg(long)]
        range: String,
        /// JSON rule: {"type":"cell","operator":"greaterThan","value":"100","bg_color":"00FF00"}
        #[arg(long)]
        rule: String,
        /// Sheet name (formats first sheet if not specified)
        #[arg(long)]
        sheet: Option<String>,
        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },
}

#[derive(Deserialize)]
struct CreateData {
    sheets: Vec<SheetData>,
}

#[derive(Deserialize)]
struct SheetData {
    name: String,
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
}

pub fn run(action: XlsxAction) -> Result<()> {
    match action {
        XlsxAction::Create { output, data } => create_xlsx(&output, &data),
        XlsxAction::Read {
            input,
            format,
            sheet,
            range,
        } => read_xlsx(&input, &format, sheet.as_deref(), range.as_deref()),
        XlsxAction::Info { input } => info_xlsx(&input),
        XlsxAction::ToCsv {
            input,
            output,
            sheet,
        } => to_csv(&input, &output, sheet.as_deref()),
        XlsxAction::FromCsv {
            input,
            output,
            sheet,
        } => from_csv(&input, &output, sheet.as_deref()),
        XlsxAction::Edit {
            input,
            cell,
            value,
            formula,
            sheet,
            output,
        } => edit_cell(
            &input,
            &cell,
            value.as_deref(),
            formula.as_deref(),
            sheet.as_deref(),
            &output,
        ),
        XlsxAction::Format {
            input,
            cell,
            bold,
            italic,
            font_color,
            bg_color,
            font_size,
            sheet,
            output,
        } => format_cell(
            &input,
            &cell,
            bold,
            italic,
            font_color.as_deref(),
            bg_color.as_deref(),
            font_size,
            sheet.as_deref(),
            &output,
        ),
        XlsxAction::AddSheet {
            input,
            name,
            output,
        } => add_sheet(&input, &name, &output),
        XlsxAction::Recalc { input, output } => recalc(&input, &output),
        XlsxAction::FreezePanes {
            input,
            row,
            col,
            sheet,
            output,
        } => freeze_panes(&input, row, col, sheet.as_deref(), &output),
        XlsxAction::ConditionalFormat {
            input,
            range,
            rule,
            sheet,
            output,
        } => conditional_format(&input, &range, &rule, sheet.as_deref(), &output),
    }
}

fn create_xlsx(output: &PathBuf, data: &str) -> Result<()> {
    let create_data: CreateData =
        serde_json::from_str(data).context("Failed to parse JSON data")?;

    let mut workbook = Workbook::new();

    for sheet_data in &create_data.sheets {
        let worksheet = workbook.add_worksheet();
        worksheet
            .set_name(&sheet_data.name)
            .context("Failed to set sheet name")?;

        // Write headers
        for (col, header) in sheet_data.headers.iter().enumerate() {
            worksheet
                .write_string(0, col as u16, header)
                .context("Failed to write header")?;
        }

        // Write rows
        for (row_idx, row) in sheet_data.rows.iter().enumerate() {
            for (col_idx, cell) in row.iter().enumerate() {
                worksheet
                    .write_string((row_idx + 1) as u32, col_idx as u16, cell)
                    .context("Failed to write cell")?;
            }
        }
    }

    workbook.save(output).context("Failed to save workbook")?;

    println!("Created {}", output.display());
    Ok(())
}

fn get_sheet_range(
    workbook: &mut Xlsx<std::io::BufReader<std::fs::File>>,
    sheet_name: Option<&str>,
) -> Result<(String, Range<Data>)> {
    let sheets = workbook.sheet_names().to_vec();
    if sheets.is_empty() {
        bail!("No sheets found in workbook");
    }

    let name = match sheet_name {
        Some(s) => {
            if !sheets.contains(&s.to_string()) {
                bail!("Sheet '{}' not found. Available sheets: {:?}", s, sheets);
            }
            s.to_string()
        }
        None => sheets[0].clone(),
    };

    let range = workbook
        .worksheet_range(&name)
        .context(format!("Failed to read sheet '{}'", name))?;

    Ok((name, range))
}

fn parse_cell_ref(cell: &str) -> Result<(u32, u32)> {
    let cell = cell.trim();
    let mut col_str = String::new();
    let mut row_str = String::new();

    for ch in cell.chars() {
        if ch.is_ascii_alphabetic() {
            col_str.push(ch.to_ascii_uppercase());
        } else if ch.is_ascii_digit() {
            row_str.push(ch);
        }
    }

    if col_str.is_empty() || row_str.is_empty() {
        bail!("Invalid cell reference: {}", cell);
    }

    // Convert column letters to 0-based index (A=0, B=1, ..., Z=25, AA=26)
    let mut col: u32 = 0;
    for ch in col_str.chars() {
        col = col * 26 + (ch as u32 - 'A' as u32 + 1);
    }
    col -= 1; // 0-based

    let row: u32 = row_str.parse::<u32>().context("Invalid row number")? - 1; // 0-based

    Ok((row, col))
}

fn parse_range(range_str: &str) -> Result<(u32, u32, u32, u32)> {
    let parts: Vec<&str> = range_str.split(':').collect();
    if parts.len() != 2 {
        bail!("Invalid range format. Expected A1:B2, got: {}", range_str);
    }
    let (start_row, start_col) = parse_cell_ref(parts[0])?;
    let (end_row, end_col) = parse_cell_ref(parts[1])?;
    Ok((start_row, start_col, end_row, end_col))
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Float(f) => {
            if *f == (*f as i64) as f64 {
                format!("{}", *f as i64)
            } else {
                format!("{}", f)
            }
        }
        Data::Int(i) => format!("{}", i),
        Data::Bool(b) => format!("{}", b),
        Data::Error(e) => format!("{:?}", e),
        Data::DateTime(dt) => format!("{}", dt),
        Data::DateTimeIso(s) => s.clone(),
        Data::DurationIso(s) => s.clone(),
    }
}

fn extract_rows(range: &Range<Data>, cell_range: Option<&str>) -> Result<Vec<Vec<String>>> {
    let mut rows = Vec::new();

    if let Some(range_str) = cell_range {
        let (start_row, start_col, end_row, end_col) = parse_range(range_str)?;
        let (range_height, range_width) = range.get_size();

        for r in start_row..=end_row {
            let mut row = Vec::new();
            for c in start_col..=end_col {
                if (r as usize) < range_height && (c as usize) < range_width {
                    let cell = range.get_value((r, c)).unwrap_or(&Data::Empty);
                    row.push(cell_to_string(cell));
                } else {
                    row.push(String::new());
                }
            }
            rows.push(row);
        }
    } else {
        for row_data in range.rows() {
            let mut row = Vec::new();
            for cell in row_data {
                row.push(cell_to_string(cell));
            }
            rows.push(row);
        }
    }

    Ok(rows)
}

fn read_xlsx(
    input: &PathBuf,
    format: &str,
    sheet: Option<&str>,
    range: Option<&str>,
) -> Result<()> {
    let mut workbook: Xlsx<_> =
        open_workbook(input).context(format!("Failed to open {}", input.display()))?;

    let (sheet_name, ws_range) = get_sheet_range(&mut workbook, sheet)?;
    let rows = extract_rows(&ws_range, range)?;

    match format {
        "json" => {
            if rows.is_empty() {
                println!("[]");
                return Ok(());
            }
            let headers = &rows[0];
            let data_rows = &rows[1..];

            use serde::ser::SerializeMap;
            use serde::Serialize;

            let max_cols = data_rows.iter().map(|r| r.len()).max().unwrap_or(0);
            let mut keys: Vec<String> = Vec::with_capacity(max_cols);
            for i in 0..max_cols {
                if i < headers.len() {
                    keys.push(headers[i].clone());
                } else {
                    keys.push(format!("Column{}", i + 1));
                }
            }

            struct JsonRowFast<'a> {
                keys: &'a [String],
                cells: &'a [String],
            }

            impl<'a> Serialize for JsonRowFast<'a> {
                fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
                where
                    S: serde::Serializer,
                {
                    let mut map = serializer.serialize_map(Some(self.cells.len()))?;
                    for (i, cell) in self.cells.iter().enumerate() {
                        map.serialize_entry(&self.keys[i], cell)?;
                    }
                    map.end()
                }
            }

            let json_rows: Vec<JsonRowFast> = data_rows
                .iter()
                .map(|row| JsonRowFast {
                    keys: &keys,
                    cells: row,
                })
                .collect();

            let output = serde_json::json!({
                "sheet": sheet_name,
                "headers": headers,
                "rows": json_rows,
            });
            println!("{}", serde_json::to_string_pretty(&output)?);
        }
        "csv" => {
            for row in &rows {
                let line: Vec<String> = row
                    .iter()
                    .map(|cell| {
                        if cell.contains(',') || cell.contains('"') || cell.contains('\n') {
                            format!("\"{}\"", cell.replace('"', "\"\""))
                        } else {
                            cell.clone()
                        }
                    })
                    .collect();
                println!("{}", line.join(","));
            }
        }
        "table" => {
            if rows.is_empty() {
                println!("(empty)");
                return Ok(());
            }

            // Calculate column widths
            let num_cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
            let mut widths = vec![0usize; num_cols];
            for row in &rows {
                for (i, cell) in row.iter().enumerate() {
                    if i < num_cols {
                        widths[i] = widths[i].max(cell.len());
                    }
                }
            }
            // Minimum width of 3
            for w in widths.iter_mut() {
                *w = (*w).max(3);
            }

            let separator: String = widths
                .iter()
                .map(|w| "-".repeat(*w + 2))
                .collect::<Vec<_>>()
                .join("+");
            let separator = format!("+{}+", separator);

            println!("{}", separator);

            for (row_idx, row) in rows.iter().enumerate() {
                let cells: Vec<String> = (0..num_cols)
                    .map(|i| {
                        let cell = row.get(i).map(|s| s.as_str()).unwrap_or("");
                        format!(" {:<width$} ", cell, width = widths[i])
                    })
                    .collect();
                println!("|{}|", cells.join("|"));

                // Separator after header row
                if row_idx == 0 {
                    println!("{}", separator);
                }
            }
            println!("{}", separator);
        }
        other => bail!("Unknown format: '{}'. Supported: json, csv, table", other),
    }

    Ok(())
}

fn info_xlsx(input: &PathBuf) -> Result<()> {
    let mut workbook: Xlsx<_> =
        open_workbook(input).context(format!("Failed to open {}", input.display()))?;

    let sheets = workbook.sheet_names().to_vec();

    println!("File: {}", input.display());
    println!("Sheets: {}", sheets.len());
    println!();

    for name in &sheets {
        let range = workbook
            .worksheet_range(name)
            .context(format!("Failed to read sheet '{}'", name))?;
        let (rows, cols) = range.get_size();
        println!("  Sheet: {}", name);
        println!("    Dimensions: {} rows x {} columns", rows, cols);
        println!();
    }

    Ok(())
}

fn to_csv(input: &PathBuf, output: &PathBuf, sheet: Option<&str>) -> Result<()> {
    let mut workbook: Xlsx<_> =
        open_workbook(input).context(format!("Failed to open {}", input.display()))?;

    let (_sheet_name, ws_range) = get_sheet_range(&mut workbook, sheet)?;
    let rows = extract_rows(&ws_range, None)?;

    let mut writer =
        csv::Writer::from_path(output).context(format!("Failed to create {}", output.display()))?;

    for row in &rows {
        writer
            .write_record(row)
            .context("Failed to write CSV row")?;
    }

    writer.flush().context("Failed to flush CSV writer")?;

    println!("Converted to {}", output.display());
    Ok(())
}

#[derive(Deserialize)]
struct ConditionalRule {
    #[serde(rename = "type")]
    rule_type: String,
    operator: Option<String>,
    value: Option<String>,
    bg_color: Option<String>,
    font_color: Option<String>,
}

fn get_umya_sheet_index(
    book: &umya_spreadsheet::Spreadsheet,
    sheet: Option<&str>,
) -> Result<usize> {
    match sheet {
        Some(name) => {
            for i in 0..book.get_sheet_count() {
                if book
                    .get_sheet(&i)
                    .map(|s| s.get_name() == name)
                    .unwrap_or(false)
                {
                    return Ok(i);
                }
            }
            bail!("Sheet '{}' not found", name);
        }
        None => Ok(0),
    }
}

fn edit_cell(
    input: &PathBuf,
    cell: &str,
    value: Option<&str>,
    formula: Option<&str>,
    sheet: Option<&str>,
    output: &PathBuf,
) -> Result<()> {
    if value.is_none() && formula.is_none() {
        bail!("Either --value or --formula must be specified");
    }

    let mut book = umya_spreadsheet::reader::xlsx::read(input)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", input.display(), e))?;

    let sheet_idx = get_umya_sheet_index(&book, sheet)?;
    let ws = book
        .get_sheet_mut(&sheet_idx)
        .context("Failed to get sheet")?;

    if let Some(val) = value {
        ws.get_cell_mut(cell).set_value(val);
    } else if let Some(f) = formula {
        let formula_str = if f.starts_with('=') { &f[1..] } else { f };
        ws.get_cell_mut(cell).set_formula(formula_str);
    }

    umya_spreadsheet::writer::xlsx::write(&book, output)
        .map_err(|e| anyhow::anyhow!("Failed to write {}: {}", output.display(), e))?;

    println!("Edited cell {} in {}", cell, output.display());
    Ok(())
}

fn format_cell(
    input: &PathBuf,
    cell: &str,
    bold: bool,
    italic: bool,
    font_color: Option<&str>,
    bg_color: Option<&str>,
    font_size: Option<f64>,
    sheet: Option<&str>,
    output: &PathBuf,
) -> Result<()> {
    let mut book = umya_spreadsheet::reader::xlsx::read(input)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", input.display(), e))?;

    let sheet_idx = get_umya_sheet_index(&book, sheet)?;
    let ws = book
        .get_sheet_mut(&sheet_idx)
        .context("Failed to get sheet")?;

    let style = ws.get_style_mut(cell);

    if bold {
        style.get_font_mut().set_bold(true);
    }
    if italic {
        style.get_font_mut().set_italic(true);
    }
    if let Some(fc) = font_color {
        style
            .get_font_mut()
            .get_color_mut()
            .set_argb(format!("FF{}", fc));
    }
    if let Some(bg) = bg_color {
        style.set_background_color(format!("FF{}", bg));
    }
    if let Some(size) = font_size {
        style.get_font_mut().set_size(size);
    }

    umya_spreadsheet::writer::xlsx::write(&book, output)
        .map_err(|e| anyhow::anyhow!("Failed to write {}: {}", output.display(), e))?;

    println!("Formatted cell {} in {}", cell, output.display());
    Ok(())
}

fn add_sheet(input: &PathBuf, name: &str, output: &PathBuf) -> Result<()> {
    let mut book = umya_spreadsheet::reader::xlsx::read(input)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", input.display(), e))?;

    book.new_sheet(name)
        .map_err(|e| anyhow::anyhow!("Failed to add sheet '{}': {}", name, e))?;

    umya_spreadsheet::writer::xlsx::write(&book, output)
        .map_err(|e| anyhow::anyhow!("Failed to write {}: {}", output.display(), e))?;

    println!("Added sheet '{}' to {}", name, output.display());
    Ok(())
}

fn recalc(input: &PathBuf, output: &PathBuf) -> Result<()> {
    // Check if soffice is available
    if which::which("soffice").is_err() {
        bail!("LibreOffice not found. Install: brew install --cask libreoffice");
    }

    let tmp_dir = tempfile::tempdir().context("Failed to create temp directory")?;
    let outdir = tmp_dir.path().to_str().unwrap();

    // Copy input to temp dir so we don't modify the original
    let tmp_input = tmp_dir
        .path()
        .join(input.file_name().context("Input file has no filename")?);
    std::fs::copy(input, &tmp_input)
        .context(format!("Failed to copy {} to temp dir", input.display()))?;

    let tmp_input_str = tmp_input
        .to_str()
        .context("Temp input path is not valid UTF-8")?;

    let status = Command::new("soffice")
        .args([
            "--headless",
            "--calc",
            "--convert-to",
            "xlsx",
            "--outdir",
            outdir,
            tmp_input_str,
        ])
        .status()
        .context("Failed to run LibreOffice")?;

    if !status.success() {
        bail!("LibreOffice exited with status: {}", status);
    }

    // Find the output file in temp dir
    let recalced = tmp_dir.path().join(
        input
            .file_stem()
            .context("Input file has no stem")?
            .to_str()
            .unwrap()
            .to_string()
            + ".xlsx",
    );

    if !recalced.exists() {
        bail!(
            "LibreOffice did not produce output file at {}",
            recalced.display()
        );
    }

    std::fs::copy(&recalced, output).context(format!(
        "Failed to copy recalculated file to {}",
        output.display()
    ))?;

    println!("Recalculated formulas: {}", output.display());
    Ok(())
}

fn freeze_panes(
    input: &PathBuf,
    row: u32,
    col: u32,
    sheet: Option<&str>,
    output: &PathBuf,
) -> Result<()> {
    if row == 0 && col == 0 {
        bail!("At least one of --row or --col must be greater than 0");
    }

    let mut book = umya_spreadsheet::reader::xlsx::read(input)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", input.display(), e))?;

    let sheet_idx = get_umya_sheet_index(&book, sheet)?;
    let ws = book
        .get_sheet_mut(&sheet_idx)
        .context("Failed to get sheet")?;

    use umya_spreadsheet::structs::{Coordinate, Pane, PaneStateValues, PaneValues};

    let mut pane = Pane::default();

    // Set the top-left cell (the cell just below/right of the frozen area)
    let mut top_left = Coordinate::default();
    top_left.set_col_num(col + 1);
    top_left.set_row_num(row + 1);
    pane.set_top_left_cell(top_left);
    pane.set_state(PaneStateValues::Frozen);

    if row > 0 && col > 0 {
        pane.set_horizontal_split(row as f64);
        pane.set_vertical_split(col as f64);
        pane.set_active_pane(PaneValues::BottomRight);
    } else if row > 0 {
        pane.set_horizontal_split(row as f64);
        pane.set_active_pane(PaneValues::BottomLeft);
    } else {
        pane.set_vertical_split(col as f64);
        pane.set_active_pane(PaneValues::TopRight);
    }

    // Get or create a SheetView and set the pane on it
    let sheet_views = ws.get_sheet_views_mut();
    let view_list = sheet_views.get_sheet_view_list_mut();
    if view_list.is_empty() {
        let mut sv = umya_spreadsheet::structs::SheetView::default();
        sv.set_pane(pane);
        sheet_views.add_sheet_view_list_mut(sv);
    } else {
        view_list[0].set_pane(pane);
    }

    umya_spreadsheet::writer::xlsx::write(&book, output)
        .map_err(|e| anyhow::anyhow!("Failed to write {}: {}", output.display(), e))?;

    println!(
        "Froze {} row(s) and {} col(s) in {}",
        row,
        col,
        output.display()
    );
    Ok(())
}

fn conditional_format(
    input: &PathBuf,
    range: &str,
    rule_json: &str,
    sheet: Option<&str>,
    output: &PathBuf,
) -> Result<()> {
    let rule: ConditionalRule =
        serde_json::from_str(rule_json).context("Failed to parse conditional format rule JSON")?;

    let mut book = umya_spreadsheet::reader::xlsx::read(input)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", input.display(), e))?;

    let sheet_idx = get_umya_sheet_index(&book, sheet)?;
    let ws = book
        .get_sheet_mut(&sheet_idx)
        .context("Failed to get sheet")?;

    use umya_spreadsheet::structs::{
        ConditionalFormatValues, ConditionalFormatting, ConditionalFormattingOperatorValues,
        ConditionalFormattingRule, Formula, Style,
    };

    match rule.rule_type.as_str() {
        "cell" => {
            let operator_str = rule.operator.as_deref().unwrap_or("greaterThan");
            let value = rule.value.as_deref().unwrap_or("0");

            let operator_val = match operator_str {
                "greaterThan" => ConditionalFormattingOperatorValues::GreaterThan,
                "greaterThanOrEqual" => ConditionalFormattingOperatorValues::GreaterThanOrEqual,
                "lessThan" => ConditionalFormattingOperatorValues::LessThan,
                "lessThanOrEqual" => ConditionalFormattingOperatorValues::LessThanOrEqual,
                "equal" => ConditionalFormattingOperatorValues::Equal,
                "notEqual" => ConditionalFormattingOperatorValues::NotEqual,
                "between" => ConditionalFormattingOperatorValues::Between,
                "notBetween" => ConditionalFormattingOperatorValues::NotBetween,
                "containsText" => ConditionalFormattingOperatorValues::ContainsText,
                "notContains" => ConditionalFormattingOperatorValues::NotContains,
                "beginsWith" => ConditionalFormattingOperatorValues::BeginsWith,
                "endsWith" => ConditionalFormattingOperatorValues::EndsWith,
                other => bail!("Unsupported operator: '{}'. Supported: greaterThan, lessThan, equal, notEqual, greaterThanOrEqual, lessThanOrEqual, between, notBetween, containsText, notContains, beginsWith, endsWith", other),
            };

            let mut cf = ConditionalFormatting::default();
            cf.get_sequence_of_references_mut().set_sqref(range);

            let mut cf_rule = ConditionalFormattingRule::default();
            cf_rule.set_type(ConditionalFormatValues::CellIs);
            cf_rule.set_operator(operator_val);
            cf_rule.set_priority(1);

            // Set the formula/value for comparison
            let mut formula_obj = Formula::default();
            formula_obj.set_string_value(value);
            cf_rule.set_formula(formula_obj);

            // Build style for the conditional format
            let mut style = Style::default();

            if let Some(bg) = &rule.bg_color {
                style.set_background_color(format!("FF{}", bg));
            }

            if let Some(fc) = &rule.font_color {
                style
                    .get_font_mut()
                    .get_color_mut()
                    .set_argb(format!("FF{}", fc));
            }

            cf_rule.set_style(style);
            cf.add_conditional_collection(cf_rule);
            ws.add_conditional_formatting_collection(cf);
        }
        other => {
            bail!(
                "Unsupported conditional format type: '{}'. Supported: cell",
                other
            );
        }
    }

    umya_spreadsheet::writer::xlsx::write(&book, output)
        .map_err(|e| anyhow::anyhow!("Failed to write {}: {}", output.display(), e))?;

    println!(
        "Applied conditional formatting to {} in {}",
        range,
        output.display()
    );
    Ok(())
}

fn from_csv(input: &PathBuf, output: &PathBuf, sheet: Option<&str>) -> Result<()> {
    let sheet_name = sheet.unwrap_or("Sheet1");

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_path(input)
        .context(format!("Failed to open {}", input.display()))?;

    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name(sheet_name)
        .context("Failed to set sheet name")?;

    for (row_idx, result) in reader.records().enumerate() {
        let record = result.context("Failed to read CSV record")?;
        for (col_idx, field) in record.iter().enumerate() {
            worksheet
                .write_string(row_idx as u32, col_idx as u16, field)
                .context("Failed to write cell")?;
        }
    }

    workbook.save(output).context("Failed to save workbook")?;

    println!("Created {}", output.display());
    Ok(())
}
