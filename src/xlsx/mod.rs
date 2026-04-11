use clap::Subcommand;

#[derive(Subcommand)]
pub enum XlsxAction {}

pub fn run(_action: XlsxAction) -> anyhow::Result<()> {
    anyhow::bail!("XLSX support not yet implemented")
}
