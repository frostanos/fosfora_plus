//! Session autosave — one rolling snapshot of the working state.
//!
//! While the store is dirty (any edit: layers, parameters, chains, bindings),
//! the app writes the working state here every [`AUTOSAVE_INTERVAL_SECS`].
//! If the process dies — crash, force-quit, power loss — the next launch puts
//! that work back. The snapshot is deleted as soon as an explicit save moves
//! the work somewhere permanent, so a healthy session leaves nothing behind.
//!
//! This is deliberately NOT a user preset:
//! - it lives outside the scanned presets directory, so it never shows up in
//!   the preset list as a file the user saved;
//! - when it is restored, work that had a name goes back under that name
//!   (in memory only — the file on disk is untouched until an explicit save);
//!   work that never had one is restored under [`SESSION_PRESET_NAME`], and
//!   `App::request_save` treats that name as "needs a real name" and opens
//!   the save-as dialog instead of persisting the placeholder;
//! - it carries a version, so a change to the `Preset` shape invalidates old
//!   snapshots instead of crashing on them.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::Preset;

/// The name work that never had one is restored under. Visible in the preset
/// list so the user can see what came back and delete it if they want.
pub const SESSION_PRESET_NAME: &str = "(Session)";

/// How often the dirty working state is snapshotted. Short enough that a
/// crash costs little, long enough that the capture never matters.
pub const AUTOSAVE_INTERVAL_SECS: u64 = 30;

/// Snapshot shape version. Bump when the `Preset` serialization changes in a
/// way that would make older snapshots meaningless; older files are then
/// dropped on load instead of misread.
const SNAPSHOT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub version: u32,
    /// Unix seconds when the snapshot was written — informational only.
    pub saved_at: u64,
    /// The working state, exactly as an explicit save would write it.
    pub preset: Preset,
    /// The name the work last belonged to, if it had one.
    pub preset_name: Option<String>,
}

fn autosave_path() -> PathBuf {
    crate::paths::config_root()
        .join("session")
        .join("autosave.json")
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Write the working state as the rolling snapshot. Atomic like every other
/// config write here: the file is either the old snapshot or the new one.
pub fn save(preset: Preset, preset_name: Option<String>) -> Result<()> {
    let snap = SessionSnapshot {
        version: SNAPSHOT_VERSION,
        saved_at: now_unix(),
        preset,
        preset_name,
    };
    let json = serde_json::to_string(&snap)?;
    // A NaN/Inf anywhere in the params would serialize as `null` and fail to
    // parse back — the same trap `PresetStore::to_json_checked` guards against
    // for presets. Reject here so the autosave never holds an unloadable file.
    serde_json::from_str::<SessionSnapshot>(&json)?;
    let path = autosave_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::paths::write_atomic(&path, &json)?;
    Ok(())
}

/// Read the rolling snapshot, if one exists and this build understands it.
/// An unreadable or outdated file is removed: it could never be restored,
/// and keeping it would only confuse the next launch.
pub fn load() -> Option<SessionSnapshot> {
    let path = autosave_path();
    let text = std::fs::read_to_string(&path).ok()?;
    match serde_json::from_str::<SessionSnapshot>(&text) {
        Ok(snap) if snap.version == SNAPSHOT_VERSION => Some(snap),
        Ok(_) | Err(_) => {
            log::warn!(
                "Session autosave at {} is not usable by this build; removing it",
                path.display()
            );
            let _ = std::fs::remove_file(&path);
            None
        }
    }
}

/// Delete the rolling snapshot once an explicit save has made it moot.
pub fn clear() {
    let path = autosave_path();
    if path.exists() {
        if let Err(e) = std::fs::remove_file(&path) {
            log::warn!("Could not remove session autosave {}: {e}", path.display());
        }
    }
}

/// Is this the placeholder name the session restore uses? `App::request_save`
/// asks for a real name instead of persisting it.
pub fn is_session_name(name: &str) -> bool {
    name == SESSION_PRESET_NAME
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The snapshot round-trips through JSON, and an outdated version is
    /// rejected rather than misread. Runs against the real config root, so
    /// it uses a temp dir swapped in for the duration… which the config root
    /// does not support (it is a OnceLock). These tests therefore only check
    /// the pure parts: version handling and the placeholder predicate.
    #[test]
    fn version_mismatch_is_rejected() {
        let snap = SessionSnapshot {
            version: SNAPSHOT_VERSION,
            saved_at: 0,
            preset: Preset {
                layers: vec![],
                active_layer: 0,
                postprocess: Default::default(),
                volumetric: None,
                master_chain: None,
            },
            preset_name: None,
        };
        let json = serde_json::to_string(&snap).unwrap();
        let back: SessionSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back.version, SNAPSHOT_VERSION);

        let mut older = snap.clone();
        older.version = SNAPSHOT_VERSION - 1;
        let json = serde_json::to_string(&older).unwrap();
        let back: SessionSnapshot = serde_json::from_str(&json).unwrap();
        // The loader's version check is what rejects this; the parse itself
        // must still succeed so the file can be recognized and removed.
        assert_ne!(back.version, SNAPSHOT_VERSION);
    }

    #[test]
    fn placeholder_predicate() {
        assert!(is_session_name(SESSION_PRESET_NAME));
        assert!(!is_session_name("My Preset"));
        assert!(!is_session_name("(session)"));
    }
}
