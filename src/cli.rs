use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::commands;

#[derive(Parser)]
#[command(
    name = "gg",
    version,
    about = "Google Sheets CLI for game dev workflows",
    long_about = "gg lets agents and developers pull Google Sheets as annotated TSV bundles,\n\
                  run local simulations, edit data, and push diffs back — with automatic\n\
                  backup snapshots before every push so you can always undo.",
    after_help = "EXAMPLES:\n  \
        gg auth login                              # authenticate with Google\n  \
        gg pull --id <SPREADSHEET_ID>              # pull sheet to local bundle\n  \
        gg eval --in mysheet/ --tab Balance        # evaluate formulas locally\n  \
        gg push --in mysheet/ --dry-run            # preview changes\n  \
        gg push --in mysheet/ --yes                # push changes (auto-snapshots)\n  \
        gg undo --in mysheet/                      # restore last snapshot"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// OAuth credential management (login, logout, status)
    #[command(
        after_help = "EXAMPLES:\n  \
            gg auth login     # open browser to authenticate with Google\n  \
            gg auth status    # check current authentication state\n  \
            gg auth logout    # remove stored credentials"
    )]
    Auth {
        #[command(subcommand)]
        action: AuthAction,
    },

    /// Fetch a Google Sheet into a local annotated TSV bundle
    #[command(
        after_help = "EXAMPLES:\n  \
            gg pull --id 1BxiMVs0XRA5nFMdKvBdBZjgmUUqptlbs74OgVE2upms\n  \
            gg pull --id 1Bxi... --out mysheet/\n  \
            gg pull --in mysheet/                  # re-pull existing bundle"
    )]
    Pull {
        /// Google Sheets spreadsheet ID
        #[arg(long)]
        id: Option<String>,

        /// Output directory for the bundle (default: derived from sheet title)
        #[arg(long)]
        out: Option<String>,

        /// Re-pull an existing bundle directory
        #[arg(long, alias = "in")]
        r#in: Option<String>,
    },

    /// Diff and push local changes to Google Sheets (auto-snapshots first)
    #[command(
        after_help = "EXAMPLES:\n  \
            gg push --in mysheet/ --dry-run        # preview what would change\n  \
            gg push --in mysheet/ --yes             # push without confirmation\n  \
            gg push --in mysheet/                   # push with confirmation prompt"
    )]
    Push {
        /// Bundle directory to push from
        #[arg(long, alias = "in")]
        r#in: String,

        /// Show what would be pushed without making changes
        #[arg(long)]
        dry_run: bool,

        /// Skip confirmation prompt
        #[arg(long)]
        yes: bool,
    },

    /// Restore a pre-push snapshot
    #[command(
        after_help = "EXAMPLES:\n  \
            gg undo --in mysheet/                  # restore last snapshot\n  \
            gg undo --in mysheet/ --list            # list available snapshots\n  \
            gg undo --in mysheet/ --snapshot 2026-04-14T10-30-00Z\n  \
            gg undo --in mysheet/ --dry-run         # show what would revert"
    )]
    Undo {
        /// Bundle directory
        #[arg(long, alias = "in")]
        r#in: String,

        /// List available snapshots
        #[arg(long)]
        list: bool,

        /// Specific snapshot timestamp to restore
        #[arg(long)]
        snapshot: Option<String>,

        /// Show what would be reverted without making changes
        #[arg(long)]
        dry_run: bool,
    },

    /// Show local changes vs last pull
    #[command(
        after_help = "EXAMPLES:\n  \
            gg diff --in mysheet/                   # show all changes\n  \
            gg diff --in mysheet/ --tab Balance     # show changes for one tab"
    )]
    Diff {
        /// Bundle directory
        #[arg(long, alias = "in")]
        r#in: String,

        /// Specific tab to diff
        #[arg(long)]
        tab: Option<String>,
    },

    /// Local formula evaluation and what-if analysis
    #[command(
        after_help = "EXAMPLES:\n  \
            gg eval --in mysheet/ --tab Balance --cells D3:D52\n  \
            gg eval --in mysheet/ --tab Balance --cells F3:F10 --set B3=15\n  \
            gg eval --in mysheet/ --tab Balance --what-if C3=1.2,C4=1.35 --watch F3:F10\n  \
            gg eval --in mysheet/ --tab Balance --what-if B3=15 --write"
    )]
    Eval {
        /// Bundle directory
        #[arg(long, alias = "in")]
        r#in: String,

        /// Tab name to evaluate
        #[arg(long)]
        tab: String,

        /// Cell range to evaluate (e.g., D3:D52)
        #[arg(long)]
        cells: Option<String>,

        /// Override a cell value (e.g., B3=15)
        #[arg(long)]
        set: Vec<String>,

        /// What-if overrides, comma-separated (e.g., C3=1.2,C4=1.35)
        #[arg(long)]
        what_if: Option<String>,

        /// Cell range to watch after what-if (e.g., F3:F10)
        #[arg(long)]
        watch: Option<String>,

        /// Write computed values back to TSV
        #[arg(long)]
        write: bool,
    },

    /// Export a tab to CSV or JSON for external tools
    #[command(
        after_help = "EXAMPLES:\n  \
            gg export --in mysheet/ --tab Balance --format csv --out balance.csv\n  \
            gg export --in mysheet/ --tab LootTable --format json --out loot.json"
    )]
    Export {
        /// Bundle directory
        #[arg(long, alias = "in")]
        r#in: String,

        /// Tab name to export
        #[arg(long)]
        tab: String,

        /// Output format
        #[arg(long, value_parser = ["csv", "json"])]
        format: String,

        /// Output file path
        #[arg(long)]
        out: String,
    },

    /// Import external data into a tab
    #[command(
        after_help = "EXAMPLES:\n  \
            gg import --into mysheet/ --tab SimResults --from sim_results.csv\n  \
            gg import --into mysheet/ --tab NewTab --from data.csv --create-if-missing"
    )]
    Import {
        /// Bundle directory
        #[arg(long)]
        into: String,

        /// Tab name to import into
        #[arg(long)]
        tab: String,

        /// Source file to import
        #[arg(long)]
        from: String,

        /// Create the tab if it doesn't exist
        #[arg(long)]
        create_if_missing: bool,
    },

    /// Auto-suggest semantic style rules from a pulled sheet
    #[command(subcommand)]
    Styles(StylesCommand),
}

#[derive(Subcommand)]
pub enum AuthAction {
    /// Open browser to authenticate with Google
    Login,
    /// Check current authentication state
    Status,
    /// Remove stored credentials
    Logout,
}

#[derive(Subcommand)]
pub enum StylesCommand {
    /// Detect and suggest semantic style mappings from sheet formatting
    #[command(
        after_help = "EXAMPLES:\n  \
            gg styles detect --in mysheet/          # analyze all tabs\n  \
            gg styles detect --in mysheet/ --tab Balance"
    )]
    Detect {
        /// Bundle directory
        #[arg(long, alias = "in")]
        r#in: String,

        /// Specific tab to analyze
        #[arg(long)]
        tab: Option<String>,
    },
}

pub async fn dispatch(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Auth { action } => match action {
            AuthAction::Login => commands::auth::login().await,
            AuthAction::Status => commands::auth::status().await,
            AuthAction::Logout => commands::auth::logout().await,
        },
        Command::Pull { id, out, r#in } => commands::pull::run(id, out, r#in).await,
        Command::Push {
            r#in,
            dry_run,
            yes,
        } => commands::push::run(r#in, dry_run, yes).await,
        Command::Undo {
            r#in,
            list,
            snapshot,
            dry_run,
        } => commands::undo::run(r#in, list, snapshot, dry_run).await,
        Command::Diff { r#in, tab } => commands::diff::run(r#in, tab),
        Command::Eval {
            r#in,
            tab,
            cells,
            set,
            what_if,
            watch,
            write,
        } => commands::eval::run(r#in, tab, cells, set, what_if, watch, write),
        Command::Export {
            r#in,
            tab,
            format,
            out,
        } => commands::export::run(r#in, tab, format, out),
        Command::Import {
            into,
            tab,
            from,
            create_if_missing,
        } => commands::import::run(into, tab, from, create_if_missing),
        Command::Styles(StylesCommand::Detect { r#in, tab }) => {
            commands::styles::detect(r#in, tab)
        }
    }
}
