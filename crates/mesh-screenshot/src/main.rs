use anyhow::Result;
use tracing::{info, Level};
use tracing_subscriber::FmtSubscriber;

fn main() -> Result<()> {
    let subscriber = FmtSubscriber::builder()
        .with_max_level(Level::INFO)
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);

    info!("=== LanMesh Native Screenshot & Annotation Tool ===");

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--now" || arg == "-n") {
        info!("Directly triggering instant screenshot...");
        mesh_screenshot::trigger_screenshot()?;
        return Ok(());
    }

    info!("Starting in background daemon mode (Standby memory: <8MB)...");
    let _listener = mesh_screenshot::start_global_hotkey(Some("Ctrl+Alt+A"))?;
    info!("Press [Ctrl + Alt + A] anytime to trigger screenshot!");

    // 维持常驻后台
    loop {
        std::thread::park();
    }
}
