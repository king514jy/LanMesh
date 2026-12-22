use anyhow::Result;
use clap::Parser;
use mesh_daemon::{run_daemon, run_mcp_stdio_bridge, DaemonOptions};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "lan-mesh-daemon", version, about = "LAN Distributed Mesh & Edge Computing Daemon")]
struct Args {
    /// Port to listen on (default: 16850, fallbacks to 16849, then dynamic 0)
    #[arg(short, long, default_value_t = 16850)]
    port: u16,

    /// Host IP to bind (default: 0.0.0.0)
    #[arg(long, default_value = "0.0.0.0")]
    host: String,

    /// Data storage directory for SQLite catalog and cache (defaults to system AppData/LanMesh)
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Directories to share and index across LAN (can be repeated)
    #[arg(long = "share")]
    shares: Vec<String>,

    /// Friendly display name for this node in the mesh
    #[arg(long)]
    name: Option<String>,

    /// Enable compute worker role on this device
    #[arg(long, default_value_t = false)]
    enable_compute: bool,

    /// Disable automatic clipboard sync
    #[arg(long, default_value_t = false)]
    no_clipboard: bool,

    /// Run as lightweight MCP STDIO bridge forwarding JSON-RPC to the local running LanMesh daemon
    #[arg(long, default_value_t = false)]
    mcp_stdio: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    if args.mcp_stdio {
        return run_mcp_stdio_bridge(args.port).await;
    }

    let opts = DaemonOptions {
        port: args.port,
        host: args.host,
        data_dir: args.data_dir,
        shares: args.shares,
        name: args.name,
        enable_compute: args.enable_compute,
        no_clipboard: args.no_clipboard,
        embedded: false,
    };

    run_daemon(opts, None).await?;
    std::process::exit(0);
}
