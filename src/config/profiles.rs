//! `[[profiles]]`: shortcuts and workspace displays that apply only while certain displays are
//! connected, so one key can do something else at a three-monitor desk than on the laptop alone,
//! and each desk can spread the workspaces over its own monitors. Profiles are ordered and the
//! first match wins, as with `[[rules]]`.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};

use super::Config;
use crate::{
    DisplaySelector, WorkspaceId,
    shortcuts::{Binding, Shortcuts, parse_bindings},
};

/// `displays` as written: how many are connected, or which.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    untagged,
    expecting = "displays must be a number of displays or a list of their names"
)]
pub enum ProfileDisplays {
    /// Exactly this many displays, a built-in one included.
    Count(usize),
    /// All of these are connected, each an exact name or UUID from `spaceman displays`. Others
    /// may be connected too.
    Named(Vec<String>),
}

impl ProfileDisplays {
    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Count(0) => Err("displays must be at least 1".into()),
            Self::Count(_) => Ok(()),
            Self::Named(names) if names.is_empty() => {
                Err("displays must name at least one display".into())
            }
            Self::Named(names) => {
                for (index, name) in names.iter().enumerate() {
                    if name.trim().is_empty() {
                        return Err("displays cannot contain an empty name".into());
                    }
                    if !matches!(DisplaySelector::parse(name), DisplaySelector::Preferred(_)) {
                        return Err(format!(
                            "displays needs a display name or UUID, got {name:?}"
                        ));
                    }
                    if names[..index].contains(name) {
                        return Err(format!("displays lists {name:?} twice"));
                    }
                }
                Ok(())
            }
        }
    }

    fn check(&self, connected: &[ConnectedDisplay]) -> ProfileMatch {
        match self {
            Self::Count(count) if connected.len() == *count => ProfileMatch::Matches,
            Self::Count(count) => ProfileMatch::Count {
                wanted: *count,
                connected: connected.len(),
            },
            Self::Named(names) => {
                let missing = absent(names.iter().map(String::as_str), connected);
                if missing.is_empty() {
                    ProfileMatch::Matches
                } else {
                    ProfileMatch::Missing(missing)
                }
            }
        }
    }
}

/// A connected display, by what a profile can call it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectedDisplay {
    pub id: String,
    pub name: String,
}

/// Whether a profile's `displays` are connected, or why not.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProfileMatch {
    Matches,
    /// These named displays are not connected.
    Missing(Vec<String>),
    Count {
        wanted: usize,
        connected: usize,
    },
}

/// The `names` that are the name or UUID of no `connected` display.
fn absent<'a>(names: impl Iterator<Item = &'a str>, connected: &[ConnectedDisplay]) -> Vec<String> {
    let mut absent: Vec<String> = Vec::new();
    for name in names {
        let present = connected
            .iter()
            .any(|display| display.id == name || display.name == name);
        if !present && !absent.iter().any(|known| known == name) {
            absent.push(name.to_owned());
        }
    }
    absent
}

/// The profile picked by hand in Settings, by name, over the one that matches the displays. One
/// handle is shared by the main thread, whose shortcuts follow it and which drops the choice once
/// the displays change, and the worker, whose workspaces follow it.
#[derive(Clone, Debug, Default)]
pub(crate) struct ChosenProfile(Arc<Mutex<Option<String>>>);

impl ChosenProfile {
    pub(crate) fn get(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn set(&self, name: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = name;
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawProfile {
    name: String,
    displays: ProfileDisplays,
    #[serde(default)]
    bindings: BTreeMap<String, String>,
    #[serde(default)]
    monitors: BTreeMap<String, Vec<WorkspaceId>>,
}

/// One `[[profiles]]` entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DisplayProfile {
    pub name: String,
    displays: ProfileDisplays,
    bindings: Vec<Binding>,
    monitors: Vec<(WorkspaceId, DisplaySelector)>,
}

impl DisplayProfile {
    /// The bindings it lays over `[shortcuts]`, in chord order as written.
    #[must_use]
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Whether its `displays` are among the `connected` ones, or why not.
    #[must_use]
    pub fn check(&self, connected: &[ConnectedDisplay]) -> ProfileMatch {
        self.displays.check(connected)
    }

    /// The displays its `monitors` name that are not `connected`: a laptop with its lid closed,
    /// or a misspelled name. Their workspaces are on the main display.
    #[must_use]
    pub fn absent_monitors(&self, connected: &[ConnectedDisplay]) -> Vec<String> {
        let named = self
            .monitors
            .iter()
            .map(|(_, selector)| selector)
            .filter(|selector| matches!(selector, DisplaySelector::Preferred(_)))
            .map(DisplaySelector::as_str);
        absent(named, connected)
    }

    /// The workspaces it puts on a display of its own choosing, and that display.
    #[must_use]
    pub fn monitors(&self) -> &[(WorkspaceId, DisplaySelector)] {
        &self.monitors
    }

    /// The display it puts `workspace` on, if it does.
    #[must_use]
    pub fn monitor(&self, workspace: WorkspaceId) -> Option<&DisplaySelector> {
        monitor_in(&self.monitors, workspace)
    }

    /// `base` with this profile's bindings in place of any on the same chords.
    #[must_use]
    pub fn shortcuts(&self, base: &Shortcuts) -> Shortcuts {
        let mut shortcuts = base.clone();
        shortcuts.bindings.retain(|binding| {
            !self
                .bindings
                .iter()
                .any(|replacement| replacement.chord == binding.chord)
        });
        shortcuts.bindings.extend(self.bindings.iter().cloned());
        shortcuts
    }
}

fn monitor_in(
    monitors: &[(WorkspaceId, DisplaySelector)],
    workspace: WorkspaceId,
) -> Option<&DisplaySelector> {
    monitors
        .iter()
        .find(|(listed, _)| *listed == workspace)
        .map(|(_, selector)| selector)
}

fn parse_monitors(
    table: BTreeMap<String, Vec<WorkspaceId>>,
) -> Result<Vec<(WorkspaceId, DisplaySelector)>, String> {
    let mut monitors: Vec<(WorkspaceId, DisplaySelector)> = Vec::new();
    for (monitor, workspaces) in table {
        if monitor.trim().is_empty() {
            return Err("monitors cannot contain an empty display name".into());
        }
        if workspaces.is_empty() {
            return Err(format!("monitors gives {monitor:?} no workspace"));
        }
        for workspace in workspaces {
            if monitor_in(&monitors, workspace).is_some() {
                return Err(format!("monitors lists workspace {workspace} twice"));
            }
            monitors.push((workspace, DisplaySelector::parse(&monitor)));
        }
    }
    Ok(monitors)
}

pub(super) fn parse(
    profiles: Vec<RawProfile>,
    base: &Shortcuts,
) -> Result<Vec<DisplayProfile>, String> {
    let mut parsed: Vec<DisplayProfile> = Vec::with_capacity(profiles.len());
    for RawProfile {
        name,
        displays,
        bindings,
        monitors,
    } in profiles
    {
        if name.trim().is_empty() {
            return Err("profile name cannot be empty".into());
        }
        if parsed.iter().any(|profile| profile.name == name) {
            return Err(format!("profile {name:?} is configured more than once"));
        }
        let in_profile = |error| format!("profile {name:?}: {error}");
        displays.validate().map_err(in_profile)?;
        if bindings.is_empty() && monitors.is_empty() {
            return Err(in_profile("needs bindings or monitors".into()));
        }
        let bindings = parse_bindings(bindings).map_err(in_profile)?;
        let profile = DisplayProfile {
            name: name.clone(),
            displays,
            bindings,
            monitors: parse_monitors(monitors).map_err(in_profile)?,
        };
        profile
            .shortcuts(base)
            .require_a_command()
            .map_err(in_profile)?;
        parsed.push(profile);
    }
    Ok(parsed)
}

/// The first profile that matches the `connected` displays.
#[must_use]
pub fn active_profile<'a>(
    profiles: &'a [DisplayProfile],
    connected: &[ConnectedDisplay],
) -> Option<&'a DisplayProfile> {
    profiles
        .iter()
        .find(|profile| profile.check(connected) == ProfileMatch::Matches)
}

/// The profile picked by hand while the config still has it, or else [`active_profile`].
pub(crate) fn current_profile<'a>(
    profiles: &'a [DisplayProfile],
    connected: &[ConnectedDisplay],
    chosen: &ChosenProfile,
) -> Option<&'a DisplayProfile> {
    chosen
        .get()
        .and_then(|name| profiles.iter().find(|profile| profile.name == name))
        .or_else(|| active_profile(profiles, connected))
}

/// The matching profile's workspace displays while it is active.
#[derive(Clone, Debug)]
pub(super) struct ActiveMonitors {
    profile: String,
    /// The profile's own, then changed by moving a workspace by hand. Such a move is not saved:
    /// the next time the profile becomes active it puts the workspace back.
    monitors: Vec<(WorkspaceId, DisplaySelector)>,
}

impl ActiveMonitors {
    fn of(profile: &DisplayProfile) -> Self {
        Self {
            profile: profile.name.clone(),
            monitors: profile.monitors.clone(),
        }
    }

    pub(super) fn get(&self, workspace: WorkspaceId) -> Option<&DisplaySelector> {
        monitor_in(&self.monitors, workspace)
    }
}

impl Config {
    /// The handle that picks a profile by hand; it stays with every config that replaces this one.
    pub(crate) const fn chosen_profile(&self) -> &ChosenProfile {
        &self.chosen_profile
    }

    /// The active profile's name.
    pub(crate) fn active_profile_name(&self) -> Option<&str> {
        self.active_monitors
            .as_ref()
            .map(|active| active.profile.as_str())
    }

    /// Whether [`Self::select_profile`] would change the active profile.
    pub(crate) fn profile_changes(&self, connected: &[ConnectedDisplay]) -> bool {
        let next = current_profile(&self.profiles, connected, &self.chosen_profile);
        next.map(|profile| profile.name.as_str()) != self.active_profile_name()
    }

    /// Takes the workspace displays of the profile that matches the `connected` displays.
    pub(crate) fn select_profile(&mut self, connected: &[ConnectedDisplay]) {
        if self.profile_changes(connected) {
            self.active_monitors = current_profile(&self.profiles, connected, &self.chosen_profile)
                .map(ActiveMonitors::of);
        }
    }

    /// Carries the active profile over a config reload: the one that matches the `connected`
    /// displays, or while those are unknown the one active before. Workspaces moved by hand stay
    /// where they are unless the edit changed that profile's own displays.
    pub(crate) fn resume_profile(&mut self, before: &Self, connected: Option<&[ConnectedDisplay]>) {
        self.chosen_profile = before.chosen_profile.clone();
        match connected {
            Some(connected) => self.select_profile(connected),
            None => {
                self.active_monitors = before.own_profile().and_then(|active| {
                    let same = |profile: &&DisplayProfile| profile.name == active.name;
                    self.profiles.iter().find(same).map(ActiveMonitors::of)
                });
            }
        }
        if let (Some(now), Some(then)) = (self.own_profile(), before.own_profile())
            && now.name == then.name
            && now.monitors == then.monitors
        {
            self.active_monitors.clone_from(&before.active_monitors);
        }
    }

    fn own_profile(&self) -> Option<&DisplayProfile> {
        let name = self.active_profile_name()?;
        self.profiles.iter().find(|profile| profile.name == name)
    }

    /// Whether the active profile decides which display `workspace` is on.
    pub(crate) fn profile_places(&self, workspace: WorkspaceId) -> bool {
        self.active_monitors
            .as_ref()
            .is_some_and(|active| active.get(workspace).is_some())
    }

    /// Puts `workspace`, which the active profile places, on another display until the profile
    /// next becomes active.
    pub(super) fn move_in_profile(&mut self, workspace: WorkspaceId, selector: DisplaySelector) {
        let placed = self
            .active_monitors
            .iter_mut()
            .flat_map(|active| &mut active.monitors)
            .find(|(listed, _)| *listed == workspace);
        if let Some((_, current)) = placed {
            *current = selector;
        }
    }
}
