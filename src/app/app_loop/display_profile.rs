//! `[[profiles]]` applied while Spaceman runs: which one the connected displays match, and the
//! shortcuts it gives. The displays are read only while the config has a profile. The workspace
//! displays it gives are the worker's (`WorkspaceRuntime::follow_profile`).

use crate::{
    config::{ConnectedDisplay, DisplayProfile, active_profile},
    shortcuts::Shortcuts,
};

use super::*;

/// How often the connected displays are compared, as `pause_on_builtin_display` does.
const DISPLAY_PROFILE_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub(super) struct ProfileSwitch {
    /// `[shortcuts]`, before any profile.
    base: Shortcuts,
    profiles: Vec<DisplayProfile>,
    /// The displays last read. A read that fails, as while they all sleep, keeps these.
    connected: Vec<ConnectedDisplay>,
    checked: Instant,
}

impl ProfileSwitch {
    pub(super) fn new(base: Shortcuts, profiles: Vec<DisplayProfile>) -> Self {
        let connected = read_displays(&profiles).unwrap_or_default();
        Self {
            base,
            profiles,
            connected,
            checked: Instant::now(),
        }
    }

    /// The matching profile's name.
    pub(super) fn active(&self) -> Option<&str> {
        self.profile().map(|profile| profile.name.as_str())
    }

    /// The shortcuts to run on the displays last read.
    pub(super) fn shortcuts(&self) -> Shortcuts {
        self.profile().map_or_else(
            || self.base.clone(),
            |profile| profile.shortcuts(&self.base),
        )
    }

    /// The first profile that matches the displays last read.
    pub(super) fn profile(&self) -> Option<&DisplayProfile> {
        active_profile(&self.profiles, &self.connected)
    }

    /// Takes the displays now connected. Whether another profile matches, or none does now.
    fn set_connected(&mut self, connected: Vec<ConnectedDisplay>) -> bool {
        let before = self.active().map(str::to_owned);
        self.connected = connected;
        self.active() != before.as_deref()
    }
}

/// The connected displays, or `None` when no profile needs them or macOS cannot say.
fn read_displays(profiles: &[DisplayProfile]) -> Option<Vec<ConnectedDisplay>> {
    if profiles.is_empty() {
        return None;
    }
    macos::outputs().ok().map(|outputs| outputs.connected())
}

impl MainThreadAgent {
    /// Takes `[shortcuts]` and `[[profiles]]` read from `config.toml`.
    pub(super) fn apply_profiles(&mut self, base: Shortcuts, profiles: Vec<DisplayProfile>) {
        self.profiles = ProfileSwitch {
            connected: read_displays(&profiles)
                .unwrap_or_else(|| std::mem::take(&mut self.profiles.connected)),
            base: base.clone(),
            profiles,
            checked: Instant::now(),
        };
        self.apply_shortcuts(base);
    }

    /// Applies a `[shortcuts]` table read from `config.toml`, on a Settings save or a hand edit,
    /// under the profile that matches the connected displays.
    /// A table that can't be registered leaves the previous hotkeys working and says why.
    pub fn apply_shortcuts(&mut self, shortcuts: Shortcuts) {
        self.profiles.base = shortcuts;
        self.run_shortcuts(self.profiles.shortcuts());
    }

    /// Follows displays being connected and disconnected.
    pub(super) fn tick_display_profile(&mut self) {
        if self.profiles.profiles.is_empty()
            || self.exit_intent.is_some()
            || self.profiles.checked.elapsed() < DISPLAY_PROFILE_INTERVAL
        {
            return;
        }
        self.profiles.checked = Instant::now();
        let Some(connected) = read_displays(&self.profiles.profiles) else {
            return;
        };
        if self.profiles.set_connected(connected) {
            log_event!(
                "display profile: {} ({} displays connected)",
                self.profiles.active().unwrap_or("none"),
                self.profiles.connected.len()
            );
            self.ui_dirty = true;
            // The worker moves the workspaces on its next command; ask for one now.
            self.events.invalidate();
            self.run_shortcuts(self.profiles.shortcuts());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKS: &str = r#"
version = 1
[shortcuts.bindings]
"alt+5" = "switch 5"
"alt+v" = "float"
[[workspaces]]
workspace = "S"
monitor = "Side"
[[profiles]]
name = "desk"
displays = 3
[profiles.bindings]
"alt+5" = "switch 5 S 9"
[[profiles]]
name = "laptop"
displays = 1
[profiles.bindings]
"alt+5" = "switch 2"
"alt+v" = "none"
"#;

    fn displays(names: &[&str]) -> Vec<ConnectedDisplay> {
        names
            .iter()
            .map(|name| ConnectedDisplay {
                id: format!("{name}-uuid"),
                name: (*name).to_owned(),
            })
            .collect()
    }

    fn command(switch: &ProfileSwitch, chord: &str) -> Option<String> {
        let chord = crate::shortcuts::parse_chord(chord).unwrap();
        switch
            .shortcuts()
            .binding(chord)
            .map(|command| command.map_or_else(|| "none".into(), |command| command.description()))
    }

    #[test]
    fn plugging_monitors_in_and_out_changes_what_a_key_does() {
        let config = crate::config::Config::parse(DESKS).unwrap();
        let mut switch = ProfileSwitch {
            base: config.shortcuts().clone(),
            profiles: config.profiles().to_vec(),
            connected: Vec::new(),
            checked: Instant::now(),
        };
        assert_eq!(switch.active(), None);

        assert!(switch.set_connected(displays(&["Main", "Side", "Top"])));
        assert_eq!(switch.active(), Some("desk"));
        assert_eq!(
            command(&switch, "alt+5").as_deref(),
            Some("switch workspaces 5, S, 9")
        );
        // A binding the profile leaves alone stays.
        assert_eq!(
            command(&switch, "alt+v").as_deref(),
            Some("toggle floating window")
        );

        // The same number of other displays is the same profile, so nothing re-registers.
        assert!(!switch.set_connected(displays(&["Main", "Side", "Other"])));

        assert!(switch.set_connected(displays(&["Built-in"])));
        assert_eq!(switch.active(), Some("laptop"));
        assert_eq!(
            command(&switch, "alt+5").as_deref(),
            Some("switch workspace 2")
        );
        assert_eq!(command(&switch, "alt+v").as_deref(), Some("none"));

        // No profile has two displays: `[shortcuts]` alone.
        assert!(switch.set_connected(displays(&["Built-in", "Side"])));
        assert_eq!(switch.active(), None);
        assert_eq!(switch.shortcuts(), *config.shortcuts());
    }
}
