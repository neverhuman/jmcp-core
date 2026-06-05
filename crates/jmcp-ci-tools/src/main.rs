use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

mod contract;
mod jankurai;
mod receipts;
mod util;

#[derive(Parser)]
#[command(author, version, about = "JMCP CI-local helper tools")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    ValidateJson {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    ContractDrift,
    ReleaseReadiness,
    CostBudget,
    MockCoverage {
        #[arg(long, default_value = "agent/coverage-sources.toml")]
        config: PathBuf,
        #[arg(long, default_value = "target/jankurai/coverage/mock-coverage.json")]
        out: PathBuf,
    },
    JankuraiSummary {
        input: PathBuf,
        output: PathBuf,
    },
    JankuraiRatchet {
        baseline: PathBuf,
        current: PathBuf,
    },
    ArtifactSupportReceipts {
        #[arg(long)]
        out_dir: PathBuf,
        #[arg(long)]
        entrypoint: String,
        #[arg(long)]
        sha: String,
        #[arg(long)]
        tree: String,
        #[arg(long)]
        generated_at: String,
        #[arg(long)]
        workers: u32,
    },
    TelemetryProbe {
        #[arg(long)]
        repo: String,
        #[arg(long)]
        sha: String,
        #[arg(long)]
        ring_percent: u8,
        #[arg(long)]
        slug: String,
        #[arg(long)]
        store_root: PathBuf,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Commands::ValidateJson { paths } => contract::validate_json(paths),
        Commands::ContractDrift => contract::contract_drift(),
        Commands::ReleaseReadiness => receipts::release_readiness(),
        Commands::CostBudget => receipts::cost_budget(),
        Commands::MockCoverage { config, out } => receipts::mock_coverage(&config, &out),
        Commands::JankuraiSummary { input, output } => jankurai::write_summary(&input, &output),
        Commands::JankuraiRatchet { baseline, current } => jankurai::compare(&baseline, &current),
        Commands::ArtifactSupportReceipts {
            out_dir,
            entrypoint,
            sha,
            tree,
            generated_at,
            workers,
        } => receipts::artifact_support_receipts(
            &out_dir,
            &entrypoint,
            &sha,
            &tree,
            &generated_at,
            workers,
        ),
        Commands::TelemetryProbe {
            repo,
            sha,
            ring_percent,
            slug,
            store_root,
        } => receipts::telemetry_probe(&repo, &sha, ring_percent, &slug, &store_root),
    }
}
