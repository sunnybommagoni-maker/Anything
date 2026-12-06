use serde::{Deserialize, Serialize};
use url::Url;

use crate::{Platform, ProtocolError, PROTOCOL_VERSION};

/// Temporary pairing payload encoded inside a QR code or pairing URI.
///
/// Security invariant: NEVER includes long-term private identity keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingPayload {
    pub protocol_version: u16,
    pub device_id: String,
    pub display_name: String,
    pub platform: Platform,
    pub fingerprint_hex: String,
    pub addrs: Vec<String>,
    pub relay_url: Option<String>,
    pub token_id: String,
    pub pairing_secret_b64: String,
    pub short_code: String,
    pub expires_at_unix_ms: i64,
}

/// Encodes a [`PairingPayload`] into a compact `anything://pair?...` URI for QR codes.
pub fn render_pairing_uri(payload: &PairingPayload) -> Result<String, ProtocolError> {
    if payload.device_id.is_empty()
        || payload.token_id.is_empty()
        || payload.pairing_secret_b64.is_empty()
    {
        return Err(ProtocolError::InvalidPairing(
            "pairing payload missing required identity/token fields".into(),
        ));
    }
    let mut url = Url::parse("anything://pair")
        .map_err(|e| ProtocolError::InvalidPairing(e.to_string()))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("v", &payload.protocol_version.to_string());
        pairs.append_pair("id", &payload.device_id);
        pairs.append_pair("name", &payload.display_name);
        pairs.append_pair("plat", payload.platform.as_str());
        pairs.append_pair("fp", &payload.fingerprint_hex);
        pairs.append_pair("addrs", &payload.addrs.join(","));
        if let Some(relay) = &payload.relay_url {
            pairs.append_pair("relay", relay);
        }
        pairs.append_pair("tid", &payload.token_id);
        pairs.append_pair("sec", &payload.pairing_secret_b64);
        pairs.append_pair("code", &payload.short_code);
        pairs.append_pair("exp", &payload.expires_at_unix_ms.to_string());
    }
    Ok(url.into())
}

/// Parses an `anything://pair?...` URI scanned from a QR code or pasted manually.
pub fn parse_pairing_uri(raw_uri: &str) -> Result<PairingPayload, ProtocolError> {
    let trimmed = raw_uri.trim();
    let url = Url::parse(trimmed)
        .map_err(|e| ProtocolError::InvalidPairing(format!("malformed pairing URI: {e}")))?;

    if url.scheme() != "anything" || url.host_str() != Some("pair") {
        return Err(ProtocolError::InvalidPairing(
            "expected anything://pair URI".into(),
        ));
    }

    let mut version = None;
    let mut device_id = None;
    let mut display_name = String::from("Anything Device");
    let mut platform = Platform::Unknown;
    let mut fingerprint_hex = None;
    let mut addrs = Vec::new();
    let mut relay_url = None;
    let mut token_id = None;
    let mut pairing_secret_b64 = None;
    let mut short_code = String::new();
    let mut expires_at_unix_ms = None;

    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "v" => {
                version = Some(
                    v.parse::<u16>()
                        .map_err(|_| ProtocolError::InvalidPairing("invalid version".into()))?,
                );
            }
            "id" => device_id = Some(v.into_owned()),
            "name" => display_name = v.into_owned(),
            "plat" => platform = Platform::from_str_lossy(&v),
            "fp" => fingerprint_hex = Some(v.into_owned()),
            "addrs" => {
                addrs = v
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
            "relay" => {
                if !v.trim().is_empty() {
                    relay_url = Some(v.into_owned());
                }
            }
            "tid" => token_id = Some(v.into_owned()),
            "sec" => pairing_secret_b64 = Some(v.into_owned()),
            "code" => short_code = normalize_short_code(&v),
            "exp" => {
                expires_at_unix_ms = Some(
                    v.parse::<i64>()
                        .map_err(|_| ProtocolError::InvalidPairing("invalid expiry".into()))?,
                );
            }
            _ => {}
        }
    }

    let v = version.unwrap_or(PROTOCOL_VERSION);
    if v != PROTOCOL_VERSION {
        return Err(ProtocolError::UnsupportedVersion(v));
    }

    let device_id =
        device_id.ok_or_else(|| ProtocolError::InvalidPairing("missing device id".into()))?;
    let fingerprint_hex = fingerprint_hex
        .ok_or_else(|| ProtocolError::InvalidPairing("missing fingerprint".into()))?;
    let token_id =
        token_id.ok_or_else(|| ProtocolError::InvalidPairing("missing token id".into()))?;
    let pairing_secret_b64 = pairing_secret_b64
        .ok_or_else(|| ProtocolError::InvalidPairing("missing pairing secret".into()))?;
    let expires_at_unix_ms =
        expires_at_unix_ms.ok_or_else(|| ProtocolError::InvalidPairing("missing expiry".into()))?;

    if addrs.is_empty() && relay_url.is_none() {
        return Err(ProtocolError::InvalidPairing(
            "pairing payload has neither direct addresses nor relay URL".into(),
        ));
    }

    Ok(PairingPayload {
        protocol_version: v,
        device_id,
        display_name,
        platform,
        fingerprint_hex,
        addrs,
        relay_url,
        token_id,
        pairing_secret_b64,
        short_code,
        expires_at_unix_ms,
    })
}

/// Normalizes a user-typed short pairing code into uppercase `ANY-XXXX-XXXX` form.
pub fn normalize_short_code(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let body = cleaned.strip_prefix("ANY").unwrap_or(&cleaned);
    if body.len() == 8 {
        format!("ANY-{}-{}", &body[..4], &body[4..])
    } else if !cleaned.is_empty() {
        cleaned
    } else {
        String::new()
    }
}

/// Formats 8 uppercase alphanumeric characters into `ANY-XXXX-XXXX`.
pub fn format_short_code(eight_chars: &str) -> String {
    normalize_short_code(eight_chars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_qr_pairing_uri() {
        let payload = PairingPayload {
            protocol_version: PROTOCOL_VERSION,
            device_id: "a1b2c3d4e5f60718293a4b5c6d7e8f90".into(),
            display_name: "Yaswanth's Laptop".into(),
            platform: Platform::Windows,
            fingerprint_hex: "0123456789abcdef".repeat(4),
            addrs: vec!["192.168.1.22:48720".into(), "127.0.0.1:48720".into()],
            relay_url: Some("ws://127.0.0.1:48722/relay".into()),
            token_id: "tok-123".into(),
            pairing_secret_b64: "c2VjcmV0".into(),
            short_code: "ANY-4829-K7M2".into(),
            expires_at_unix_ms: 1_900_000_000_000,
        };
        let uri = render_pairing_uri(&payload).expect("render uri");
        assert!(uri.starts_with("anything://pair?"));
        let parsed = parse_pairing_uri(&uri).expect("parse uri");
        assert_eq!(parsed, payload);
    }

    #[test]
    fn short_code_normalization() {
        assert_eq!(normalize_short_code("any 4829 k7m2"), "ANY-4829-K7M2");
        assert_eq!(normalize_short_code("4829k7m2"), "ANY-4829-K7M2");
    }
}
