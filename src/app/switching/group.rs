//! `switch 5 S F`: one shortcut shows several workspaces at once, each on the display it is
//! assigned to. The first is the one that takes focus; the rest only change what their displays
//! show. A member already on screen is left alone, and of two members on one display (a monitor
//! was unplugged and its workspaces fell back to `main`) only the earlier shows.

use std::collections::HashSet;

use super::super::commands::CommandOrigin;
use super::*;

impl<B: WorkspaceBackend> WorkspaceRuntime<B> {
    pub(in crate::app) fn switch_group(
        &mut self,
        group: &[WorkspaceId],
        outputs: macos::DisplayOutputs,
        cancelled: &AtomicBool,
        origin: CommandOrigin,
    ) -> Result<CycleStatus, WorkerError> {
        // Per-display numbers name the focused display's workspaces, so every member resolves
        // before the first switch moves focus. Nothing changes unless all of them can show.
        let mut displays = HashSet::new();
        let mut members = Vec::with_capacity(group.len());
        for &workspace in group {
            let workspace = self.resolve_switch_workspace(workspace, &outputs);
            let selector = self.ensure_managed_workspace(workspace)?;
            if displays.insert(outputs.resolve(&selector).id.clone()) {
                members.push(workspace);
            }
        }
        let (&primary, others) = members
            .split_first()
            .ok_or("A workspace group needs at least one workspace")?;
        let before = self.focus.history();
        let mut failed = 0;
        let mut failure = None;
        for &workspace in others {
            if self.is_visible(workspace, &outputs) {
                continue;
            }
            // Passive: the pointer follows only the focus the group ends on.
            match self.switch_resolved_workspace(
                workspace,
                outputs.clone(),
                cancelled,
                CommandOrigin::Passive,
            ) {
                Ok(status) => failed += status.failed,
                Err(WorkerError::Cancelled) => return Err(WorkerError::Cancelled),
                // One display that cannot switch keeps its workspace; the others still do.
                Err(error) => {
                    log_event!("switch group: workspace {workspace} failed: {error}");
                    failure.get_or_insert(error);
                }
            }
        }
        // Last, so focus lands here. With the whole group already up this is a plain repeat
        // press, which cycles the workspace's tiles.
        let mut status = self.switch_resolved_workspace(primary, outputs, cancelled, origin)?;
        // Option+Tab returns to where the group was pressed, not to a member passed on the way.
        self.focus.restore_previous_workspace(before);
        if let Some(error) = failure {
            return Err(error);
        }
        status.failed += failed;
        Ok(status)
    }
}
