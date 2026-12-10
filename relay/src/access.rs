//! Who may use the relay: the passes, as the running server knows them, and the iroh relay's door, which lets in
//! only a Limoniter that shows a pass (iroh sends it as `Authorization: Bearer PASS` when it connects).

use crate::pass::{PASSES_FILE, Passes};
use crate::util;
use iroh_base::EndpointId;
use iroh_relay::server::{Access, AccessControl, ClientRequest, ConnectionId};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::SystemTime;

/// The passes by their hash, read again from `passes.json` whenever it changes (the `pass` and `revoke` commands
/// write it while the server runs).
pub(crate) struct PassIndex {
    path: PathBuf,
    by_hash: HashMap<String, String>,
    stamp: Option<(SystemTime, u64)>,
}

fn stamp_of(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl PassIndex {
    pub(crate) fn load(data: &Path) -> Result<PassIndex, String> {
        let mut index = PassIndex { path: data.join(PASSES_FILE), by_hash: HashMap::new(), stamp: None };
        index.reload(data)?;
        Ok(index)
    }

    /// Whether the file has changed since it was read.
    pub(crate) fn changed(&self) -> bool {
        stamp_of(&self.path) != self.stamp
    }

    /// Reads the passes again if the file has changed; gives whether it had.
    pub(crate) fn reload_if_changed(&mut self, data: &Path) -> bool {
        self.changed() && self.reload(data).is_ok()
    }

    fn reload(&mut self, data: &Path) -> Result<(), String> {
        let stamp = stamp_of(&self.path);
        let passes = Passes::load(data)?;
        self.by_hash = passes.active().map(|p| (p.hash.clone(), p.name.clone())).collect();
        self.stamp = stamp;
        Ok(())
    }

    pub(crate) fn name_for(&self, pass: &str) -> Option<String> {
        self.by_hash.get(&util::sha256_hex(pass.as_bytes())).cloned()
    }

    pub(crate) fn is_active(&self, name: &str) -> bool {
        self.by_hash.values().any(|n| n == name)
    }

    pub(crate) fn count(&self) -> usize {
        self.by_hash.len()
    }
}

/// Who's using the relay now: the iroh relay's connections, those waiting for envelopes, and when each pass was
/// last seen.
#[derive(Default)]
pub(crate) struct Online {
    pub(crate) relay: HashMap<ConnectionId, (String, EndpointId)>,
    pub(crate) waiting: HashMap<String, usize>,
    pub(crate) seen: HashMap<String, u64>,
}

/// The passes and who's online, shared by the mailbox and the iroh relay's door.
pub(crate) struct Gate {
    pub(crate) data: PathBuf,
    pub(crate) passes: RwLock<PassIndex>,
    pub(crate) online: Mutex<Online>,
}

impl Gate {
    /// Whose pass this is, if it's a working one. Passes made or revoked a moment ago count at once: the file is
    /// read again whenever it has changed (a look at its size and time, which costs next to nothing).
    pub(crate) fn check(&self, pass: &str) -> Option<String> {
        if pass.is_empty() {
            return None;
        }
        if self.passes.read().ok()?.changed() {
            self.passes.write().ok()?.reload_if_changed(&self.data);
        }
        let name = self.passes.read().ok()?.name_for(pass)?;
        self.seen(&name);
        Some(name)
    }

    fn seen(&self, name: &str) {
        if let Ok(mut online) = self.online.lock() {
            online.seen.insert(name.to_string(), util::now());
        }
    }
}

/// The iroh relay's door.
pub(crate) struct PassAccess(pub(crate) Arc<Gate>);

impl std::fmt::Debug for PassAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PassAccess")
    }
}

impl AccessControl for PassAccess {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        match request.auth_token().and_then(|pass| self.0.check(&pass)) {
            Some(name) => {
                if let Ok(mut online) = self.0.online.lock() {
                    online.relay.insert(request.connection_id(), (name, request.endpoint_id()));
                }
                Access::Allow
            }
            None => Access::Deny { reason: Some("This relay needs a Limoniter relay pass that's still working.".into()) },
        }
    }

    fn on_disconnect(&self, _endpoint_id: EndpointId, connection_id: ConnectionId) {
        if let Ok(mut online) = self.0.online.lock() {
            online.relay.remove(&connection_id);
        }
    }
}
