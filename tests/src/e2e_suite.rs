use std::fs;
use std::time::{Duration, Instant};

use tokio::io::duplex;
use tokio::sync::watch;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use futures_util::{SinkExt, StreamExt};
use uuid::Uuid;

use anything_core::{AnythingConfig, AnythingNode, CoreEvent, RemoteBrowseGate};
use anything_protocol::{
    parse_pairing_uri, ConflictPolicy, ControlMessage, TransferItemMeta,
};
use anything_relay::{start_relay_server, RelayConfig};
use anything_security::{
    client_handshake, server_handshake, DeviceIdentity, HandshakeConfig, PairingTokenManager,
    TrustStore,
};
use anything_signaling::{start_signaling_server, RateLimitConfig, SignalingMessage};
use anything_transfer::{
    prepare_offer_items, receive_transfer_session, send_transfer_session, TransferControlSignal,
    TransferError, TransferPriority, TransferRecoveryStore, TransferState, VerifiedChunkBitset,
    TransferCheckpoint,
};
use anything_transport::{ConnectionCandidate, ConnectionManager, ConnectionTier};
use anything_device::{DeviceManager};

fn test_config(dir: &std::path::Path, name: &str) -> AnythingConfig {
    let mut cfg = AnythingConfig::default_for_data_dir(dir.join("data"));
    cfg.device_name = name.to_string();
    cfg.download_dir = dir.join("downloads");
    cfg.listen_port = 0; // ephemeral port
    cfg.enable_mdns = false; // deterministic loopback tests without multicast noise
    cfg.enable_udp_beacon = false;
    cfg
}

#[tokio::test]
async fn e2e_qr_pairing_folder_transfer_and_history() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let src_root = tempfile::tempdir().unwrap();

    // Build nested folder with multiple files + empty file.
    let bundle = src_root.path().join("ProjectBundle");
    fs::create_dir_all(bundle.join("nested/deep")).unwrap();
    let content_1 = b"Hello Anything ecosystem!".repeat(2048);
    let content_2 = vec![0x5Au8; 700 * 1024];
    fs::write(bundle.join("readme.txt"), &content_1).unwrap();
    fs::write(bundle.join("nested/deep/media.bin"), &content_2).unwrap();
    fs::write(bundle.join("empty.dat"), b"").unwrap();

    let node_a = AnythingNode::new(test_config(dir_a.path(), "Sender-Win")).unwrap();
    let node_b = AnythingNode::new(test_config(dir_b.path(), "Receiver-Android")).unwrap();

    let addr_b = node_b.start().await.unwrap();
    let _addr_a = node_a.start().await.unwrap();

    let mut qr = node_b.create_pairing_qr(120).unwrap();
    qr.payload.addrs = vec![format!("127.0.0.1:{}", addr_b.port())];
    let uri = anything_protocol::render_pairing_uri(&qr.payload).unwrap();

    let paired_b = node_a.pair_with_uri(&uri).unwrap();
    assert_eq!(paired_b.device_id, node_b.identity_summary().device_id);

    let mut events_b = node_b.subscribe_events();
    let mut events_a = node_a.subscribe_events();

    let ids = node_a
        .send_files(
            vec![paired_b.device_id.clone()],
            vec![bundle],
            TransferPriority::High,
        )
        .await
        .unwrap();
    assert_eq!(ids.len(), 1);
    let transfer_id = ids[0];

    // Wait for incoming offer on node_b and accept it explicitly.
    let req = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::IncomingTransfer { request }) = events_b.recv().await {
                return request;
            }
        }
    })
    .await
    .expect("receiver timed out waiting for incoming request");
    assert_eq!(req.items.len(), 3);
    assert_eq!(req.transfer_id, transfer_id);

    node_b.accept_incoming_transfer(req.transfer_id, None).unwrap();

    // Wait for completion on both sides.
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(CoreEvent::TransferUpdated { transfer }) = events_a.recv().await {
                if transfer.transfer_id == transfer_id && transfer.state == TransferState::Completed {
                    break;
                }
            }
        }
    })
    .await
    .expect("sender timed out waiting for completion");

    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(CoreEvent::TransferUpdated { transfer }) = events_b.recv().await {
                if transfer.transfer_id == transfer_id && transfer.state == TransferState::Completed {
                    break;
                }
            }
        }
    })
    .await
    .expect("receiver timed out waiting for completion");

    let dl = dir_b.path().join("downloads").join("ProjectBundle");
    assert_eq!(fs::read(dl.join("readme.txt")).unwrap(), content_1);
    assert_eq!(fs::read(dl.join("nested/deep/media.bin")).unwrap(), content_2);
    assert_eq!(fs::read(dl.join("empty.dat")).unwrap(), b"");

    assert_eq!(node_a.list_history().len(), 1);
    assert_eq!(node_b.list_history().len(), 1);

    node_a.shutdown();
    node_b.shutdown();
}

#[tokio::test]
async fn e2e_broadcast_multi_device_and_clipboard_permissions() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let dir_c = tempfile::tempdir().unwrap();
    let src_dir = tempfile::tempdir().unwrap();

    let file = src_dir.path().join("deck.pdf");
    let data = b"%PDF-1.7 test deck payload".repeat(512);
    fs::write(&file, &data).unwrap();

    let node_a = AnythingNode::new(test_config(dir_a.path(), "Broadcaster")).unwrap();
    let node_b = AnythingNode::new(test_config(dir_b.path(), "Peer-B")).unwrap();
    let node_c = AnythingNode::new(test_config(dir_c.path(), "Peer-C")).unwrap();

    let _ = node_a.start().await.unwrap();
    let addr_b = node_b.start().await.unwrap();
    let addr_c = node_c.start().await.unwrap();

    let mut qr_b = node_b.create_pairing_qr(120).unwrap();
    qr_b.payload.addrs = vec![format!("127.0.0.1:{}", addr_b.port())];
    let uri_b = anything_protocol::render_pairing_uri(&qr_b.payload).unwrap();
    let dev_b = node_a.pair_with_uri(&uri_b).unwrap();

    let mut qr_c = node_c.create_pairing_qr(120).unwrap();
    qr_c.payload.addrs = vec![format!("127.0.0.1:{}", addr_c.port())];
    let uri_c = anything_protocol::render_pairing_uri(&qr_c.payload).unwrap();
    let dev_c = node_a.pair_with_uri(&uri_c).unwrap();

    // Clipboard push must be denied until peer grants clipboard permission.
    let denied = node_a
        .send_clipboard(&dev_b.device_id, "https://anything.example".into())
        .await;
    assert!(denied.is_err());

    // Now node_b enables clipboard permission for node_a (after pairing established trust).
    node_b
        .update_device_trust_permissions(
            &node_a.identity_summary().device_id,
            None,
            Some(true),
            None,
        )
        .unwrap();
    let clip = node_a
        .send_clipboard(&dev_b.device_id, "https://anything.example".into())
        .await
        .expect("clipboard should succeed when granted");
    assert_eq!(clip.text, "https://anything.example");
    assert_eq!(node_b.list_clipboard().len(), 1);

    // Broadcast transfer to both Peer-B and Peer-C concurrently.
    let mut ev_b = node_b.subscribe_events();
    let mut ev_c = node_c.subscribe_events();
    let tx_ids = node_a
        .send_files(
            vec![dev_b.device_id, dev_c.device_id],
            vec![file],
            TransferPriority::Normal,
        )
        .await
        .unwrap();
    assert_eq!(tx_ids.len(), 2);

    let (req_b, req_c) = tokio::join!(
        async {
            loop {
                if let Ok(CoreEvent::IncomingTransfer { request }) = ev_b.recv().await {
                    return request;
                }
            }
        },
        async {
            loop {
                if let Ok(CoreEvent::IncomingTransfer { request }) = ev_c.recv().await {
                    return request;
                }
            }
        }
    );

    node_b.accept_incoming_transfer(req_b.transfer_id, None).unwrap();
    node_c.accept_incoming_transfer(req_c.transfer_id, None).unwrap();

    tokio::time::timeout(Duration::from_secs(10), async {
        let mut b_done = false;
        let mut c_done = false;
        while !(b_done && c_done) {
            tokio::select! {
                res = ev_b.recv(), if !b_done => {
                    if let Ok(CoreEvent::TransferUpdated { transfer }) = res {
                        if transfer.transfer_id == tx_ids[0] && transfer.state == TransferState::Completed {
                            b_done = true;
                        }
                    }
                }
                res = ev_c.recv(), if !c_done => {
                    if let Ok(CoreEvent::TransferUpdated { transfer }) = res {
                        if transfer.transfer_id == tx_ids[1] && transfer.state == TransferState::Completed {
                            c_done = true;
                        }
                    }
                }
            }
        }
    })
    .await
    .expect("broadcast completion timed out");

    assert_eq!(fs::read(dir_b.path().join("downloads/deck.pdf")).unwrap(), data);
    assert_eq!(fs::read(dir_c.path().join("downloads/deck.pdf")).unwrap(), data);

    node_a.shutdown();
    node_b.shutdown();
    node_c.shutdown();
}

#[tokio::test]
async fn e2e_resumable_transfer_skips_verified_chunks() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let stg_dir = tempfile::tempdir().unwrap();

    let chunk_size = 64 * 1024usize;
    let total_size = 10 * chunk_size; // 10 chunks = 640 KiB
    let payload: Vec<u8> = (0..total_size).map(|i| ((i * 31) % 251) as u8).collect();
    let src_path = src_dir.path().join("movie_clip.mp4");
    fs::write(&src_path, &payload).unwrap();

    let tid = Uuid::new_v4();
    let offer = prepare_offer_items(tid, &[src_path], chunk_size)
        .await
        .unwrap();
    let recovery = TransferRecoveryStore::new(stg_dir.path()).unwrap();

    // Simulate a crash after the first 6 chunks were written & verified on receiver!
    let part_path = recovery.part_file_path(tid, 0);
    let mut partial = vec![0u8; total_size];
    partial[..6 * chunk_size].copy_from_slice(&payload[..6 * chunk_size]);
    fs::write(&part_path, &partial).unwrap();

    let mut bs = VerifiedChunkBitset::new(10);
    for c in 0..6 {
        bs.mark_verified(c);
    }
    let mut ckpt = TransferCheckpoint {
        transfer_id: tid,
        item_index: 0,
        relative_path: "movie_clip.mp4".into(),
        part_file_path: part_path,
        final_destination_path: dst_dir.path().join("movie_clip.mp4"),
        size_bytes: total_size as u64,
        chunk_size: chunk_size as u32,
        chunk_count: 10,
        expected_blake3_hex: offer.items[0].meta.blake3_hex.clone(),
        bitset: bs,
        updated_unix_ms: 0,
    };
    recovery.save(&mut ckpt).unwrap();

    let s_id = DeviceIdentity::generate();
    let r_id = DeviceIdentity::generate();
    let pairing = PairingTokenManager::new();
    let trust = TrustStore::in_memory();
    let (c_stream, s_stream) = duplex(128 * 1024);
    let (cli_sess, srv_sess) = tokio::join!(
        client_handshake(c_stream, &s_id, &trust, HandshakeConfig::default()),
        server_handshake(s_stream, &r_id, &pairing, &trust, HandshakeConfig::default()),
    );
    let (_tx_s, rx_s) = watch::channel(TransferControlSignal::Run);
    let (_tx_r, rx_r) = watch::channel(TransferControlSignal::Run);

    let (send_out, recv_out) = tokio::join!(
        send_transfer_session(
            cli_sess.unwrap(),
            s_id.device_id(),
            "S",
            &offer,
            true,
            ConflictPolicy::Overwrite,
            rx_s,
            None
        ),
        receive_transfer_session(
            srv_sess.unwrap(),
            dst_dir.path(),
            &recovery,
            rx_r,
            None,
            |_| async { true }
        )
    );

    let s_out = send_out.unwrap();
    let r_out = recv_out.unwrap();

    // Only remaining 4 chunks (256 KiB) should have been transferred!
    assert_eq!(s_out.resumed_bytes, (6 * chunk_size) as u64);
    assert_eq!(s_out.transferred_bytes, (4 * chunk_size) as u64);
    assert_eq!(r_out.resumed_bytes, (6 * chunk_size) as u64);
    assert_eq!(r_out.transferred_bytes, (4 * chunk_size) as u64);
    assert_eq!(fs::read(&r_out.saved_files[0]).unwrap(), payload);
}

#[tokio::test]
async fn e2e_connection_fallback_to_encrypted_relay_and_signaling_rate_limit() {
    let (relay_addr, relay_handle) = start_relay_server("127.0.0.1:0", RelayConfig::default())
        .await
        .unwrap();
    let relay_url = format!("ws://{relay_addr}");
    let room_id = format!("room-{}", Uuid::new_v4());

    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let node_a = AnythingNode::new(test_config(dir_a.path(), "Relay-Initiator")).unwrap();
    let node_b = AnythingNode::new(test_config(dir_b.path(), "Relay-Responder")).unwrap();

    let relay_url_b = relay_url.clone();
    let room_b = room_id.clone();
    let node_b_clone = node_b.clone();
    let responder_task = tokio::spawn(async move {
        node_b_clone.accept_via_relay(&relay_url_b, &room_b).await
    });

    // Give responder brief time to register room on relay.
    tokio::time::sleep(Duration::from_millis(80)).await;

    let id_a = DeviceIdentity::generate();
    let trust_a = TrustStore::in_memory();
    let mgr_a = DeviceManager::new(id_a.device_id(), trust_a.clone());
    let conn_mgr = ConnectionManager::new(id_a.clone(), trust_a, mgr_a)
        .with_timeout(Duration::from_millis(400));

    // Direct LAN port 1 is unreachable -> must fall back cleanly to TurnRelay!
    let candidates = vec![
        ConnectionCandidate {
            tier: ConnectionTier::DirectLan,
            target: "127.0.0.1:1".into(),
            relay_room_id: None,
        },
        ConnectionCandidate {
            tier: ConnectionTier::TurnRelay,
            target: relay_url,
            relay_room_id: Some(room_id),
        },
    ];
    let link = conn_mgr
        .connect_candidates(
            &node_b.identity_summary().device_id,
            &candidates,
            HandshakeConfig::default(),
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("should fall back to TurnRelay");

    assert_eq!(link.diagnostics.active_tier, ConnectionTier::TurnRelay);
    assert_eq!(link.diagnostics.attempts.len(), 2);
    assert!(!link.diagnostics.attempts[0].succeeded);
    assert!(link.diagnostics.attempts[1].succeeded);
    drop(link);
    let _ = responder_task.await;
    relay_handle.abort();

    // Test Signaling server room & rate limiting.
    let (sig_addr, sig_handle) = start_signaling_server(
        "127.0.0.1:0",
        RateLimitConfig {
            max_requests_per_window: 3,
            window: Duration::from_secs(10),
            max_rooms: 100,
        },
    )
    .await
    .unwrap();
    let (mut ws, _) = connect_async(format!("ws://{sig_addr}")).await.unwrap();
    for i in 0..4 {
        let msg = serde_json::to_string(&SignalingMessage::LookupCode {
            code: format!("ANY-000{i}-TEST"),
        })
        .unwrap();
        ws.send(Message::Text(msg.into())).await.unwrap();
    }
    let mut saw_rate_limit = false;
    for _ in 0..4 {
        if let Some(Ok(Message::Text(txt))) = ws.next().await {
            if let Ok(SignalingMessage::RateLimited { .. }) = serde_json::from_str(&txt) {
                saw_rate_limit = true;
            }
        }
    }
    assert!(saw_rate_limit, "signaling must enforce per-IP rate limiting");
    sig_handle.abort();
    drop(node_a);
}

#[tokio::test]
async fn security_adversarial_attacks_rejected() {
    let dst_dir = tempfile::tempdir().unwrap();
    let stg_dir = tempfile::tempdir().unwrap();
    let recovery = TransferRecoveryStore::new(stg_dir.path()).unwrap();

    // 1. Path traversal offer must be rejected BEFORE user approval or disk write.
    let (c_stream, s_stream) = duplex(64 * 1024);
    let id_a = DeviceIdentity::generate();
    let id_b = DeviceIdentity::generate();
    let pairing = PairingTokenManager::new();
    let trust_tmp = TrustStore::in_memory();
    let (cli, srv) = tokio::join!(
        client_handshake(c_stream, &id_a, &trust_tmp, HandshakeConfig::default()),
        server_handshake(s_stream, &id_b, &pairing, &trust_tmp, HandshakeConfig::default()),
    );
    let mut cli = cli.unwrap();
    let srv = srv.unwrap();

    let evil_tid = Uuid::new_v4();
    let evil_offer = ControlMessage::TransferOffer {
        transfer_id: evil_tid,
        sender_device_id: id_a.device_id().into(),
        sender_name: "Evil".into(),
        items: vec![TransferItemMeta {
            item_index: 0,
            relative_path: "../../escaped.txt".into(),
            size_bytes: 10,
            chunk_size: 65536,
            chunk_count: 1,
            blake3_hex: "00".repeat(32),
            mime_type: "text/plain".into(),
            modified_unix_ms: 0,
        }],
        total_bytes: 10,
        requires_acceptance: true,
        conflict_policy: ConflictPolicy::Overwrite,
    };

    let (_, rx_ctl) = watch::channel(TransferControlSignal::Run);
    let recv_fut = receive_transfer_session(srv, dst_dir.path(), &recovery, rx_ctl, None, |_| async { true });
    let send_fut = cli.send_control(&evil_offer);
    let (_, recv_res) = tokio::join!(send_fut, recv_fut);
    assert!(recv_res.is_err(), "path traversal offer must fail");

    // 2. Key mismatch (impersonation) detection in TrustStore.
    let real_id = DeviceIdentity::generate();
    let trust_file = dst_dir.path().join("mismatch_trust.json");
    let spoofed = serde_json::json!({
        "version": 1,
        "devices": [{
            "device_id": real_id.device_id(),
            "ed25519_pk_hex": "00".repeat(32),
            "display_name": "Real",
            "platform": "windows",
            "trusted_at_unix_ms": 1,
            "last_connected_unix_ms": null,
            "auto_accept_transfers": false,
            "allow_clipboard": false,
            "allow_remote_browse": false
        }]
    });
    fs::write(&trust_file, serde_json::to_string(&spoofed).unwrap()).unwrap();
    let loaded_trust = TrustStore::load_or_create(&trust_file).unwrap();
    assert!(matches!(
        loaded_trust.verify_peer(&real_id.public_key_bytes()),
        anything_security::PeerTrustStatus::KeyMismatch { .. }
    ));

    // 3. Corrupted chunk BLAKE3 rejected cleanly.
    let src_dir = tempfile::tempdir().unwrap();
    let p = src_dir.path().join("good.bin");
    fs::write(&p, vec![1u8; 70_000]).unwrap();
    let tid2 = Uuid::new_v4();
    let offer2 = prepare_offer_items(tid2, &[p], 65_536).await.unwrap();
    let (c2, s2) = duplex(128 * 1024);
    let (c2_s, s2_s) = tokio::join!(
        client_handshake(c2, &id_a, &trust_tmp, HandshakeConfig::default()),
        server_handshake(s2, &id_b, &pairing, &trust_tmp, HandshakeConfig::default()),
    );
    let mut c2_s = c2_s.unwrap();
    let s2_s = s2_s.unwrap();
    let (_, rx2) = watch::channel(TransferControlSignal::Run);
    let recv2 = receive_transfer_session(s2_s, dst_dir.path(), &recovery, rx2, None, |_| async { true });
    let tamper_send = async move {
        c2_s.send_control(&ControlMessage::TransferOffer {
            transfer_id: tid2,
            sender_device_id: id_a.device_id().into(),
            sender_name: "A".into(),
            items: vec![offer2.items[0].meta.clone()],
            total_bytes: offer2.total_bytes,
            requires_acceptance: true,
            conflict_policy: ConflictPolicy::Overwrite,
        })
        .await
        .unwrap();
        let _ = c2_s.recv_packet().await.unwrap(); // TransferAccept
        c2_s.send_chunk(&anything_protocol::ChunkFrame {
            transfer_id: *tid2.as_bytes(),
            item_index: 0,
            chunk_index: 0,
            blake3_hash: [0xFF; 32], // tampered hash
            data: bytes::Bytes::from(vec![1u8; 65_536]),
        })
        .await
        .unwrap();
    };
    let (_, r2) = tokio::join!(tamper_send, recv2);
    assert!(matches!(r2, Err(TransferError::IntegrityFailed(_))));

    // 4. Remote browsing disabled by default.
    let gate = RemoteBrowseGate::disabled();
    assert!(gate.check_access(true, dst_dir.path()).is_err());

    // 5. Expired pairing URI rejected by AnythingNode.
    let node_dir = tempfile::tempdir().unwrap();
    let node = AnythingNode::new(test_config(node_dir.path(), "Victim")).unwrap();
    let mut qr = node.create_pairing_qr(30).unwrap();
    qr.payload.expires_at_unix_ms = 1_000; // long expired
    let expired_uri = anything_protocol::render_pairing_uri(&qr.payload).unwrap();
    assert!(parse_pairing_uri(&expired_uri).is_ok());
    assert!(node.pair_with_uri(&expired_uri).is_err());
}

#[tokio::test]
async fn stress_64mb_streaming_and_120_files_burst() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let stg_dir = tempfile::tempdir().unwrap();

    // 1. 64 MiB single-file streaming benchmark (verifies bounded-memory throughput).
    let large_path = src_dir.path().join("large_64mb.bin");
    {
        use std::io::Write;
        let mut f = fs::File::create(&large_path).unwrap();
        let block = vec![0xA5u8; 1024 * 1024];
        for _ in 0..64 {
            f.write_all(&block).unwrap();
        }
    }

    let tid = Uuid::new_v4();
    let offer = prepare_offer_items(tid, &[large_path], 1024 * 1024)
        .await
        .unwrap();
    let recovery = TransferRecoveryStore::new(stg_dir.path()).unwrap();
    let (c_stream, s_stream) = duplex(2 * 1024 * 1024);
    let id_a = DeviceIdentity::generate();
    let id_b = DeviceIdentity::generate();
    let pairing = PairingTokenManager::new();
    let trust_tmp = TrustStore::in_memory();
    let (cli, srv) = tokio::join!(
        client_handshake(c_stream, &id_a, &trust_tmp, HandshakeConfig::default()),
        server_handshake(s_stream, &id_b, &pairing, &trust_tmp, HandshakeConfig::default()),
    );
    let (_txs, rxs) = watch::channel(TransferControlSignal::Run);
    let (_txr, rxr) = watch::channel(TransferControlSignal::Run);

    let t0 = Instant::now();
    let (s_out, r_out) = tokio::join!(
        send_transfer_session(cli.unwrap(), id_a.device_id(), "Bench", &offer, true, ConflictPolicy::Overwrite, rxs, None),
        receive_transfer_session(srv.unwrap(), dst_dir.path(), &recovery, rxr, None, |_| async { true }),
    );
    let elapsed = t0.elapsed();
    let s_out = s_out.unwrap();
    let r_out = r_out.unwrap();
    assert_eq!(s_out.total_bytes, 64 * 1024 * 1024);
    assert_eq!(fs::metadata(&r_out.saved_files[0]).unwrap().len(), 64 * 1024 * 1024);
    let mbps = (64.0 / elapsed.as_secs_f64()).max(0.1);
    println!("BENCHMARK 64MiB encrypted streaming: {:?} ({:.1} MiB/s)", elapsed, mbps);

    // 2. 120-file folder burst transfer.
    let burst_dir = src_dir.path().join("burst120");
    fs::create_dir_all(&burst_dir).unwrap();
    for i in 0..120 {
        fs::write(burst_dir.join(format!("item_{i:03}.txt")), format!("payload #{i}")).unwrap();
    }
    let tid_b = Uuid::new_v4();
    let offer_b = prepare_offer_items(tid_b, &[burst_dir], 65_536).await.unwrap();
    assert_eq!(offer_b.items.len(), 120);

    let (c2, s2) = duplex(512 * 1024);
    let (cli2, srv2) = tokio::join!(
        client_handshake(c2, &id_a, &trust_tmp, HandshakeConfig::default()),
        server_handshake(s2, &id_b, &pairing, &trust_tmp, HandshakeConfig::default()),
    );
    let (_txs2, rxs2) = watch::channel(TransferControlSignal::Run);
    let (_txr2, rxr2) = watch::channel(TransferControlSignal::Run);
    let (s_b, r_b) = tokio::join!(
        send_transfer_session(cli2.unwrap(), id_a.device_id(), "Bench", &offer_b, true, ConflictPolicy::Overwrite, rxs2, None),
        receive_transfer_session(srv2.unwrap(), dst_dir.path(), &recovery, rxr2, None, |_| async { true }),
    );
    s_b.unwrap();
    assert_eq!(r_b.unwrap().saved_files.len(), 120);
}

#[tokio::test]
async fn failure_rejection_pause_resume_and_cancel() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let src_dir = tempfile::tempdir().unwrap();

    // 1. Transfer rejection test: receiver rejects -> zero files created in download_dir.
    let f_rej = src_dir.path().join("unwanted.bin");
    fs::write(&f_rej, vec![42u8; 128 * 1024]).unwrap();

    let node_a = AnythingNode::new(test_config(dir_a.path(), "Sender-Reject")).unwrap();
    let node_b = AnythingNode::new(test_config(dir_b.path(), "Receiver-Reject")).unwrap();
    let _ = node_a.start().await.unwrap();
    let addr_b = node_b.start().await.unwrap();

    let mut qr_b = node_b.create_pairing_qr(120).unwrap();
    qr_b.payload.addrs = vec![format!("127.0.0.1:{}", addr_b.port())];
    let uri_b = anything_protocol::render_pairing_uri(&qr_b.payload).unwrap();
    let peer_b = node_a.pair_with_uri(&uri_b).unwrap();

    let mut ev_a = node_a.subscribe_events();
    let mut ev_b = node_b.subscribe_events();
    let ids = node_a
        .send_files(vec![peer_b.device_id.clone()], vec![f_rej], TransferPriority::Normal)
        .await
        .unwrap();

    let req = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::IncomingTransfer { request }) = ev_b.recv().await {
                return request;
            }
        }
    })
    .await
    .unwrap();
    node_b.reject_incoming_transfer(req.transfer_id).unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::TransferUpdated { transfer }) = ev_a.recv().await {
                if transfer.transfer_id == ids[0] && transfer.state == TransferState::Rejected {
                    break;
                }
            }
        }
    })
    .await
    .unwrap();
    assert!(!dir_b.path().join("downloads/unwanted.bin").exists());

    // 2. Live Pause + Resume (retaining verified chunks) + Cancel test.
    let f_big = src_dir.path().join("pausable_8mb.bin");
    let big_data: Vec<u8> = (0..(8 * 1024 * 1024)).map(|i| (i % 199) as u8).collect();
    fs::write(&f_big, &big_data).unwrap();

    let tid_p = Uuid::new_v4();
    let offer_p = prepare_offer_items(tid_p, &[f_big], 128 * 1024).await.unwrap();
    let recovery = TransferRecoveryStore::new(dir_b.path().join("stg_pause")).unwrap();
    let (c_stream, s_stream) = duplex(128 * 1024);
    let id_s = DeviceIdentity::generate();
    let id_r = DeviceIdentity::generate();
    let pairing = PairingTokenManager::new();
    let trust = TrustStore::in_memory();
    let (cli, srv) = tokio::join!(
        client_handshake(c_stream, &id_s, &trust, HandshakeConfig::default()),
        server_handshake(s_stream, &id_r, &pairing, &trust, HandshakeConfig::default()),
    );

    let (tx_sig_s, rx_sig_s) = watch::channel(TransferControlSignal::Run);
    let (_tx_sig_r, rx_sig_r) = watch::channel(TransferControlSignal::Run);
    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel();

    let pause_trigger = tokio::spawn(async move {
        while let Some(ev) = ev_rx.recv().await {
            if let anything_transfer::TransferEvent::Progress(p) = ev {
                if p.bytes_transferred >= 1024 * 1024 {
                    let _ = tx_sig_s.send(TransferControlSignal::Pause);
                    break;
                }
            }
        }
    });

    let dl_pause = dir_b.path().join("dl_pause");
    let (s_res, r_res) = tokio::join!(
        send_transfer_session(cli.unwrap(), id_s.device_id(), "S", &offer_p, true, ConflictPolicy::Overwrite, rx_sig_s, Some(ev_tx)),
        receive_transfer_session(srv.unwrap(), &dl_pause, &recovery, rx_sig_r, None, |_| async { true }),
    );
    let _ = pause_trigger.await;
    assert!(matches!(s_res, Err(TransferError::Paused)));
    assert!(matches!(r_res, Err(TransferError::Paused)));

    // Checkpoint must exist and have > 0 verified bytes!
    let pending = recovery.list_pending_checkpoints();
    assert_eq!(pending.len(), 1);
    assert!(pending[0].bitset.verified_bytes(offer_p.total_bytes, 128 * 1024) > 0);

    // Resume on a new connection using same transfer_id -> completes cleanly!
    let (c2, s2) = duplex(256 * 1024);
    let (cli2, srv2) = tokio::join!(
        client_handshake(c2, &id_s, &trust, HandshakeConfig::default()),
        server_handshake(s2, &id_r, &pairing, &trust, HandshakeConfig::default()),
    );
    let (_tx_s2, rx_s2) = watch::channel(TransferControlSignal::Run);
    let (_tx_r2, rx_r2) = watch::channel(TransferControlSignal::Run);
    let (s2_out, r2_out) = tokio::join!(
        send_transfer_session(cli2.unwrap(), id_s.device_id(), "S", &offer_p, true, ConflictPolicy::Overwrite, rx_s2, None),
        receive_transfer_session(srv2.unwrap(), &dl_pause, &recovery, rx_r2, None, |_| async { true }),
    );
    let s2_out = s2_out.unwrap();
    let r2_out = r2_out.unwrap();
    assert!(s2_out.resumed_bytes > 0);
    assert_eq!(fs::read(&r2_out.saved_files[0]).unwrap(), big_data);

    // 3. Cancel removes staging checkpoints & partial files cleanly.
    let tid_c = Uuid::new_v4();
    let (c3, s3) = duplex(128 * 1024);
    let (cli3, srv3) = tokio::join!(
        client_handshake(c3, &id_s, &trust, HandshakeConfig::default()),
        server_handshake(s3, &id_r, &pairing, &trust, HandshakeConfig::default()),
    );
    let mut offer_c = offer_p.clone();
    offer_c.transfer_id = tid_c;
    let (tx_c_s, rx_c_s) = watch::channel(TransferControlSignal::Run);
    let (_tx_c_r, rx_c_r) = watch::channel(TransferControlSignal::Run);
    let _ = tx_c_s.send(TransferControlSignal::Cancel("user canceled".into()));
    let dl_cancel = dir_b.path().join("dl_cancel");
    let (s3_res, r3_res) = tokio::join!(
        send_transfer_session(cli3.unwrap(), id_s.device_id(), "S", &offer_c, true, ConflictPolicy::Overwrite, rx_c_s, None),
        receive_transfer_session(srv3.unwrap(), &dl_cancel, &recovery, rx_c_r, None, |_| async { true }),
    );
    assert!(matches!(s3_res, Err(TransferError::Canceled(_))));
    assert!(matches!(r3_res, Err(TransferError::Canceled(_))));
    assert!(recovery.list_pending_checkpoints().is_empty());

    node_a.shutdown();
    node_b.shutdown();
}

#[tokio::test]
#[ignore = "1 GiB large-file streaming benchmark — run explicitly with --ignored --release"]
async fn stress_1gb_streaming_transfer() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let stg_dir = tempfile::tempdir().unwrap();

    let path = src_dir.path().join("dataset_1gb.bin");
    {
        use std::io::Write;
        let mut f = fs::File::create(&path).unwrap();
        let block = vec![0x5Eu8; 1024 * 1024];
        for _ in 0..1024 {
            f.write_all(&block).unwrap();
        }
    }

    let tid = Uuid::new_v4();
    let offer = prepare_offer_items(tid, &[path], 1024 * 1024).await.unwrap();
    let recovery = TransferRecoveryStore::new(stg_dir.path()).unwrap();
    let (c_stream, s_stream) = duplex(4 * 1024 * 1024);
    let id_a = DeviceIdentity::generate();
    let id_b = DeviceIdentity::generate();
    let pairing = PairingTokenManager::new();
    let trust = TrustStore::in_memory();
    let (cli, srv) = tokio::join!(
        client_handshake(c_stream, &id_a, &trust, HandshakeConfig::default()),
        server_handshake(s_stream, &id_b, &pairing, &trust, HandshakeConfig::default()),
    );
    let (_txs, rxs) = watch::channel(TransferControlSignal::Run);
    let (_txr, rxr) = watch::channel(TransferControlSignal::Run);

    let t0 = Instant::now();
    let (s_out, r_out) = tokio::join!(
        send_transfer_session(cli.unwrap(), id_a.device_id(), "Bench1G", &offer, true, ConflictPolicy::Overwrite, rxs, None),
        receive_transfer_session(srv.unwrap(), dst_dir.path(), &recovery, rxr, None, |_| async { true }),
    );
    let elapsed = t0.elapsed();
    let s_out = s_out.unwrap();
    let r_out = r_out.unwrap();
    assert_eq!(s_out.total_bytes, 1024 * 1024 * 1024);
    assert_eq!(fs::metadata(&r_out.saved_files[0]).unwrap().len(), 1024 * 1024 * 1024);
    let mib_s = 1024.0 / elapsed.as_secs_f64();
    println!("BENCHMARK 1GiB encrypted streaming: {:?} ({:.1} MiB/s)", elapsed, mib_s);
}

#[tokio::test]
async fn e2e_port_busy_fallback_manual_migration_and_ping_before_send() {
    let busy_listener = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let busy_port = busy_listener.local_addr().unwrap().port();

    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let src_dir = tempfile::tempdir().unwrap();
    let file = src_dir.path().join("photo.bin");
    fs::write(&file, vec![0x42u8; 256 * 1024]).unwrap();

    let mut cfg_b = test_config(dir_b.path(), "BusyPort-B");
    cfg_b.listen_port = busy_port;
    let node_b = AnythingNode::new(cfg_b).unwrap();
    let actual_b = node_b.start().await.unwrap();
    assert_ne!(actual_b.port(), busy_port);
    drop(busy_listener);

    let node_a = AnythingNode::new(test_config(dir_a.path(), "Sender-A")).unwrap();
    node_a.start().await.unwrap();

    // 1. Manual endpoint reconciles cleanly into real device ID on handshake (no duplicate devices).
    let manual = node_a.register_manual_peer(
        "manual-loopback",
        "Manual Box",
        anything_protocol::Platform::Windows,
        format!("127.0.0.1:{}", actual_b.port()),
    );
    assert_eq!(manual.device_id, "manual-loopback");
    let diag = node_a.ping_device(&manual.device_id).await.unwrap();
    assert_eq!(diag.peer_device_id, node_b.identity_summary().device_id);
    let devs = node_a.list_devices();
    assert_eq!(devs.len(), 1);
    assert_eq!(devs[0].device_id, node_b.identity_summary().device_id);

    // 2. QR pair -> Ping -> Send must preserve authentication and succeed cleanly.
    let mut qr = node_b.create_pairing_qr(120).unwrap();
    qr.payload.addrs = vec![format!("127.0.0.1:{}", actual_b.port())];
    let uri = anything_protocol::render_pairing_uri(&qr.payload).unwrap();
    let paired = node_a.pair_with_uri(&uri).unwrap();
    let _ping_after_qr = node_a.ping_device(&paired.device_id).await.unwrap();

    let mut ev_b = node_b.subscribe_events();
    let mut ev_a = node_a.subscribe_events();
    let ids = node_a
        .send_files(vec![paired.device_id], vec![file], TransferPriority::Normal)
        .await
        .unwrap();

    let req = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::IncomingTransfer { request }) = ev_b.recv().await {
                return request;
            }
        }
    })
    .await
    .unwrap();
    node_b.accept_incoming_transfer(req.transfer_id, None).unwrap();

    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(CoreEvent::TransferUpdated { transfer }) = ev_a.recv().await {
                if transfer.transfer_id == ids[0] && transfer.state == TransferState::Completed {
                    break;
                }
            }
        }
    })
    .await
    .unwrap();

    assert_eq!(fs::read(dir_b.path().join("downloads/photo.bin")).unwrap().len(), 256 * 1024);
    node_a.shutdown();
    node_b.shutdown();
}

#[tokio::test]
async fn e2e_remote_anywhere_short_code_and_large_relay_streaming() {
    let (sig_addr, _sig_handle) = start_signaling_server("127.0.0.1:0", RateLimitConfig::default())
        .await
        .unwrap();
    let (rel_addr, _rel_handle) = start_relay_server("127.0.0.1:0", RelayConfig::default())
        .await
        .unwrap();
    let sig_url = format!("ws://{sig_addr}");
    let rel_url = format!("ws://{rel_addr}");

    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let src_dir = tempfile::tempdir().unwrap();

    // >4 MiB with 64 KiB chunks produces >64 chunks (verifies RelayTunnelStream backpressure!).
    let big_payload = vec![0x3Cu8; 4 * 1024 * 1024 + 512];
    let src_file = src_dir.path().join("remote_video.bin");
    fs::write(&src_file, &big_payload).unwrap();

    let mut cfg_b = test_config(dir_b.path(), "Remote-Receiver");
    cfg_b.relay_url = Some(rel_url.clone());
    cfg_b.signaling_url = Some(sig_url.clone());
    cfg_b.enable_web_portal = false;

    let mut cfg_a = test_config(dir_a.path(), "Remote-Sender");
    cfg_a.relay_url = Some(rel_url);
    cfg_a.signaling_url = Some(sig_url);
    cfg_a.enable_web_portal = false;

    let node_b = AnythingNode::new(cfg_b).unwrap();
    node_b.start().await.unwrap();
    // Wait briefly for responder relay listener registration.
    tokio::time::sleep(Duration::from_millis(250)).await;

    let remote = node_b.create_remote_share(120).await.unwrap();
    assert!(remote.registered_with_signaling);
    assert!(remote.has_relay);

    let node_a = AnythingNode::new(cfg_a).unwrap();
    node_a.start().await.unwrap();

    // 1. Short-code resolution via Signaling Server -> verify lookup succeeds.
    let paired = node_a.pair_with_remote_code(&remote.short_code).await.unwrap();
    assert_eq!(paired.device_id, remote.device_id);
    node_a.forget_device(&paired.device_id);

    // 2. Pair with relay-only URI (no LAN addrs) to exercise TurnRelay + RelayTunnelStream >64-chunk backpressure!
    let mut relay_payload = node_b.create_pairing_qr(120).unwrap().payload;
    relay_payload.addrs = Vec::new();
    let relay_only_uri = anything_protocol::render_pairing_uri(&relay_payload).unwrap();
    let _ = node_a.pair_with_uri(&relay_only_uri).unwrap();

    let mut ev_b = node_b.subscribe_events();
    let mut ev_a = node_a.subscribe_events();
    let ids = node_a
        .send_files(
            vec![remote.device_id.clone()],
            vec![src_file],
            TransferPriority::High,
        )
        .await
        .unwrap();

    let req = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(CoreEvent::IncomingTransfer { request }) = ev_b.recv().await {
                return request;
            }
        }
    })
    .await
    .expect("remote incoming transfer request");
    node_b.accept_incoming_transfer(req.transfer_id, None).unwrap();

    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(CoreEvent::TransferUpdated { transfer }) = ev_a.recv().await {
                if transfer.transfer_id == ids[0] && transfer.state == TransferState::Completed {
                    break;
                }
            }
        }
    })
    .await
    .expect("remote transfer completed");

    assert_eq!(
        node_a.diagnostics().recent_connections.first().map(|d| d.active_tier),
        Some(ConnectionTier::TurnRelay)
    );
    assert_eq!(fs::read(dir_b.path().join("downloads/remote_video.bin")).unwrap(), big_payload);
    node_a.shutdown();
    node_b.shutdown();
}

#[tokio::test]
async fn e2e_browser_portal_download_upload_and_text() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let dir = tempfile::tempdir().unwrap();
    let src_dir = tempfile::tempdir().unwrap();
    let shared_path = src_dir.path().join("notes.txt");
    fs::write(&shared_path, b"Shared via Browser Portal!").unwrap();

    let mut cfg = test_config(dir.path(), "Portal-Host");
    cfg.enable_web_portal = true;
    cfg.web_portal_port = 0;

    let node = AnythingNode::new(cfg).unwrap();
    node.start().await.unwrap();
    let portal_port = node.identity_summary().web_portal_port.unwrap();
    let share = node.create_browser_share_link(vec![shared_path], 300).unwrap();
    assert_eq!(share.items.len(), 1);

    // 1. Download staged file over HTTP
    let mut sock = tokio::net::TcpStream::connect(("127.0.0.1", portal_port)).await.unwrap();
    let req = format!(
        "GET /api/download?token={}&idx=0 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        share.token
    );
    sock.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    sock.read_to_end(&mut raw).await.unwrap();
    let body = String::from_utf8_lossy(&raw);
    assert!(body.contains("Shared via Browser Portal!"));

    // 2. Upload file from browser into Downloads
    let upload_data = b"Uploaded from Chrome browser!";
    let mut up_sock = tokio::net::TcpStream::connect(("127.0.0.1", portal_port)).await.unwrap();
    let up_req = format!(
        "POST /api/upload?token={}&name=from_browser.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        share.token,
        upload_data.len()
    );
    up_sock.write_all(up_req.as_bytes()).await.unwrap();
    up_sock.write_all(upload_data).await.unwrap();
    let mut up_resp = Vec::new();
    up_sock.read_to_end(&mut up_resp).await.unwrap();
    assert!(String::from_utf8_lossy(&up_resp).contains("200 OK"));
    assert_eq!(
        fs::read(dir.path().join("downloads/from_browser.txt")).unwrap(),
        upload_data
    );

    // 3. Push text snippet
    let txt_body = b"https://anything.local/test";
    let mut t_sock = tokio::net::TcpStream::connect(("127.0.0.1", portal_port)).await.unwrap();
    let t_req = format!(
        "POST /api/text?token={}&Host=x HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        share.token,
        txt_body.len()
    );
    t_sock.write_all(t_req.as_bytes()).await.unwrap();
    t_sock.write_all(txt_body).await.unwrap();
    let mut t_resp = Vec::new();
    t_sock.read_to_end(&mut t_resp).await.unwrap();
    assert!(String::from_utf8_lossy(&t_resp).contains("200 OK"));
    assert_eq!(node.list_clipboard()[0].text, "https://anything.local/test");

    node.shutdown();
}

