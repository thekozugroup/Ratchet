use anyhow::{bail, Context, Result};
use calamine::{open_workbook, Data, Range, Reader, Xlsx};
use clap::Subcommand;
use rust_xlsxwriter::Workbook;
use serde::Deserialize;
use std::path::PathBuf;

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

    workbook
        .save(output)
        .context("Failed to save workbook")?;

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

fn extract_rows(
    range: &Range<Data>,
    cell_range: Option<&str>,
) -> Result<Vec<Vec<String>>> {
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

fn read_xlsx(input: &PathBuf, format: &str, sheet: Option<&str>, range: Option<&str>) -> Result<()> {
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

            let json_rows: Vec<serde_json::Value> = data_rows
                .iter()
                .map(|row| {
                    let mut map = serde_json::Map::new();
                    for (i, cell) in row.iter().enumerate() {
                        let key = if i < headers.len() {
                            headers[i].clone()
                        } else {
                            format!("Column{}", i + 1)
                        };
                        map.insert(key, serde_json::Value::String(cell.clone()));
                    }
                    serde_json::Value::Object(map)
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

    let mut writer = csv::Writer::from_path(output)
        .context(format!("Failed to create {}", output.display()))?;

    for row in &rows {
        writer.write_record(row).context("Failed to write CSV row")?;
    }

    writer.flush().context("Failed to flush CSV writer")?;

    println!("Converted to {}", output.display());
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

    workbook
        .save(output)
        .context("Failed to save workbook")?;

    println!("Created {}", output.display());
    Ok(())
}
