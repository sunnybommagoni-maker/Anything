use chrono::Utc;
use hkdf::Hkdf;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use x25519_dalek::{EphemeralSecret, PublicKey};
use zeroize::Zeroizing;

use anything_protocol::{Platform, PROTOCOL_VERSION};

use crate::{
    derive_device_id, derive_fingerprint_hex, pairing::compute_pairing_proof_from_b64,
    trust::PeerTrustStatus, DeviceIdentity, EncryptedSession, PairingTokenManager, SecurityError,
    SessionMetadata, TrustStore,
};

const MAX_HANDSHAKE_FRAME: usize = 32 * 1024;
const DIR_CLIENT_TO_SERVER: u32 = 0x0000_0000;
const DIR_SERVER_TO_CLIENT: u32 = 0x0000_0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakeRole {
    Client,
    Server,
}

#[derive(Debug, Clone)]
pub struct HandshakeConfig {
    pub display_name: String,
    pub platform: Platform,
    /// Optional expected server fingerprint (set when pairing via QR code).
    pub expected_peer_fingerprint_hex: Option<String>,
    /// Optional pairing credentials (token_id + base64url secret) from QR or short code.
    pub pairing_credentials: Option<(String, String)>,
    /// Session lifetime in seconds (default 8 hours).
    pub session_ttl_secs: i64,
    /// Optional listening TCP port advertised during handshake for direct return connections.
    pub listen_port: Option<u16>,
    /// Whether to require either a valid pairing token OR an already-trusted peer.
    pub require_pairing_or_trust: bool,
}

impl Default for HandshakeConfig {
    fn default() -> Self {
        Self {
            display_name: "Anything Device".into(),
            platform: Platform::current(),
            expected_peer_fingerprint_hex: None,
            pairing_credentials: None,
            session_ttl_secs: 8 * 3600,
            listen_port: None,
            require_pairing_or_trust: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerHandshakeInfo {
    pub display_name: String,
    pub platform: Platform,
    #[serde(default)]
    pub listen_port: Option<u16>,
}

#[derive(Serialize, Deserialize)]
struct ClientHello {
    protocol_version: u16,
    client_identity_pk: Vec<u8>,
    client_eph_pk: Vec<u8>,
    client_nonce: Vec<u8>,
    pairing_token_id: Option<String>,
    pairing_proof: Option<Vec<u8>>,
    peer_info: PeerHandshakeInfo,
}

#[derive(Serialize, Deserialize)]
struct ServerHello {
    protocol_version: u16,
    accepted: bool,
    reject_reason: Option<String>,
    server_identity_pk: Vec<u8>,
    server_eph_pk: Vec<u8>,
    server_nonce: Vec<u8>,
    transcript_sig: Vec<u8>,
    peer_info: PeerHandshakeInfo,
}

#[derive(Serialize, Deserialize)]
struct ClientAuth {
    transcript_sig: Vec<u8>,
}

/// Computes a pairing proof HMAC directly from raw 32-byte secret.
pub fn compute_pairing_proof(
    secret: &[u8; 32],
    client_nonce: &[u8; 32],
    client_identity_pk: &[u8; 32],
) -> [u8; 32] {
    use hmac::{Hmac, Mac};
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("32 byte key");
    mac.update(b"anything-pair-v1");
    mac.update(client_nonce);
    mac.update(client_identity_pk);
    let out = mac.finalize().into_bytes();
    let mut proof = [0u8; 32];
    proof.copy_from_slice(&out);
    proof
}

/// Executes the client side of the mutually-authenticated X25519 + Ed25519 Anything handshake.
pub async fn client_handshake<S>(
    mut stream: S,
    identity: &DeviceIdentity,
    trust_store: &TrustStore,
    config: HandshakeConfig,
) -> Result<EncryptedSession<S>, SecurityError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let eph_secret = EphemeralSecret::random_from_rng(OsRng);
    let eph_public = PublicKey::from(&eph_secret);
    let mut client_nonce = [0u8; 32];
    OsRng.fill_bytes(&mut client_nonce);

    let (pairing_token_id, pairing_proof) = match &config.pairing_credentials {
        Some((tid, sec_b64)) => {
            let proof = compute_pairing_proof_from_b64(
                sec_b64,
                &client_nonce,
                &identity.public_key_bytes(),
            )?;
            (Some(tid.clone()), Some(proof.to_vec()))
        }
        None => (None, None),
    };

    let client_hello = ClientHello {
        protocol_version: PROTOCOL_VERSION,
        client_identity_pk: identity.public_key_bytes().to_vec(),
        client_eph_pk: eph_public.as_bytes().to_vec(),
        client_nonce: client_nonce.to_vec(),
        pairing_token_id: pairing_token_id.clone(),
        pairing_proof,
        peer_info: PeerHandshakeInfo {
            display_name: config.display_name.clone(),
            platform: config.platform,
            listen_port: config.listen_port,
        },
    };
    let ch_bytes = serde_json::to_vec(&client_hello)?;
    write_hs_frame(&mut stream, &ch_bytes).await?;

    let sh_bytes = read_hs_frame(&mut stream).await?;
    let server_hello: ServerHello = serde_json::from_slice(&sh_bytes)?;
    if !server_hello.accepted {
        return Err(SecurityError::HandshakeFailed(
            server_hello
                .reject_reason
                .unwrap_or_else(|| "rejected by peer".into()),
        ));
    }
    if server_hello.protocol_version != PROTOCOL_VERSION {
        return Err(SecurityError::HandshakeFailed(format!(
            "unsupported peer protocol version {}",
            server_hello.protocol_version
        )));
    }

    let server_pk = to_array_32(&server_hello.server_identity_pk, "server_identity_pk")?;
    let server_eph = to_array_32(&server_hello.server_eph_pk, "server_eph_pk")?;
    let server_nonce = to_array_32(&server_hello.server_nonce, "server_nonce")?;
    let server_sig = to_array_64(&server_hello.transcript_sig, "server transcript_sig")?;

    let server_fp = derive_fingerprint_hex(&server_pk);
    if let Some(expected_fp) = &config.expected_peer_fingerprint_hex {
        if !expected_fp.eq_ignore_ascii_case(&server_fp) {
            return Err(SecurityError::HandshakeFailed(
                "peer fingerprint does not match QR pairing target".into(),
            ));
        }
    }

    let trust_status = trust_store.verify_peer(&server_pk);
    let is_trusted = match trust_status {
        PeerTrustStatus::KeyMismatch { .. } => {
            return Err(SecurityError::KeyMismatch {
                device_id: derive_device_id(&server_pk),
            });
        }
        PeerTrustStatus::Trusted(_) => true,
        PeerTrustStatus::Unknown => false,
    };

    let th1 = compute_transcript_1(&ch_bytes, &server_pk, &server_eph, &server_nonce);
    let mut server_signed_msg = Vec::with_capacity(19 + 32);
    server_signed_msg.extend_from_slice(b"anything-hs-srv-v1:");
    server_signed_msg.extend_from_slice(&th1);
    DeviceIdentity::verify_with_public_key(&server_pk, &server_signed_msg, &server_sig)?;

    let th2 = compute_transcript_2(&th1, &server_sig);
    let mut client_signed_msg = Vec::with_capacity(19 + 32);
    client_signed_msg.extend_from_slice(b"anything-hs-cli-v1:");
    client_signed_msg.extend_from_slice(&th2);
    let client_sig = identity.sign(&client_signed_msg);

    let client_auth = ClientAuth {
        transcript_sig: client_sig.to_vec(),
    };
    let ca_bytes = serde_json::to_vec(&client_auth)?;
    write_hs_frame(&mut stream, &ca_bytes).await?;

    let shared = eph_secret.diffie_hellman(&PublicKey::from(server_eph));
    if !shared.was_contributory() {
        return Err(SecurityError::HandshakeFailed(
            "non-contributory X25519 key exchange rejected".into(),
        ));
    }

    let derived = derive_session_keys(shared.as_bytes(), &th2);
    let paired_via_token = pairing_token_id.is_some();
    if paired_via_token {
        let _ = trust_store.trust_device(
            &server_pk,
            &server_hello.peer_info.display_name,
            server_hello.peer_info.platform,
        );
    }

    let peer_device_id = derive_device_id(&server_pk);
    let expires_at_unix_ms = Utc::now().timestamp_millis() + config.session_ttl_secs.max(60) * 1000;
    let metadata = SessionMetadata {
        session_id_hex: hex::encode(derived.session_id),
        peer_device_id,
        peer_display_name: server_hello.peer_info.display_name,
        peer_platform: server_hello.peer_info.platform,
        peer_public_key: server_pk,
        peer_fingerprint_hex: server_fp,
        peer_listen_port: server_hello.peer_info.listen_port,
        sas_code: derived.sas_code,
        paired_via_token,
        is_trusted: is_trusted || paired_via_token,
        expires_at_unix_ms,
    };

    Ok(EncryptedSession::new(
        metadata,
        stream,
        derived.c2s_key,
        DIR_CLIENT_TO_SERVER,
        derived.s2c_key,
        DIR_SERVER_TO_CLIENT,
    ))
}

/// Executes the server/responder side of the mutually-authenticated X25519 + Ed25519 handshake.
pub async fn server_handshake<S>(
    mut stream: S,
    identity: &DeviceIdentity,
    pairing_manager: &PairingTokenManager,
    trust_store: &TrustStore,
    config: HandshakeConfig,
) -> Result<EncryptedSession<S>, SecurityError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let ch_bytes = read_hs_frame(&mut stream).await?;
    let client_hello: ClientHello = serde_json::from_slice(&ch_bytes)?;

    if client_hello.protocol_version != PROTOCOL_VERSION {
        send_reject(
            &mut stream,
            identity,
            &config,
            format!(
                "unsupported protocol version {}",
                client_hello.protocol_version
            ),
        )
        .await?;
        return Err(SecurityError::HandshakeFailed(
            "unsupported client version".into(),
        ));
    }

    let client_pk = to_array_32(&client_hello.client_identity_pk, "client_identity_pk")?;
    let client_eph = to_array_32(&client_hello.client_eph_pk, "client_eph_pk")?;
    let client_nonce = to_array_32(&client_hello.client_nonce, "client_nonce")?;

    let trust_status = trust_store.verify_peer(&client_pk);
    let is_trusted = match trust_status {
        PeerTrustStatus::KeyMismatch { .. } => {
            send_reject(
                &mut stream,
                identity,
                &config,
                "peer identity key mismatch".into(),
            )
            .await?;
            return Err(SecurityError::KeyMismatch {
                device_id: derive_device_id(&client_pk),
            });
        }
        PeerTrustStatus::Trusted(_) => true,
        PeerTrustStatus::Unknown => false,
    };

    let paired_via_token = match (&client_hello.pairing_token_id, &client_hello.pairing_proof) {
        (Some(tid), Some(proof_vec)) => {
            let proof = to_array_32(proof_vec, "pairing_proof")?;
            if let Err(err) =
                pairing_manager.verify_and_consume(tid, &client_nonce, &client_pk, &proof)
            {
                send_reject(&mut stream, identity, &config, err.to_string()).await?;
                return Err(err);
            }
            true
        }
        (Some(_), None) | (None, Some(_)) => {
            send_reject(
                &mut stream,
                identity,
                &config,
                "incomplete pairing proof".into(),
            )
            .await?;
            return Err(SecurityError::InvalidOrExpiredPairing(
                "incomplete pairing proof".into(),
            ));
        }
        (None, None) => false,
    };

    if config.require_pairing_or_trust && !paired_via_token && !is_trusted {
        send_reject(
            &mut stream,
            identity,
            &config,
            "peer not trusted and no pairing token presented".into(),
        )
        .await?;
        return Err(SecurityError::HandshakeFailed(
            "unauthorized peer without pairing token".into(),
        ));
    }

    let eph_secret = EphemeralSecret::random_from_rng(OsRng);
    let eph_public = PublicKey::from(&eph_secret);
    let mut server_nonce = [0u8; 32];
    OsRng.fill_bytes(&mut server_nonce);

    let th1 = compute_transcript_1(
        &ch_bytes,
        &identity.public_key_bytes(),
        eph_public.as_bytes(),
        &server_nonce,
    );
    let mut server_signed_msg = Vec::with_capacity(19 + 32);
    server_signed_msg.extend_from_slice(b"anything-hs-srv-v1:");
    server_signed_msg.extend_from_slice(&th1);
    let server_sig = identity.sign(&server_signed_msg);

    let server_hello = ServerHello {
        protocol_version: PROTOCOL_VERSION,
        accepted: true,
        reject_reason: None,
        server_identity_pk: identity.public_key_bytes().to_vec(),
        server_eph_pk: eph_public.as_bytes().to_vec(),
        server_nonce: server_nonce.to_vec(),
        transcript_sig: server_sig.to_vec(),
        peer_info: PeerHandshakeInfo {
            display_name: config.display_name.clone(),
            platform: config.platform,
            listen_port: config.listen_port,
        },
    };
    let sh_bytes = serde_json::to_vec(&server_hello)?;
    write_hs_frame(&mut stream, &sh_bytes).await?;

    let ca_bytes = read_hs_frame(&mut stream).await?;
    let client_auth: ClientAuth = serde_json::from_slice(&ca_bytes)?;
    let client_sig = to_array_64(&client_auth.transcript_sig, "client transcript_sig")?;

    let th2 = compute_transcript_2(&th1, &server_sig);
    let mut client_signed_msg = Vec::with_capacity(19 + 32);
    client_signed_msg.extend_from_slice(b"anything-hs-cli-v1:");
    client_signed_msg.extend_from_slice(&th2);
    DeviceIdentity::verify_with_public_key(&client_pk, &client_signed_msg, &client_sig)?;

    let shared = eph_secret.diffie_hellman(&PublicKey::from(client_eph));
    if !shared.was_contributory() {
        return Err(SecurityError::HandshakeFailed(
            "non-contributory X25519 key exchange rejected".into(),
        ));
    }

    let derived = derive_session_keys(shared.as_bytes(), &th2);
    if paired_via_token {
        let _ = trust_store.trust_device(
            &client_pk,
            &client_hello.peer_info.display_name,
            client_hello.peer_info.platform,
        );
    }

    let peer_device_id = derive_device_id(&client_pk);
    let peer_fp = derive_fingerprint_hex(&client_pk);
    let expires_at_unix_ms = Utc::now().timestamp_millis() + config.session_ttl_secs.max(60) * 1000;
    let metadata = SessionMetadata {
        session_id_hex: hex::encode(derived.session_id),
        peer_device_id,
        peer_display_name: client_hello.peer_info.display_name,
        peer_platform: client_hello.peer_info.platform,
        peer_public_key: client_pk,
        peer_fingerprint_hex: peer_fp,
        peer_listen_port: client_hello.peer_info.listen_port,
        sas_code: derived.sas_code,
        paired_via_token,
        is_trusted: is_trusted || paired_via_token,
        expires_at_unix_ms,
    };

    Ok(EncryptedSession::new(
        metadata,
        stream,
        derived.s2c_key,
        DIR_SERVER_TO_CLIENT,
        derived.c2s_key,
        DIR_CLIENT_TO_SERVER,
    ))
}

async fn send_reject<S: AsyncWrite + Unpin>(
    stream: &mut S,
    identity: &DeviceIdentity,
    config: &HandshakeConfig,
    reason: String,
) -> Result<(), SecurityError> {
    let sh = ServerHello {
        protocol_version: PROTOCOL_VERSION,
        accepted: false,
        reject_reason: Some(reason),
        server_identity_pk: identity.public_key_bytes().to_vec(),
        server_eph_pk: vec![0u8; 32],
        server_nonce: vec![0u8; 32],
        transcript_sig: vec![0u8; 64],
        peer_info: PeerHandshakeInfo {
            display_name: config.display_name.clone(),
            platform: config.platform,
            listen_port: config.listen_port,
        },
    };
    let bytes = serde_json::to_vec(&sh)?;
    write_hs_frame(stream, &bytes).await
}

struct DerivedKeys {
    c2s_key: Zeroizing<[u8; 32]>,
    s2c_key: Zeroizing<[u8; 32]>,
    session_id: [u8; 16],
    sas_code: String,
}

fn derive_session_keys(shared_secret: &[u8], transcript_hash: &[u8; 32]) -> DerivedKeys {
    let hk = Hkdf::<Sha256>::new(Some(transcript_hash), shared_secret);
    let mut okm = Zeroizing::new([0u8; 84]);
    hk.expand(b"anything-session-keys-v1", &mut *okm)
        .expect("84 bytes within HKDF limit");

    let mut c2s_key = Zeroizing::new([0u8; 32]);
    let mut s2c_key = Zeroizing::new([0u8; 32]);
    c2s_key.copy_from_slice(&okm[0..32]);
    s2c_key.copy_from_slice(&okm[32..64]);
    let mut session_id = [0u8; 16];
    session_id.copy_from_slice(&okm[64..80]);

    let sas_num = u32::from_be_bytes([okm[80], okm[81], okm[82], okm[83]]) % 1_000_000;
    let sas_code = format!("{sas_num:06}");

    DerivedKeys {
        c2s_key,
        s2c_key,
        session_id,
        sas_code,
    }
}

fn compute_transcript_1(
    client_hello_bytes: &[u8],
    server_pk: &[u8; 32],
    server_eph: &[u8; 32],
    server_nonce: &[u8; 32],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"anything-th1-v1");
    hasher.update((client_hello_bytes.len() as u32).to_be_bytes());
    hasher.update(client_hello_bytes);
    hasher.update(server_pk);
    hasher.update(server_eph);
    hasher.update(server_nonce);
    hasher.finalize().into()
}

fn compute_transcript_2(th1: &[u8; 32], server_sig: &[u8; 64]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"anything-th2-v1");
    hasher.update(th1);
    hasher.update(server_sig);
    hasher.finalize().into()
}

async fn write_hs_frame<W: AsyncWrite + Unpin>(w: &mut W, payload: &[u8]) -> Result<(), SecurityError> {
    if payload.len() > MAX_HANDSHAKE_FRAME {
        return Err(SecurityError::HandshakeFailed("handshake frame too large".into()));
    }
    w.write_all(&(payload.len() as u32).to_be_bytes()).await?;
    w.write_all(payload).await?;
    w.flush().await?;
    Ok(())
}

async fn read_hs_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Vec<u8>, SecurityError> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_HANDSHAKE_FRAME {
        return Err(SecurityError::HandshakeFailed(format!(
            "invalid handshake frame length {len}"
        )));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await?;
    Ok(buf)
}

fn to_array_32(slice: &[u8], label: &str) -> Result<[u8; 32], SecurityError> {
    slice
        .try_into()
        .map_err(|_| SecurityError::HandshakeFailed(format!("expected 32 bytes for {label}")))
}

fn to_array_64(slice: &[u8], label: &str) -> Result<[u8; 64], SecurityError> {
    slice
        .try_into()
        .map_err(|_| SecurityError::HandshakeFailed(format!("expected 64 bytes for {label}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anything_protocol::{ControlMessage, WirePacket};
    use tokio::io::duplex;

    #[tokio::test]
    async fn full_handshake_and_encrypted_exchange() {
        let (c_stream, s_stream) = duplex(64 * 1024);
        let client_id = DeviceIdentity::generate();
        let server_id = DeviceIdentity::generate();
        let pairing = PairingTokenManager::new();
        let client_trust = TrustStore::in_memory();
        let server_trust = TrustStore::in_memory();

        let issued = pairing
            .issue_pairing(
                &server_id,
                "Server Box",
                Platform::Windows,
                vec!["127.0.0.1:48720".into()],
                None,
                120,
            )
            .unwrap();

        let srv_cfg = HandshakeConfig {
            display_name: "Server Box".into(),
            platform: Platform::Windows,
            require_pairing_or_trust: true,
            ..Default::default()
        };
        let cli_cfg = HandshakeConfig {
            display_name: "Client Phone".into(),
            platform: Platform::Android,
            expected_peer_fingerprint_hex: Some(issued.payload.fingerprint_hex.clone()),
            pairing_credentials: Some((
                issued.payload.token_id.clone(),
                issued.payload.pairing_secret_b64.clone(),
            )),
            ..Default::default()
        };

        let (cli_res, srv_res) = tokio::join!(
            client_handshake(c_stream, &client_id, &client_trust, cli_cfg),
            server_handshake(s_stream, &server_id, &pairing, &server_trust, srv_cfg)
        );
        let mut cli = cli_res.expect("client handshake");
        let mut srv = srv_res.expect("server handshake");

        assert_eq!(cli.metadata.sas_code, srv.metadata.sas_code);
        assert_eq!(cli.metadata.session_id_hex, srv.metadata.session_id_hex);
        assert!(cli.metadata.paired_via_token);
        assert!(srv.metadata.paired_via_token);

        cli.send_control(&ControlMessage::DiagnosticPing {
            seq: 1,
            sent_at_ms: 99,
        })
        .await
        .unwrap();

        match srv.recv_packet().await.unwrap() {
            WirePacket::Control(ControlMessage::DiagnosticPing { seq, sent_at_ms }) => {
                assert_eq!(seq, 1);
                assert_eq!(sent_at_ms, 99);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }
}
