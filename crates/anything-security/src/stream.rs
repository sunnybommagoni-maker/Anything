use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use chrono::Utc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use zeroize::Zeroizing;

use anything_protocol::{
    decode_wire_packet, encode_chunk_packet, encode_control_packet, ChunkFrame, ControlMessage,
    Platform, WirePacket, MAX_FRAME_SIZE,
};

use crate::SecurityError;

const AAD_DOMAIN: &[u8] = b"anything-aead-v1";

/// Authenticated peer and session metadata established by the handshake.
#[derive(Debug, Clone)]
pub struct SessionMetadata {
    pub session_id_hex: String,
    pub peer_device_id: String,
    pub peer_display_name: String,
    pub peer_platform: Platform,
    pub peer_public_key: [u8; 32],
    pub peer_fingerprint_hex: String,
    pub peer_listen_port: Option<u16>,
    pub sas_code: String,
    pub paired_via_token: bool,
    pub is_trusted: bool,
    pub expires_at_unix_ms: i64,
}

struct AeadCipherHalf {
    cipher: ChaCha20Poly1305,
    direction_prefix: u32,
    counter: u64,
    expires_at_unix_ms: i64,
}

impl AeadCipherHalf {
    fn new(key: Zeroizing<[u8; 32]>, direction_prefix: u32, expires_at_unix_ms: i64) -> Self {
        let cipher = ChaCha20Poly1305::new_from_slice(&*key).expect("32-byte chacha20 key");
        Self {
            cipher,
            direction_prefix,
            counter: 0,
            expires_at_unix_ms,
        }
    }

    fn next_nonce(&mut self) -> Result<[u8; 12], SecurityError> {
        if Utc::now().timestamp_millis() > self.expires_at_unix_ms {
            return Err(SecurityError::SessionExpired);
        }
        let seq = self.counter;
        self.counter = self
            .counter
            .checked_add(1)
            .ok_or(SecurityError::ReplayOrNonceOverflow)?;
        let mut nonce = [0u8; 12];
        nonce[0..4].copy_from_slice(&self.direction_prefix.to_le_bytes());
        nonce[4..12].copy_from_slice(&seq.to_le_bytes());
        Ok(nonce)
    }

    fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, SecurityError> {
        let nonce_bytes = self.next_nonce()?;
        let nonce = Nonce::from_slice(&nonce_bytes);
        self.cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: AAD_DOMAIN,
                },
            )
            .map_err(|_| SecurityError::AeadFailure)
    }

    fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, SecurityError> {
        let nonce_bytes = self.next_nonce()?;
        let nonce = Nonce::from_slice(&nonce_bytes);
        self.cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: AAD_DOMAIN,
                },
            )
            .map_err(|_| SecurityError::AeadFailure)
    }
}

/// Encrypted full-duplex session stream over an authenticated Anything connection.
pub struct EncryptedSession<S> {
    pub metadata: SessionMetadata,
    stream: S,
    tx: AeadCipherHalf,
    rx: AeadCipherHalf,
}

pub struct EncryptedReader<R> {
    pub metadata: SessionMetadata,
    reader: R,
    rx: AeadCipherHalf,
}

pub struct EncryptedWriter<W> {
    pub metadata: SessionMetadata,
    writer: W,
    tx: AeadCipherHalf,
}

impl<S> EncryptedSession<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    pub(crate) fn new(
        metadata: SessionMetadata,
        stream: S,
        send_key: Zeroizing<[u8; 32]>,
        send_dir: u32,
        recv_key: Zeroizing<[u8; 32]>,
        recv_dir: u32,
    ) -> Self {
        let exp = metadata.expires_at_unix_ms;
        Self {
            metadata,
            stream,
            tx: AeadCipherHalf::new(send_key, send_dir, exp),
            rx: AeadCipherHalf::new(recv_key, recv_dir, exp),
        }
    }

    pub fn into_split(self) -> (EncryptedReader<ReadHalf<S>>, EncryptedWriter<WriteHalf<S>>) {
        let (r, w) = tokio::io::split(self.stream);
        (
            EncryptedReader {
                metadata: self.metadata.clone(),
                reader: r,
                rx: self.rx,
            },
            EncryptedWriter {
                metadata: self.metadata,
                writer: w,
                tx: self.tx,
            },
        )
    }

    pub async fn send_control(&mut self, msg: &ControlMessage) -> Result<(), SecurityError> {
        let plain = encode_control_packet(msg)?;
        self.send_raw_encrypted(&plain).await
    }

    pub async fn send_chunk(&mut self, chunk: &ChunkFrame) -> Result<(), SecurityError> {
        let plain = encode_chunk_packet(chunk)?;
        self.send_raw_encrypted(&plain).await
    }

    pub async fn recv_packet(&mut self) -> Result<WirePacket, SecurityError> {
        read_and_decrypt_packet(&mut self.stream, &mut self.rx).await
    }

    async fn send_raw_encrypted(&mut self, plain: &[u8]) -> Result<(), SecurityError> {
        encrypt_and_write_packet(&mut self.stream, &mut self.tx, plain, true).await
    }
}

impl<R> EncryptedReader<R>
where
    R: AsyncRead + Unpin,
{
    pub async fn recv_packet(&mut self) -> Result<WirePacket, SecurityError> {
        read_and_decrypt_packet(&mut self.reader, &mut self.rx).await
    }
}

impl<W> EncryptedWriter<W>
where
    W: AsyncWrite + Unpin,
{
    pub async fn send_control(&mut self, msg: &ControlMessage) -> Result<(), SecurityError> {
        let plain = encode_control_packet(msg)?;
        encrypt_and_write_packet(&mut self.writer, &mut self.tx, &plain, true).await
    }

    pub async fn send_chunk(&mut self, chunk: &ChunkFrame) -> Result<(), SecurityError> {
        let plain = encode_chunk_packet(chunk)?;
        encrypt_and_write_packet(&mut self.writer, &mut self.tx, &plain, false).await
    }

    pub async fn shutdown(&mut self) -> Result<(), SecurityError> {
        self.writer.shutdown().await?;
        Ok(())
    }
}

async fn encrypt_and_write_packet<W: AsyncWrite + Unpin>(
    writer: &mut W,
    tx: &mut AeadCipherHalf,
    plain: &[u8],
    flush: bool,
) -> Result<(), SecurityError> {
    let ct = tx.encrypt(plain)?;
    if ct.len() > MAX_FRAME_SIZE + 64 {
        return Err(SecurityError::Protocol(
            anything_protocol::ProtocolError::FrameTooLarge {
                size: ct.len(),
                max: MAX_FRAME_SIZE + 64,
            },
        ));
    }
    let len = ct.len() as u32;
    let mut frame = Vec::with_capacity(4 + ct.len());
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(&ct);
    writer.write_all(&frame).await?;
    if flush {
        writer.flush().await?;
    }
    Ok(())
}

async fn read_and_decrypt_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
    rx: &mut AeadCipherHalf,
) -> Result<WirePacket, SecurityError> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let frame_len = u32::from_be_bytes(len_buf) as usize;
    if frame_len == 0 || frame_len > MAX_FRAME_SIZE + 64 {
        return Err(SecurityError::Protocol(
            anything_protocol::ProtocolError::FrameTooLarge {
                size: frame_len,
                max: MAX_FRAME_SIZE + 64,
            },
        ));
    }
    let mut ct = vec![0u8; frame_len];
    reader.read_exact(&mut ct).await?;
    let plain = rx.decrypt(&ct)?;
    Ok(decode_wire_packet(&plain)?)
}
