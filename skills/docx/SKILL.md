---
name: docx
description: "Use this skill whenever the user wants to create, read, edit, or manipulate Word documents (.docx files). Triggers include: any mention of 'Word doc', 'word document', '.docx', or requests to produce professional documents with formatting. Also use when extracting or reorganizing content from .docx files, working with tracked changes or comments, or converting content into a polished Word document."
---

# DOCX Processing Guide

## Overview

A .docx file is a ZIP archive containing XML files. All operations use the `ratchet` CLI tool.

## Quick Reference

| Task | Command |
|------|---------|
| Create document | `ratchet docx create -o out.docx --data '{...}'` |
| Read/extract text | `ratchet docx read document.docx` |
| File info | `ratchet docx info document.docx` |
| Add table | `ratchet docx add-table input.docx --data '{...}' -o out.docx` |
| Insert image | `ratchet docx insert-image input.docx --image photo.png -o out.docx` |
| Add header | `ratchet docx add-header input.docx --text "Header" -o out.docx` |
| Unpack for editing | `ratchet docx unpack document.docx -o unpacked/` |
| Repack after editing | `ratchet docx pack unpacked/ -o output.docx` |
| Validate XML | `ratchet docx validate document.docx` |
| To PDF | `ratchet docx to-pdf input.docx -o out.pdf` |

## Creating New Documents

```bash
ratchet docx create -o report.docx --data '{
  "paragraphs": [
    {"type": "heading", "level": 1, "text": "Report Title"},
    {"type": "paragraph", "text": "Introduction paragraph."},
    {"type": "heading", "level": 2, "text": "Data Section"},
    {"type": "table", "headers": ["Name", "Value"], "rows": [["Alpha", "100"], ["Beta", "200"]]},
    {"type": "paragraph", "text": "Conclusion."}
  ]
}'
```
Supports headings (H1-H6), paragraphs, and tables with bold headers. Uses `docx-rs` internally.

## Modifying Documents

```bash
# Add a table
ratchet docx add-table input.docx --data '{"headers":["A","B"],"rows":[["1","2"]]}' -o output.docx

# Insert an image
ratchet docx insert-image input.docx --image photo.png --width 400 -o output.docx

# Add a header to all pages
ratchet docx add-header input.docx --text "CONFIDENTIAL" -o output.docx

# Convert to PDF (requires LibreOffice)
ratchet docx to-pdf input.docx -o output.pdf
```

## Reading Content

```bash
# Extract text as markdown (preserves headings, lists)
ratchet docx read document.docx

# Get word count, paragraph count, metadata
ratchet docx info document.docx
```

## Editing Existing Documents

**Follow all 3 steps in order.**

### Step 1: Unpack
```bash
ratchet docx unpack document.docx -o unpacked/
```
Extracts ZIP, pretty-prints XML, and merges adjacent `<w:r>` runs with identical formatting.

### Step 2: Edit XML
Edit files in `unpacked/word/`. Use the Edit tool directly for string replacement.

**Use "Claude" as the author** for tracked changes and comments.

**Use smart quotes for new content:**
```xml
<w:t>Here&#x2019;s a quote: &#x201C;Hello&#x201D;</w:t>
```

| Entity | Character |
|--------|-----------|
| `&#x2018;` | left single quote |
| `&#x2019;` | right single / apostrophe |
| `&#x201C;` | left double quote |
| `&#x201D;` | right double quote |

### Step 3: Repack
```bash
ratchet docx pack unpacked/ -o output.docx --original document.docx
```
Validates XML, condenses formatting, and creates DOCX. `--original` copies missing files from the source.

### Validate
```bash
ratchet docx validate output.docx
```
Checks for:
- Well-formed XML in key files
- `xml:space="preserve"` on `<w:t>` with whitespace
- Valid RSIDs (8-digit hex)
- Proper element ordering in `<w:pPr>`

## XML Reference

### Tracked Changes

**Insertion:**
```xml
<w:ins w:id="1" w:author="Claude" w:date="2025-01-01T00:00:00Z">
  <w:r><w:t>inserted text</w:t></w:r>
</w:ins>
```

**Deletion:**
```xml
<w:del w:id="2" w:author="Claude" w:date="2025-01-01T00:00:00Z">
  <w:r><w:delText>deleted text</w:delText></w:r>
</w:del>
```

**Minimal edits** - only mark what changes:
```xml
<w:r><w:t>The term is </w:t></w:r>
<w:del w:id="1" w:author="Claude" w:date="...">
  <w:r><w:delText>30</w:delText></w:r>
</w:del>
<w:ins w:id="2" w:author="Claude" w:date="...">
  <w:r><w:t>60</w:t></w:r>
</w:ins>
<w:r><w:t> days.</w:t></w:r>
```

### Comments
```xml
<w:commentRangeStart w:id="0"/>
<w:r><w:t>commented text</w:t></w:r>
<w:commentRangeEnd w:id="0"/>
<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="0"/></w:r>
```

### Key XML Elements
- `<w:p>` - paragraph
- `<w:r>` - run (text with formatting)
- `<w:t>` - text content
- `<w:pPr>` - paragraph properties
- `<w:rPr>` - run properties (bold, font, etc.)
- `<w:pStyle>` - paragraph style reference
- `<w:numPr>` - list numbering

### Element Order in `<w:pPr>`
`<w:pStyle>`, `<w:numPr>`, `<w:spacing>`, `<w:ind>`, `<w:jc>`, `<w:rPr>` last

## Installation

```bash
cargo install --git https://github.com/michaelwong753/ratchet
```
