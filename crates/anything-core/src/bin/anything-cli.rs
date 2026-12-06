use std::path::PathBuf;

use anything_core::{AnythingConfig, AnythingNode, FileSystemAdapter};
use anything_transfer::TransferPriority;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .init();

    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "help".into());
    let data_dir = std::env::var("ANYTHING_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| FileSystemAdapter::default_data_dir());

    let mut config = AnythingConfig::load_or_create(&data_dir)?;
    if let Ok(port_str) = std::env::var("ANYTHING_PORT") {
        if let Ok(port) = port_str.parse::<u16>() {
            config.listen_port = port;
        }
    }

    match command.as_str() {
        "daemon" | "receive" => {
            config.auto_accept_trusted = false;
            let node = AnythingNode::new(config)?;
            let addr = node.start().await?;
            let remote = node.create_remote_share(300).await?;
            println!("Anything daemon running on {addr}");
            println!("Device ID: {}", node.identity_summary().device_id);
            println!("Fingerprint: {}", node.identity_summary().fingerprint_short);
            println!("Pairing Code: {} (signaling registered: {})", remote.short_code, remote.registered_with_signaling);
            println!("QR Pairing URI:\n{}", remote.qr_uri);
            println!("Waiting for peers (type 'y' to accept incoming offers, 'n' to reject, Ctrl+C to exit)...");

            let mut events = node.subscribe_events();
            let (stdin_tx, mut stdin_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
            std::thread::spawn(move || {
                let stdin = std::io::stdin();
                let mut line = String::new();
                while stdin.read_line(&mut line).is_ok() {
                    let cmd = line.trim().to_ascii_lowercase();
                    if !cmd.is_empty() && stdin_tx.send(cmd).is_err() {
                        break;
                    }
                    line.clear();
                }
            });

            loop {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {
                        node.shutdown();
                        break;
                    }
                    Some(cmd) = stdin_rx.recv() => {
                        let reqs = node.list_incoming_requests();
                        for r in reqs {
                            if cmd == "y" || cmd == "yes" {
                                let _ = node.accept_incoming_transfer(r.transfer_id, None);
                                println!("Accepted transfer {}", r.transfer_id);
                            } else if cmd == "n" || cmd == "no" {
                                let _ = node.reject_incoming_transfer(r.transfer_id);
                                println!("Rejected transfer {}", r.transfer_id);
                            }
                        }
                    }
                    ev = events.recv() => {
                        match ev {
                            Ok(anything_core::CoreEvent::IncomingTransfer { request }) => {
                                println!(
                                    "Incoming transfer {} from {} ({} items, {} bytes, SAS {}). Type 'y' + Enter to accept or 'n' + Enter to reject:",
                                    request.transfer_id, request.sender_name, request.items.len(), request.total_bytes, request.sas_code
                                );
                            }
                            Ok(anything_core::CoreEvent::TransferUpdated { transfer }) => {
                                println!(
                                    "Transfer {} -> {:?} ({}/{})",
                                    transfer.transfer_id, transfer.state, transfer.transferred_bytes, transfer.total_bytes
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        "pair-uri" => {
            let node = AnythingNode::new(config)?;
            let addr = node.start().await?;
            let qr = node.create_pairing_qr(300)?;
            println!("Listening: {addr}");
            println!("Short code: {}", qr.payload.short_code);
            println!("{}", qr.qr_uri);
            node.shutdown();
        }
        "send" => {
            let target = args
                .next()
                .ok_or_else(|| anyhow::anyhow!("usage: anything-cli send <pairing_uri_or_short_code> <file_or_dir>..."))?;
            let paths: Vec<PathBuf> = args.map(PathBuf::from).collect();
            if paths.is_empty() {
                anyhow::bail!("provide at least one file or folder path to send");
            }
            config.listen_port = 0;
            let node = AnythingNode::new(config)?;
            node.start().await?;
            let peer = node.pair_with_remote_code(&target).await?;
            println!("Paired with {} ({})", peer.display_name, peer.device_id);
            let ids = node
                .send_files(vec![peer.device_id], paths, TransferPriority::Normal)
                .await?;
            println!("Queued transfer {:?}", ids);
            let mut events = node.subscribe_events();
            while let Ok(ev) = events.recv().await {
                if let anything_core::CoreEvent::TransferUpdated { transfer } = ev {
                    if transfer.transfer_id == ids[0] {
                        println!(
                            "State: {:?} ({}/{})",
                            transfer.state, transfer.transferred_bytes, transfer.total_bytes
                        );
                        if matches!(
                            transfer.state,
                            anything_transfer::TransferState::Completed
                                | anything_transfer::TransferState::Failed
                                | anything_transfer::TransferState::Canceled
                                | anything_transfer::TransferState::Rejected
                        ) {
                            break;
                        }
                    }
                }
            }
            node.shutdown();
        }
        "diagnostics" => {
            let node = AnythingNode::new(config)?;
            let json = serde_json::to_string_pretty(&node.diagnostics())?;
            println!("{json}");
        }
        _ => {
            println!("Anything CLI — Universal Local-First & Remote-Ready Sharing Engine");
            println!("Commands:");
            println!("  daemon                  Start encrypted listener + discovery + QR pairing + interactive accept");
            println!("  pair-uri                Print ephemeral pairing URI and exit");
            println!("  send <uri|code> <path>  Pair via QR URI or signaling short code and send files/folders");
            println!("  diagnostics             Print sanitized engine diagnostics JSON");
        }
    }

    Ok(())
}
