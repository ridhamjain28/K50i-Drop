#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use k50i_drop::server::start_server;
use k50i_drop::state::AppState;
use k50i_drop::storage::default_data_dir;
use k50i_drop::ui::K50iDesktopApp;
use std::sync::Arc;

fn attach_parent_console_if_available() {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    attach_parent_console_if_available();

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(3456);

    let data_dir = default_data_dir();
    let app_state = AppState::new(data_dir, port)?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let bind_addr = format!("0.0.0.0:{}", port);
    let server_err = runtime.block_on(async {
        match start_server(Arc::clone(&app_state), &bind_addr).await {
            Ok((actual_port, _handle)) => {
                let snap = app_state.host_snapshot();
                println!("K50i Drop native server listening on http://0.0.0.0:{}", actual_port);
                println!("Pairing PIN: {} | Inbox: {}", snap.pin, snap.inbox_dir);
                None
            }
            Err(err) => {
                let msg = format!("Could not bind {}: {}", bind_addr, err);
                eprintln!("{}", msg);
                Some(msg)
            }
        }
    });

    if std::env::args().any(|a| a == "--headless") {
        app_state.set_desktop_host_online(true);
        runtime.block_on(async {
            let _ = tokio::signal::ctrl_c().await;
        });
        return Ok(());
    }

    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("K50i Drop — Native Windows AirDrop")
            .with_transparent(true)
            .with_inner_size([1160.0, 760.0])
            .with_min_inner_size([620.0, 520.0]),
        ..Default::default()
    };

    let state_for_ui = Arc::clone(&app_state);
    eframe::run_native(
        "K50i Drop",
        native_options,
        Box::new(move |cc| Ok(Box::new(K50iDesktopApp::new(cc, state_for_ui, server_err)))),
    )
    .map_err(|e| format!("Failed to start native GUI: {}", e))?;

    Ok(())
}
