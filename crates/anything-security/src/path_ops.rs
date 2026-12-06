use std::fs;
use std::path::{Component, Path, PathBuf};

use anything_protocol::{sanitize_relative_path, ConflictPolicy};

use crate::SecurityError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedDestination {
    WriteTo(PathBuf),
    SkipExisting(PathBuf),
}

/// Safely resolves an untrusted relative path inside `destination_root`:
/// 1. Validates and normalizes `untrusted_rel_path` (no `..`, drive letters, Windows reserved names, etc.).
/// 2. Canonicalizes `destination_root` (creating it if needed).
/// 3. Verifies no intermediate existing directory component is a symlink escaping `destination_root`.
/// 4. Applies [`ConflictPolicy`] (`Rename`, `Overwrite`, `Skip`).
pub fn resolve_safe_destination(
    destination_root: &Path,
    untrusted_rel_path: &str,
    policy: ConflictPolicy,
) -> Result<ResolvedDestination, SecurityError> {
    let clean_rel = sanitize_relative_path(untrusted_rel_path)?;
    fs::create_dir_all(destination_root)?;
    let canon_root = fs::canonicalize(destination_root)?;

    let mut cur = canon_root.clone();
    let segments: Vec<&str> = clean_rel.split('/').collect();
    for (idx, seg) in segments.iter().enumerate() {
        cur.push(seg);
        let is_last = idx + 1 == segments.len();
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(SecurityError::UnsafePath(format!(
                    "refusing to traverse or overwrite symlink '{}'",
                    cur.display()
                )));
            }
            if !is_last {
                let canon_dir = fs::canonicalize(&cur)?;
                if !canon_dir.starts_with(&canon_root) {
                    return Err(SecurityError::UnsafePath(
                        "directory resolved outside destination root".into(),
                    ));
                }
            }
        }
    }

    // Double check assembled components contain only Normal segments.
    let rel_path = Path::new(&clean_rel);
    for comp in rel_path.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(SecurityError::UnsafePath(
                "non-normal path component rejected".into(),
            ));
        }
    }

    let final_candidate = canon_root.join(rel_path);
    if !final_candidate.starts_with(&canon_root) {
        return Err(SecurityError::UnsafePath(
            "destination escapes root boundary".into(),
        ));
    }

    if final_candidate.exists() {
        match policy {
            ConflictPolicy::Overwrite => Ok(ResolvedDestination::WriteTo(final_candidate)),
            ConflictPolicy::Skip => Ok(ResolvedDestination::SkipExisting(final_candidate)),
            ConflictPolicy::Rename => {
                let parent = final_candidate
                    .parent()
                    .unwrap_or(&canon_root);
                let stem = final_candidate
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file");
                let ext = final_candidate
                    .extension()
                    .and_then(|e| e.to_str());

                for n in 1u32..=10_000 {
                    let candidate_name = match ext {
                        Some(e) => format!("{stem} ({n}).{e}"),
                        None => format!("{stem} ({n})"),
                    };
                    let next = parent.join(candidate_name);
                    if !next.exists() {
                        return Ok(ResolvedDestination::WriteTo(next));
                    }
                }
                Err(SecurityError::UnsafePath(
                    "exhausted conflict rename suffixes".into(),
                ))
            }
        }
    } else {
        Ok(ResolvedDestination::WriteTo(final_candidate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_conflicts_and_blocks_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("report.pdf");
        fs::write(&existing, b"existing").unwrap();

        match resolve_safe_destination(dir.path(), "report.pdf", ConflictPolicy::Rename).unwrap() {
            ResolvedDestination::WriteTo(p) => {
                assert_eq!(p.file_name().unwrap().to_string_lossy(), "report (1).pdf");
            }
            other => panic!("unexpected: {other:?}"),
        }

        match resolve_safe_destination(dir.path(), "report.pdf", ConflictPolicy::Skip).unwrap() {
            ResolvedDestination::SkipExisting(p) => {
                assert_eq!(p.file_name().unwrap().to_string_lossy(), "report.pdf");
            }
            other => panic!("unexpected: {other:?}"),
        }

        assert!(resolve_safe_destination(dir.path(), "../evil.txt", ConflictPolicy::Overwrite).is_err());
        assert!(resolve_safe_destination(dir.path(), "CON.txt", ConflictPolicy::Overwrite).is_err());
    }
}
