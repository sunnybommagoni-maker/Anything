use bytes::{Buf, BufMut, Bytes, BytesMut};

use crate::{ControlMessage, ProtocolError};

/// Maximum decrypted frame payload size (8 MiB).
pub const MAX_FRAME_SIZE: usize = 8 * 1024 * 1024;

/// Wire tag identifying a JSON-encoded control message frame.
pub const FRAME_KIND_CONTROL: u8 = 0x01;

/// Wire tag identifying a binary file chunk frame.
pub const FRAME_KIND_CHUNK: u8 = 0x02;

/// Fixed binary header size for a chunk frame:
/// `1 (kind) + 16 (transfer_id) + 4 (item_index) + 8 (chunk_index) + 32 (blake3) + 4 (data_len) = 65`.
pub const CHUNK_HEADER_LEN: usize = 65;

/// Binary payload representing one verified file chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkFrame {
    pub transfer_id: [u8; 16],
    pub item_index: u32,
    pub chunk_index: u64,
    pub blake3_hash: [u8; 32],
    pub data: Bytes,
}

/// Decoded application-layer packet carried inside an encrypted session stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WirePacket {
    Control(ControlMessage),
    Chunk(ChunkFrame),
}

/// Serializes a control message into a tagged wire packet.
pub fn encode_control_packet(msg: &ControlMessage) -> Result<Vec<u8>, ProtocolError> {
    let json = serde_json::to_vec(msg)?;
    let total_len = 1 + json.len();
    if total_len > MAX_FRAME_SIZE {
        return Err(ProtocolError::FrameTooLarge {
            size: total_len,
            max: MAX_FRAME_SIZE,
        });
    }
    let mut out = Vec::with_capacity(total_len);
    out.push(FRAME_KIND_CONTROL);
    out.extend_from_slice(&json);
    Ok(out)
}

/// Serializes a binary file chunk into a compact zero-base64 packet.
pub fn encode_chunk_packet(chunk: &ChunkFrame) -> Result<Vec<u8>, ProtocolError> {
    let total_len = CHUNK_HEADER_LEN + chunk.data.len();
    if total_len > MAX_FRAME_SIZE {
        return Err(ProtocolError::FrameTooLarge {
            size: total_len,
            max: MAX_FRAME_SIZE,
        });
    }
    let mut buf = BytesMut::with_capacity(total_len);
    buf.put_u8(FRAME_KIND_CHUNK);
    buf.put_slice(&chunk.transfer_id);
    buf.put_u32(chunk.item_index);
    buf.put_u64(chunk.chunk_index);
    buf.put_slice(&chunk.blake3_hash);
    buf.put_u32(chunk.data.len() as u32);
    buf.put_slice(&chunk.data);
    Ok(buf.to_vec())
}

/// Decodes a tagged wire packet received from an encrypted session stream.
pub fn decode_wire_packet(raw: &[u8]) -> Result<WirePacket, ProtocolError> {
    if raw.is_empty() {
        return Err(ProtocolError::MalformedFrame("empty packet".into()));
    }
    if raw.len() > MAX_FRAME_SIZE {
        return Err(ProtocolError::FrameTooLarge {
            size: raw.len(),
            max: MAX_FRAME_SIZE,
        });
    }

    match raw[0] {
        FRAME_KIND_CONTROL => {
            let msg: ControlMessage = serde_json::from_slice(&raw[1..])?;
            Ok(WirePacket::Control(msg))
        }
        FRAME_KIND_CHUNK => {
            if raw.len() < CHUNK_HEADER_LEN {
                return Err(ProtocolError::MalformedFrame(format!(
                    "chunk header truncated: {} < {}",
                    raw.len(),
                    CHUNK_HEADER_LEN
                )));
            }
            let mut cursor = &raw[1..];
            let mut transfer_id = [0u8; 16];
            cursor.copy_to_slice(&mut transfer_id);
            let item_index = cursor.get_u32();
            let chunk_index = cursor.get_u64();
            let mut blake3_hash = [0u8; 32];
            cursor.copy_to_slice(&mut blake3_hash);
            let data_len = cursor.get_u32() as usize;
            if cursor.remaining() != data_len {
                return Err(ProtocolError::MalformedFrame(format!(
                    "chunk payload length mismatch: declared {}, actual {}",
                    data_len,
                    cursor.remaining()
                )));
            }
            Ok(WirePacket::Chunk(ChunkFrame {
                transfer_id,
                item_index,
                chunk_index,
                blake3_hash,
                data: Bytes::copy_from_slice(cursor),
            }))
        }
        other => Err(ProtocolError::MalformedFrame(format!(
            "unknown packet tag 0x{other:02x}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ControlMessage;

    #[test]
    fn roundtrip_control_and_chunk_packets() {
        let ctrl = ControlMessage::DiagnosticPing {
            seq: 42,
            sent_at_ms: 1_700_000_000_000,
        };
        let encoded = encode_control_packet(&ctrl).expect("encode control");
        match decode_wire_packet(&encoded).expect("decode control") {
            WirePacket::Control(decoded) => assert_eq!(decoded, ctrl),
            other => panic!("unexpected packet: {other:?}"),
        }

        let chunk = ChunkFrame {
            transfer_id: [0xAB; 16],
            item_index: 3,
            chunk_index: 99,
            blake3_hash: [0xCD; 32],
            data: Bytes::from_static(b"hello streaming chunk"),
        };
        let encoded_chunk = encode_chunk_packet(&chunk).expect("encode chunk");
        match decode_wire_packet(&encoded_chunk).expect("decode chunk") {
            WirePacket::Chunk(decoded) => assert_eq!(decoded, chunk),
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn rejects_truncated_chunk_or_unknown_tag() {
        assert!(decode_wire_packet(&[]).is_err());
        assert!(decode_wire_packet(&[0xFF, 1, 2]).is_err());
        assert!(decode_wire_packet(&[FRAME_KIND_CHUNK, 1, 2, 3]).is_err());
    }
}
