# Ratchet

Lightweight Rust CLI for document processing. Drop-in replacement for Python/JS-based PDF, XLSX, PPTX, and DOCX tooling.

## Install

```bash
cargo install --git https://github.com/michaelwong753/ratchet
```

## Usage

```bash
# PDF
ratchet pdf merge --inputs a.pdf b.pdf -o merged.pdf
ratchet pdf split input.pdf -o pages/
ratchet pdf extract-text input.pdf
ratchet pdf rotate input.pdf --angle 90 -o rotated.pdf
ratchet pdf watermark input.pdf --text "DRAFT" -o out.pdf
ratchet pdf encrypt input.pdf --user-password pw -o encrypted.pdf
ratchet pdf metadata input.pdf

# XLSX
ratchet xlsx read input.xlsx --format table
ratchet xlsx info input.xlsx
ratchet xlsx create -o out.xlsx --data '{"sheets":[...]}'
ratchet xlsx to-csv input.xlsx -o out.csv
ratchet xlsx from-csv input.csv -o out.xlsx

# PPTX
ratchet pptx read presentation.pptx
ratchet pptx info presentation.pptx
ratchet pptx unpack presentation.pptx -o unpacked/
ratchet pptx pack unpacked/ -o output.pptx

# DOCX
ratchet docx read document.docx
ratchet docx info document.docx
ratchet docx unpack document.docx -o unpacked/
ratchet docx pack unpacked/ -o output.docx
ratchet docx validate document.docx
```

## Skills

Each document type includes a `SKILL.md` file in `skills/` for use as a Claude Code skill:

- `skills/pdf/SKILL.md` - PDF processing
- `skills/xlsx/SKILL.md` - Spreadsheet processing
- `skills/pptx/SKILL.md` - PowerPoint processing
- `skills/docx/SKILL.md` - Word document processing

## License

MIT
