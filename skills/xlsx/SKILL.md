---
name: xlsx
description: "Use this skill any time a spreadsheet file is the primary input or output. This means any task where the user wants to: open, read, edit, or fix an existing .xlsx, .xlsm, .csv, or .tsv file; create a new spreadsheet from scratch or from other data sources; or convert between tabular file formats."
---

# XLSX Processing Guide

## Overview

All spreadsheet operations use the `ratchet` CLI tool. No Python dependencies required.

## Requirements for Outputs

### All Excel files
- Use a consistent, professional font
- Every Excel model MUST be delivered with ZERO formula errors
- Preserve existing templates when updating

### Financial models
- **Blue text**: Hardcoded inputs
- **Black text**: ALL formulas and calculations
- **Green text**: Links from other worksheets
- **Red text**: External links to other files
- **Yellow background**: Key assumptions

### Number Formatting Standards
- **Years**: Format as text ("2024" not "2,024")
- **Currency**: $#,##0 format; specify units in headers
- **Percentages**: 0.0% format
- **Negatives**: Use parentheses (123) not -123

## Operations

### Read Excel File
```bash
# Default JSON output
ratchet xlsx read input.xlsx

# Specific sheet
ratchet xlsx read input.xlsx --sheet "Sheet1"

# Cell range
ratchet xlsx read input.xlsx --range A1:D10

# CSV output
ratchet xlsx read input.xlsx --format csv

# Pretty table
ratchet xlsx read input.xlsx --format table
```

### Get File Info
```bash
ratchet xlsx info input.xlsx
```
Returns JSON with sheet names, dimensions, row/column counts.

### Create New Workbook
```bash
ratchet xlsx create -o output.xlsx --data '{
  "sheets": [{
    "name": "Sheet1",
    "headers": ["Name", "Revenue", "Growth"],
    "rows": [
      ["Product A", "1000000", "15%"],
      ["Product B", "2500000", "22%"]
    ]
  }]
}'
```

### Convert to CSV
```bash
ratchet xlsx to-csv input.xlsx -o output.csv
ratchet xlsx to-csv input.xlsx -o output.csv --sheet "Revenue"
```

### Convert from CSV
```bash
ratchet xlsx from-csv input.csv -o output.xlsx
ratchet xlsx from-csv input.csv -o output.xlsx --sheet "Data"
```

## Quick Reference

| Task | Command |
|------|---------|
| Read Excel | `ratchet xlsx read input.xlsx` |
| File info | `ratchet xlsx info input.xlsx` |
| Create workbook | `ratchet xlsx create -o out.xlsx --data '{...}'` |
| Excel to CSV | `ratchet xlsx to-csv input.xlsx -o out.csv` |
| CSV to Excel | `ratchet xlsx from-csv input.csv -o out.xlsx` |

## CRITICAL: Use Formulas, Not Hardcoded Values

When creating spreadsheets programmatically, always prefer Excel formulas over pre-computed values. This ensures spreadsheets remain dynamic and updateable.

## Installation

```bash
cargo install --git https://github.com/michaelwong753/ratchet
```
