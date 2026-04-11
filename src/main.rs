mod pdf;
mod xlsx;
mod pptx;
mod docx;
mod util;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "ratchet", version, about = "Lightweight document processing CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// PDF operations: merge, split, rotate, extract, create, watermark, encrypt, metadata
    Pdf {
        #[command(subcommand)]
        action: pdf::PdfAction,
    },
    /// XLSX operations: read, create, edit, info
    Xlsx {
        #[command(subcommand)]
        action: xlsx::XlsxAction,
    },
    /// PPTX operations: read, unpack, pack, info
    Pptx {
        #[command(subcommand)]
        action: pptx::PptxAction,
    },
    /// DOCX operations: read, unpack, pack, validate, info
    Docx {
        #[command(subcommand)]
        action: docx::DocxAction,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Pdf { action } => pdf::run(action),
        Commands::Xlsx { action } => xlsx::run(action),
        Commands::Pptx { action } => pptx::run(action),
        Commands::Docx { action } => docx::run(action),
    }
}
