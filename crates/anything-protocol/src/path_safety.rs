use crate::ProtocolError;

const MAX_RELATIVE_PATH_LEN: usize = 1024;
const MAX_COMPONENT_LEN: usize = 255;
const MAX_PATH_DEPTH: usize = 64;

/// Checks whether a filename stem matches a reserved Windows DOS device name
/// (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`), case-insensitively.
pub fn is_reserved_windows_name(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches([' ', '.']);
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Validates and canonicalizes an untrusted peer relative path into forward-slash separated segments.
///
/// Rejects:
/// - empty paths or paths exceeding `MAX_RELATIVE_PATH_LEN` / `MAX_PATH_DEPTH`
/// - absolute paths (`/etc/passwd`, `\\server\share`, `C:\Windows`)
/// - path traversal segments (`.`, `..`)
/// - null bytes, ASCII control chars (`< 0x20`, `0x7f`)
/// - Windows invalid filename chars (`< > : " | ? *`)
/// - Windows reserved device names (`CON`, `NUL`, `COM1`, etc.)
/// - segments ending with `.` or space (Windows normalization trap)
pub fn sanitize_relative_path(raw: &str) -> Result<String, ProtocolError> {
    if raw.is_empty() {
        return Err(ProtocolError::UnsafePath("empty relative path".into()));
    }
    if raw.len() > MAX_RELATIVE_PATH_LEN {
        return Err(ProtocolError::UnsafePath("relative path too long".into()));
    }
    if raw.contains('\0') {
        return Err(ProtocolError::UnsafePath("null byte in path".into()));
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(ProtocolError::UnsafePath(
            "absolute or UNC path rejected".into(),
        ));
    }

    // Reject Windows drive letter prefixes such as `C:foo` or `C:\foo`.
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ProtocolError::UnsafePath(
            "Windows drive prefix rejected".into(),
        ));
    }

    let normalized = raw.replace('\\', "/");
    let mut clean_segments = Vec::new();

    for seg in normalized.split('/') {
        if seg.is_empty() {
            return Err(ProtocolError::UnsafePath(
                "empty path segment rejected".into(),
            ));
        }
        if seg == "." || seg == ".." {
            return Err(ProtocolError::UnsafePath(format!(
                "path traversal segment '{seg}' rejected"
            )));
        }
        if seg.len() > MAX_COMPONENT_LEN {
            return Err(ProtocolError::UnsafePath(
                "path component exceeds 255 bytes".into(),
            ));
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Err(ProtocolError::UnsafePath(format!(
                "trailing dot or space in '{seg}' rejected"
            )));
        }
        for ch in seg.chars() {
            if ch.is_control()
                || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*')
            {
                return Err(ProtocolError::UnsafePath(format!(
                    "disallowed character '{ch}' in path component"
                )));
            }
        }
        if is_reserved_windows_name(seg) {
            return Err(ProtocolError::UnsafePath(format!(
                "reserved device filename '{seg}' rejected"
            )));
        }
        clean_segments.push(seg);
    }

    if clean_segments.is_empty() || clean_segments.len() > MAX_PATH_DEPTH {
        return Err(ProtocolError::UnsafePath(
            "invalid relative path segment depth".into(),
        ));
    }

    Ok(clean_segments.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_relative_paths() {
        assert_eq!(
            sanitize_relative_path("photos/2026/holiday.jpg").unwrap(),
            "photos/2026/holiday.jpg"
        );
        assert_eq!(
            sanitize_relative_path("docs\\report.pdf").unwrap(),
            "docs/report.pdf"
        );
    }

    #[test]
    fn rejects_malicious_and_traversal_paths() {
        let bad = [
            "",
            "../secret.txt",
            "folder/../../etc/passwd",
            "/etc/passwd",
            "\\Windows\\System32\\cmd.exe",
            "C:\\Users\\test.txt",
            "C:relative_trap.txt",
            "CON",
            "sub/nul.txt",
            "COM1.log",
            "file\0name.txt",
            "hello\nworld.txt",
            "bad:name.txt",
            "trailing_dot.",
            "trailing_space ",
            "a//b",
        ];
        for path in bad {
            assert!(
                sanitize_relative_path(path).is_err(),
                "expected '{path}' to be rejected"
            );
        }
    }
}
