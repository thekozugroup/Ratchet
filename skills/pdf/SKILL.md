---
name: pdf
description: Use this skill whenever the user wants to do anything with PDF files. This includes reading or extracting text/tables from PDFs, combining or merging multiple PDFs into one, splitting PDFs apart, rotating pages, adding watermarks, creating new PDFs, encrypting/decrypting PDFs, and extracting metadata. If the user mentions a .pdf file or asks to produce one, use this skill.
---

# PDF Processing Guide

## Overview

All PDF operations use the `ratchet` CLI tool. No Python or Node.js dependencies required.

## Quick Start

```bash
# Read a PDF
ratchet pdf extract-text document.pdf

# Get metadata
ratchet pdf metadata document.pdf
```

## Operations

### Merge PDFs
```bash
ratchet pdf merge --inputs doc1.pdf doc2.pdf doc3.pdf -o merged.pdf
```

### Split PDF
```bash
# Split into individual pages
ratchet pdf split input.pdf -o output_dir/
```

### Extract Text
```bash
# All pages
ratchet pdf extract-text input.pdf

# Specific page range
ratchet pdf extract-text input.pdf --pages 1-5
```

### Extract Metadata
```bash
ratchet pdf metadata document.pdf
```
Returns JSON with title, author, subject, creator, page count.

### Rotate Pages
```bash
# Rotate specific pages
ratchet pdf rotate input.pdf --pages 1,3 --angle 90 -o rotated.pdf

# Rotate all pages
ratchet pdf rotate input.pdf --angle 180 -o rotated.pdf
```

### Add Watermark
```bash
ratchet pdf watermark document.pdf --text "DRAFT" -o watermarked.pdf
ratchet pdf watermark document.pdf --text "CONFIDENTIAL" -o watermarked.pdf
```

### Password Protection
```bash
# Encrypt
ratchet pdf encrypt input.pdf --user-password mypass --owner-password ownerpass -o encrypted.pdf

# Decrypt
ratchet pdf decrypt encrypted.pdf --password mypass -o decrypted.pdf
```

### Create New PDF
```bash
ratchet pdf create -o hello.pdf --title "Report Title" --content "Body text goes here"
```

## Quick Reference

| Task | Command |
|------|---------|
| Merge PDFs | `ratchet pdf merge --inputs a.pdf b.pdf -o out.pdf` |
| Split PDF | `ratchet pdf split input.pdf -o dir/` |
| Extract text | `ratchet pdf extract-text input.pdf` |
| Extract metadata | `ratchet pdf metadata input.pdf` |
| Rotate pages | `ratchet pdf rotate input.pdf --angle 90 -o out.pdf` |
| Watermark | `ratchet pdf watermark input.pdf --text "DRAFT" -o out.pdf` |
| Encrypt | `ratchet pdf encrypt input.pdf --user-password pw -o out.pdf` |
| Decrypt | `ratchet pdf decrypt input.pdf --password pw -o out.pdf` |
| Create PDF | `ratchet pdf create -o out.pdf --title "T" --content "C"` |

## Installation

```bash
cargo install --git https://github.com/michaelwong753/ratchet
```
