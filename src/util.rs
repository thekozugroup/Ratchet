use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn find_tool(name: &str) -> Result<PathBuf> {
    which::which(name).with_context(|| {
        let hint = match name {
            "soffice" => "Install LibreOffice: brew install --cask libreoffice",
            "pdftoppm" => "Install poppler: brew install poppler",
            "tesseract" => "Install tesseract: brew install tesseract",
            _ => "Install the required tool and ensure it's on PATH",
        };
        format!("{name} not found on PATH. {hint}")
    })
}

pub fn run_tool(name: &str, args: &[&str]) -> Result<String> {
    let tool_path = find_tool(name)?;
    let output = Command::new(&tool_path)
        .args(args)
        .output()
        .with_context(|| format!("Failed to execute {name}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("{name} failed (exit {}): {stderr}", output.status);
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub fn libreoffice_convert(input: &Path, format: &str, output_dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(output_dir)?;

    let tool_path = find_tool("soffice")?;
    let status = Command::new(&tool_path)
        .args([
            "--headless",
            "--convert-to",
            format,
            "--outdir",
        ])
        .arg(output_dir)
        .arg(input)
        .status()
        .context("Failed to run LibreOffice")?;

    if !status.success() {
        bail!("LibreOffice conversion failed (exit {status})");
    }

    let stem = input.file_stem().unwrap_or_default();
    let output_file = output_dir.join(format!("{}.{}", stem.to_string_lossy(), format));
    if !output_file.exists() {
        bail!("LibreOffice did not produce expected output: {}", output_file.display());
    }
    Ok(output_file)
}

pub fn parse_page_range(pages: &str, total: usize) -> Result<Vec<usize>> {
    let mut result = Vec::new();
    for part in pages.split(',') {
        let part = part.trim();
        if let Some((start, end)) = part.split_once('-') {
            let s: usize = start.trim().parse().context("Invalid page number")?;
            let e: usize = end.trim().parse().context("Invalid page number")?;
            if s < 1 || e > total || s > e {
                bail!("Page range {s}-{e} out of bounds (1-{total})");
            }
            for p in s..=e {
                result.push(p);
            }
        } else {
            let p: usize = part.parse().context("Invalid page number")?;
            if p < 1 || p > total {
                bail!("Page {p} out of bounds (1-{total})");
            }
            result.push(p);
        }
    }
    Ok(result)
}

pub fn ensure_output_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_page_range_single() {
        assert_eq!(parse_page_range("1", 5).unwrap(), vec![1]);
        assert_eq!(parse_page_range(" 2 ", 5).unwrap(), vec![2]);
        assert_eq!(parse_page_range("5", 5).unwrap(), vec![5]);
    }

    #[test]
    fn test_parse_page_range_multiple() {
        assert_eq!(parse_page_range("1,3,5", 5).unwrap(), vec![1, 3, 5]);
        assert_eq!(parse_page_range("1, 3 , 5", 5).unwrap(), vec![1, 3, 5]);
    }

    #[test]
    fn test_parse_page_range_range() {
        assert_eq!(parse_page_range("1-3", 5).unwrap(), vec![1, 2, 3]);
        assert_eq!(parse_page_range(" 2 - 4 ", 5).unwrap(), vec![2, 3, 4]);
        assert_eq!(parse_page_range("1-5", 5).unwrap(), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn test_parse_page_range_mixed() {
        assert_eq!(parse_page_range("1, 3-5, 7", 10).unwrap(), vec![1, 3, 4, 5, 7]);
    }

    #[test]
    fn test_parse_page_range_errors() {
        // Out of bounds single
        assert!(parse_page_range("6", 5).is_err());
        assert!(parse_page_range("0", 5).is_err());

        // Out of bounds range
        assert!(parse_page_range("1-6", 5).is_err());
        assert!(parse_page_range("0-3", 5).is_err());

        // Inverted range
        assert!(parse_page_range("5-1", 5).is_err());

        // Invalid format
        assert!(parse_page_range("a", 5).is_err());
        assert!(parse_page_range("1-a", 5).is_err());
        assert!(parse_page_range("a-5", 5).is_err());
        assert!(parse_page_range("1-2-3", 5).is_err());
        assert!(parse_page_range("-", 5).is_err());
        assert!(parse_page_range("1-", 5).is_err());
        assert!(parse_page_range("-5", 5).is_err());
    }
}
