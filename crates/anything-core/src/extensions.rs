//! Explicitly scoped extension traits and security gates for future ecosystem features.
//!
//! Neither folder synchronization nor remote browsing is silently active in v1:
//! remote browsing is strictly denied by default unless explicitly opted in and scoped
//! to an allowlisted directory root.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::CoreError;

/// Future folder synchronization planner interface (designed RFC; not enabled in v1).
pub trait FolderSyncPlanner: Send + Sync {
    fn plan_delta(&self, local_root: &Path, remote_root: &Path) -> Result<SyncPlanSummary, CoreError>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPlanSummary {
    pub files_to_upload: usize,
    pub files_to_download: usize,
    pub bytes_delta: u64,
}

/// Opt-in gate controlling remote folder browsing authorization.
#[derive(Debug, Clone, Default)]
pub struct RemoteBrowseGate {
    enabled: bool,
    authorized_roots: Vec<PathBuf>,
}

impl RemoteBrowseGate {
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            authorized_roots: Vec::new(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn authorize_root(&mut self, root: PathBuf) -> Result<(), CoreError> {
        let canon = std::fs::canonicalize(&root)?;
        if !self.authorized_roots.contains(&canon) {
            self.authorized_roots.push(canon);
        }
        Ok(())
    }

    pub fn revoke_all(&mut self) {
        self.enabled = false;
        self.authorized_roots.clear();
    }

    /// Verifies whether `peer_allows_browse` and an explicit allowlisted root permit access.
    pub fn check_access(&self, peer_allows_browse: bool, target: &Path) -> Result<PathBuf, CoreError> {
        if !self.enabled || !peer_allows_browse {
            return Err(CoreError::PermissionDenied(
                "remote browsing is disabled by default and requires explicit opt-in".into(),
            ));
        }
        let canon = std::fs::canonicalize(target)?;
        if self
            .authorized_roots
            .iter()
            .any(|root| canon.starts_with(root))
        {
            Ok(canon)
        } else {
            Err(CoreError::PermissionDenied(
                "target path is outside explicitly authorized remote-browse folders".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_browse_denied_by_default_and_scoped_to_authorized_roots() {
        let dir = tempfile::tempdir().unwrap();
        let allowed = dir.path().join("shared");
        let secret = dir.path().join("private");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&secret).unwrap();

        let mut gate = RemoteBrowseGate::disabled();
        assert!(gate.check_access(true, &allowed).is_err());

        gate.set_enabled(true);
        gate.authorize_root(allowed.clone()).unwrap();
        assert!(gate.check_access(false, &allowed).is_err());
        assert!(gate.check_access(true, &allowed).is_ok());
        assert!(gate.check_access(true, &secret).is_err());
    }
}
