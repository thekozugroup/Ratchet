---
name: pptx
description: "Use this skill any time a .pptx file is involved in any way - as input, output, or both. This includes: creating slide decks, reading or extracting text from presentations, editing or modifying existing presentations, and working with templates or layouts."
---

# PPTX Processing Guide

## Overview

All PowerPoint operations use the `ratchet` CLI tool. No Python or Node.js dependencies required.

## Quick Reference

| Task | Command |
|------|---------|
| Create deck | `ratchet pptx create -o out.pptx --slides '[...]'` |
| Add slide | `ratchet pptx add-slide input.pptx --title "T" --body "B" -o out.pptx` |
| Read/extract text | `ratchet pptx read presentation.pptx` |
| File info | `ratchet pptx info presentation.pptx` |
| Unpack for editing | `ratchet pptx unpack presentation.pptx -o unpacked/` |
| Repack after editing | `ratchet pptx pack unpacked/ -o output.pptx` |
| To PDF | `ratchet pptx to-pdf input.pptx -o out.pdf` |
| To images | `ratchet pptx to-images input.pptx -o dir/` |

## Creating Presentations

```bash
# Create from JSON slide data
ratchet pptx create -o deck.pptx --slides '[{"title":"Introduction","body":"Welcome"},{"title":"Details","body":"More info here"}]'

# Add a slide to existing presentation
ratchet pptx add-slide input.pptx --title "New Slide" --body "Content" -o output.pptx
```

## Converting

```bash
# To PDF (requires LibreOffice)
ratchet pptx to-pdf input.pptx -o output.pdf

# To images (requires LibreOffice + pdftoppm)
ratchet pptx to-images input.pptx -o slides_dir/ --format png --dpi 150
```

## Reading Content

```bash
# Extract all text as markdown
ratchet pptx read presentation.pptx

# Get slide count, dimensions, metadata
ratchet pptx info presentation.pptx
```

## Editing Workflow

### Step 1: Unpack
```bash
ratchet pptx unpack presentation.pptx -o unpacked/
```
Extracts ZIP archive and pretty-prints all XML files for human editing.

### Step 2: Edit XML
Edit files in `unpacked/ppt/slides/`. Key structure:
- `slide1.xml`, `slide2.xml`, etc. - individual slides
- `<p:sp>` - shape elements
- `<a:t>` - text content within shapes

### Step 3: Repack
```bash
ratchet pptx pack unpacked/ -o output.pptx
```

## Design Guidelines

**Don't create boring slides.** Every slide needs a visual element.

### Color Palettes (pick one that matches the topic)
| Theme | Primary | Secondary | Accent |
|-------|---------|-----------|--------|
| Midnight Executive | `1E2761` | `CADCFC` | `FFFFFF` |
| Forest & Moss | `2C5F2D` | `97BC62` | `F5F5F5` |
| Coral Energy | `F96167` | `F9E795` | `2F3C7E` |
| Warm Terracotta | `B85042` | `E7E8D1` | `A7BEAE` |
| Ocean Gradient | `065A82` | `1C7293` | `21295C` |
| Charcoal Minimal | `36454F` | `F2F2F2` | `212121` |

### Typography
| Element | Size |
|---------|------|
| Slide title | 36-44pt bold |
| Section header | 20-24pt bold |
| Body text | 14-16pt |
| Captions | 10-12pt muted |

### Layout Tips
- Two-column (text left, illustration right)
- Icon + text rows
- Large stat callouts (60-72pt numbers)
- Half-bleed images with content overlay
- 0.5" minimum margins

### Avoid
- Don't repeat the same layout across slides
- Don't center body text - left-align
- Don't default to blue - match the topic
- Don't create text-only slides
- NEVER use accent lines under titles

## QA (Required)

```bash
# Content check
ratchet pptx read output.pptx

# Check for leftover placeholders
ratchet pptx read output.pptx | grep -iE "xxxx|lorem|ipsum"
```

## Installation

```bash
cargo install --git https://github.com/michaelwong753/ratchet
```
