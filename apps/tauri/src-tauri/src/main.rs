// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--mcp-stdio") {
        let mut port_opt: Option<u16> = None;
        for i in 0..args.len() {
            if args[i] == "--port" {
                if let Some(val) = args.get(i + 1) {
                    port_opt = val.parse::<u16>().ok();
                }
            } else if let Some(val) = args[i].strip_prefix("--port=") {
                port_opt = val.parse::<u16>().ok();
            }
        }
        let port = port_opt.unwrap_or_else(lan_mesh_tauri_lib::resolve_daemon_port);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to build tokio runtime for MCP stdio bridge");
        if let Err(e) = rt.block_on(mesh_daemon::run_mcp_stdio_bridge(port)) {
            eprintln!("[MCP_BRIDGE] Error: {}", e);
            std::process::exit(1);
        }
        return;
    }

    lan_mesh_tauri_lib::run();
}
