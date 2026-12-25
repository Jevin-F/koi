//! Ending sessions together with the servers and watchers their agents
//! started in the background, which outlive the terminal otherwise: when a
//! session is closed, and when Koi quits.

use gpui_kit::*;
use koi_core::process_stop::{self, GRACE, Target};
use koi_core::resources::ProcessTable;
use koi_core::services::{Owner, session_targets};
use koi_core::{SessionId, Workspace};
use rust_i18n::t;

use super::WorkspaceView;

impl WorkspaceView {
    /// Captures conversation ids before removing the sessions, then closes
    /// their terminals and stops their processes in the background.
    pub(super) fn end_sessions(
        &mut self,
        remove: impl FnOnce(&mut Workspace) -> Vec<SessionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owners = self.owners(cx);
        let ids = remove(&mut self.workspace);
        let targets = targets(&owners, &ids);
        for id in &ids {
            self.running.remove(id);
        }
        let stopped = cx.background_spawn(async move { process_stop::stop(&targets?, GRACE) });
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = stopped.await {
                this.update_in(cx, |this, window, cx| {
                    this.report(t!("error.stop", error = error), window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Stops the processes of every session when Koi quits.
    pub(super) fn end_sessions_on_quit(cx: &mut Context<Self>) {
        cx.on_app_quit(|this, cx| {
            let ids: Vec<SessionId> = this.running.keys().copied().collect();
            // Nothing is left to report a failure in.
            let _ = targets(&this.owners(cx), &ids)
                .and_then(|targets| process_stop::stop(&targets, GRACE));
            async {}
        })
        .detach();
    }
}

/// List the processes while they are still below their terminals.
fn targets(owners: &[Owner], ids: &[SessionId]) -> std::io::Result<Vec<Target>> {
    if ids.is_empty() || owners.is_empty() {
        return Ok(Vec::new());
    }
    Ok(session_targets(&ProcessTable::read()?, owners, ids))
}
