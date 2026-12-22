//! Workspace shortcut rows for Settings › Shortcuts: reflects `[shortcuts.bindings]`,
//! `defaults = false`, and `modifier` for numbered (1–10) and enabled named (A–Z, F1–F9) workspaces,
//! matching the hotkey planner's precedence (`src/hotkeys.rs`).

use spaceman::{
    WorkspaceId,
    shortcuts::{Chord, Command, Modifiers, Shortcuts, workspace_key},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceKind {
    Switch,
    Move,
}

impl WorkspaceKind {
    const fn key_prefix(self) -> &'static str {
        match self {
            Self::Switch => "switch",
            Self::Move => "move",
        }
    }

    const fn title_prefix(self) -> &'static str {
        match self {
            Self::Switch => "Switch to workspace",
            Self::Move => "Move window to workspace",
        }
    }

    const fn named_default_title(self) -> &'static str {
        match self {
            Self::Switch => "Switch to a named workspace",
            Self::Move => "Move window to a named workspace",
        }
    }

    const fn modifiers(self, base: Modifiers) -> Modifiers {
        match self {
            Self::Switch => base,
            Self::Move => base.with_shift(),
        }
    }
}

/// The keycap legend standing for every named workspace while none has a row of its own.
pub const NAMED_KEYCAP: &str = "A…Z, F1…F9";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RowKeys {
    /// A compact built-in range (for example `⌥` + `1…9, 0` or `⌥` + `A…Z, F1…F9`).
    Range(Vec<String>),
    /// Zero, one, or more explicit chords (rendered identically to catalog action rows, showing
    /// `Not set` when empty).
    Chords(Vec<Chord>),
}

/// How a workspace group's row key starts.
pub const GROUP_KEY: &str = "group-";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceRow {
    pub key: String,
    pub title: String,
    pub keys: RowKeys,
}

fn command_for(kind: WorkspaceKind, workspace: WorkspaceId) -> Command {
    match kind {
        WorkspaceKind::Switch => Command::Switch(workspace),
        WorkspaceKind::Move => Command::Move(workspace),
    }
}

fn default_chord(kind: WorkspaceKind, workspace: WorkspaceId, base: Modifiers) -> Chord {
    Chord {
        modifiers: kind.modifiers(base),
        key: workspace_key(workspace),
    }
}

/// Active chords that run `kind` on `workspace` under `shortcuts`, matching `HotkeyPlan`.
pub fn active_chords(
    shortcuts: &Shortcuts,
    kind: WorkspaceKind,
    workspace: WorkspaceId,
) -> Vec<Chord> {
    let command = command_for(kind, workspace);
    let mut chords: Vec<Chord> = shortcuts
        .bindings
        .iter()
        .filter(|binding| binding.command.as_ref() == Some(&command))
        .map(|binding| binding.chord)
        .collect();
    let default = default_chord(kind, workspace, shortcuts.modifier);
    if shortcuts.defaults && shortcuts.binding(default).is_none() && !chords.contains(&default) {
        chords.push(default);
    }
    chords
}

/// The keys that switch to `workspace` as one run of keycaps ("⌃⌥0"), from the first chord
/// that does it; `None` when no shortcut does.
pub fn switch_keys(shortcuts: &Shortcuts, workspace: WorkspaceId) -> Option<String> {
    active_chords(shortcuts, WorkspaceKind::Switch, workspace)
        .first()
        .map(|chord| chord.keycaps().concat())
}

/// Whether `workspace`'s own switch key runs a group that shows it (`"alt+5" = "switch 5 S"`).
/// The group's row covers that key, so a row saying the workspace has none would mislead.
fn switched_by_its_group(
    shortcuts: &Shortcuts,
    kind: WorkspaceKind,
    workspace: WorkspaceId,
) -> bool {
    let default = default_chord(kind, workspace, shortcuts.modifier);
    kind == WorkspaceKind::Switch
        && matches!(
            shortcuts.binding(default),
            Some(Some(Command::SwitchGroup(group))) if group.contains(&workspace)
        )
}

/// `Switch to workspaces 5, S`: a group as Settings names it.
pub fn group_title(group: &[WorkspaceId]) -> String {
    let names: Vec<_> = group.iter().map(ToString::to_string).collect();
    format!("Switch to workspaces {}", names.join(", "))
}

/// One row per workspace group bound in `config.toml`, with every chord that runs it.
fn group_rows(shortcuts: &Shortcuts) -> Vec<WorkspaceRow> {
    let mut groups: Vec<(&[WorkspaceId], Vec<Chord>)> = Vec::new();
    for binding in &shortcuts.bindings {
        let Some(Command::SwitchGroup(group)) = &binding.command else {
            continue;
        };
        match groups.iter_mut().find(|(known, _)| known == group) {
            Some((_, chords)) => chords.push(binding.chord),
            None => groups.push((group, vec![binding.chord])),
        }
    }
    groups
        .into_iter()
        .map(|(group, chords)| {
            let names: Vec<_> = group.iter().map(ToString::to_string).collect();
            WorkspaceRow {
                key: format!("{GROUP_KEY}{}", names.join("-")),
                title: group_title(group),
                keys: RowKeys::Chords(chords),
            }
        })
        .collect()
}

/// All workspace rows for the Workspaces card in Settings › Shortcuts: numbered Switch and Move,
/// then named Switch and Move, then workspace groups.
pub fn rows(shortcuts: &Shortcuts, named: &[WorkspaceId]) -> Vec<WorkspaceRow> {
    let mut out = Vec::new();
    for kind in [WorkspaceKind::Switch, WorkspaceKind::Move] {
        out.extend(numbered_rows(shortcuts, kind, None));
    }
    for kind in [WorkspaceKind::Switch, WorkspaceKind::Move] {
        out.extend(named_rows(shortcuts, named, kind, None));
    }
    out.extend(group_rows(shortcuts));
    out
}

/// The rows `running` shows for the workspaces `saved` gives no row at all (with
/// `defaults = false`, those it binds nothing to) while `running` still runs a chord for them,
/// grouped as `running`'s own rows group them. Empty when `saved` keeps its built-ins, since then
/// every workspace already has a saved row.
pub fn running_only_rows(
    running: &Shortcuts,
    saved: &Shortcuts,
    named: &[WorkspaceId],
) -> Vec<WorkspaceRow> {
    if saved.defaults {
        return Vec::new();
    }
    let kinds = [WorkspaceKind::Switch, WorkspaceKind::Move];
    let only = |kind: WorkspaceKind| {
        move |workspace: WorkspaceId| {
            active_chords(saved, kind, workspace).is_empty()
                && !active_chords(running, kind, workspace).is_empty()
        }
    };
    let mut out = Vec::new();
    for kind in kinds {
        out.extend(numbered_rows(running, kind, Some(&only(kind))));
    }
    for kind in kinds {
        out.extend(named_rows(running, named, kind, Some(&only(kind))));
    }
    out
}

/// Keeps only the workspaces it accepts; `None` keeps every one.
type Include<'a> = Option<&'a dyn Fn(WorkspaceId) -> bool>;

fn numbered_rows(
    shortcuts: &Shortcuts,
    kind: WorkspaceKind,
    include: Include<'_>,
) -> Vec<WorkspaceRow> {
    let mut default_numbers = Vec::new();
    let mut entries: Vec<(u8, WorkspaceRow)> = Vec::new();

    for workspace in WorkspaceId::numbered() {
        let Some(number) = workspace.number() else {
            continue;
        };
        if include.is_some_and(|include| !include(workspace)) {
            continue;
        }
        let default = default_chord(kind, workspace, shortcuts.modifier);
        let chords = active_chords(shortcuts, kind, workspace);
        if shortcuts.defaults && chords == [default] {
            default_numbers.push(number);
        } else if chords.is_empty() && switched_by_its_group(shortcuts, kind, workspace) {
            continue;
        } else if shortcuts.defaults || !chords.is_empty() {
            entries.push((
                number,
                WorkspaceRow {
                    key: format!("{}-{number}", kind.key_prefix()),
                    title: format!("{} {number}", kind.title_prefix()),
                    keys: RowKeys::Chords(chords),
                },
            ));
        }
    }

    if let Some(&first) = default_numbers.first() {
        let mut caps = kind.modifiers(shortcuts.modifier).keycaps();
        caps.push(format_number_keycap(&default_numbers));
        entries.push((
            first,
            WorkspaceRow {
                key: kind.key_prefix().to_owned(),
                title: format!(
                    "{} {}",
                    kind.title_prefix(),
                    format_number_ranges(&default_numbers)
                ),
                keys: RowKeys::Range(caps),
            },
        ));
    }

    entries.sort_by_key(|(first, _)| *first);
    entries.into_iter().map(|(_, row)| row).collect()
}

fn named_rows(
    shortcuts: &Shortcuts,
    named: &[WorkspaceId],
    kind: WorkspaceKind,
    include: Include<'_>,
) -> Vec<WorkspaceRow> {
    let mut defaults: Vec<WorkspaceId> = Vec::new();
    let mut entries: Vec<(WorkspaceId, WorkspaceRow)> = Vec::new();

    for &workspace in named {
        if !workspace.is_named() {
            continue;
        }
        if include.is_some_and(|include| !include(workspace)) {
            continue;
        }
        let default = default_chord(kind, workspace, shortcuts.modifier);
        let chords = active_chords(shortcuts, kind, workspace);
        if shortcuts.defaults && chords == [default] {
            defaults.push(workspace);
        } else if chords.is_empty() && switched_by_its_group(shortcuts, kind, workspace) {
            continue;
        } else if shortcuts.defaults || !chords.is_empty() {
            entries.push((
                workspace,
                WorkspaceRow {
                    key: format!("{}-{workspace}", kind.key_prefix()),
                    title: format!("{} {workspace}", kind.title_prefix()),
                    keys: RowKeys::Chords(chords),
                },
            ));
        }
    }

    // The generic A…Z, F1…F9 row names no workspace, so a filtered list never shows it.
    if include.is_none() && shortcuts.defaults && entries.is_empty() {
        let mut caps = kind.modifiers(shortcuts.modifier).keycaps();
        caps.push(NAMED_KEYCAP.into());
        return vec![WorkspaceRow {
            key: format!("{}-named", kind.key_prefix()),
            title: kind.named_default_title().to_owned(),
            keys: RowKeys::Range(caps),
        }];
    }

    if let Some(&first) = defaults.first() {
        let joined = defaults
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let mut caps = kind.modifiers(shortcuts.modifier).keycaps();
        caps.push(joined.clone());
        entries.push((
            first,
            WorkspaceRow {
                key: format!("{}-named", kind.key_prefix()),
                title: format!("{} {joined}", kind.title_prefix()),
                keys: RowKeys::Range(caps),
            },
        ));
    }

    entries.sort_by_key(|(first, _)| *first);
    entries.into_iter().map(|(_, row)| row).collect()
}

/// Formats sorted workspace numbers `1..=10` as compact title ranges: `1–10`, `2–10`, `1–2, 4–10`.
fn format_number_ranges(numbers: &[u8]) -> String {
    consecutive_runs(numbers)
        .into_iter()
        .map(|(start, end)| {
            if start == end {
                start.to_string()
            } else {
                format!("{start}–{end}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Formats sorted workspace numbers `1..=10` as physical number-row keycaps: `1…9, 0`, `2…9, 0`.
fn format_number_keycap(numbers: &[u8]) -> String {
    let digits: Vec<u8> = numbers.iter().copied().filter(|&n| n < 10).collect();
    let mut parts: Vec<String> = consecutive_runs(&digits)
        .into_iter()
        .map(|(start, end)| match end - start {
            0 => start.to_string(),
            1 => format!("{start}, {end}"),
            _ => format!("{start}…{end}"),
        })
        .collect();
    if numbers.contains(&10) {
        parts.push("0".into());
    }
    parts.join(", ")
}

fn consecutive_runs(numbers: &[u8]) -> Vec<(u8, u8)> {
    let mut runs: Vec<(u8, u8)> = Vec::new();
    for &n in numbers {
        if let Some((_, end)) = runs.last_mut()
            && n == *end + 1
        {
            *end = n;
            continue;
        }
        runs.push((n, n));
    }
    runs
}

#[cfg(test)]
mod tests {
    use spaceman::shortcuts::parse_chord;

    use super::*;

    fn parse(body: &str) -> Shortcuts {
        spaceman::config::Config::parse(&format!("version = 1\n{body}"))
            .unwrap()
            .shortcuts()
            .clone()
    }

    fn chord(source: &str) -> Chord {
        parse_chord(source).unwrap()
    }

    #[test]
    fn default_config_keeps_compact_workspace_family_rows() {
        let rows = rows(&Shortcuts::default(), &[]);
        assert_eq!(
            rows,
            vec![
                WorkspaceRow {
                    key: "switch".into(),
                    title: "Switch to workspace 1–10".into(),
                    keys: RowKeys::Range(vec!["⌥".into(), "1…9, 0".into()]),
                },
                WorkspaceRow {
                    key: "move".into(),
                    title: "Move window to workspace 1–10".into(),
                    keys: RowKeys::Range(vec!["⌥".into(), "⇧".into(), "1…9, 0".into()]),
                },
                WorkspaceRow {
                    key: "switch-named".into(),
                    title: "Switch to a named workspace".into(),
                    keys: RowKeys::Range(vec!["⌥".into(), NAMED_KEYCAP.into()]),
                },
                WorkspaceRow {
                    key: "move-named".into(),
                    title: "Move window to a named workspace".into(),
                    keys: RowKeys::Range(vec!["⌥".into(), "⇧".into(), NAMED_KEYCAP.into()]),
                },
            ]
        );
    }

    #[test]
    fn rebinding_workspace_1_shows_replacement_and_omits_unbound_option_1() {
        let rebound =
            parse("[shortcuts.bindings]\n\"alt+1\" = \"none\"\n\"ctrl+alt+1\" = \"switch 1\"\n");
        let ws1 = WorkspaceId::new(1).unwrap();
        let ws2 = WorkspaceId::new(2).unwrap();
        assert_eq!(
            active_chords(&rebound, WorkspaceKind::Switch, ws1),
            vec![chord("ctrl+alt+1")]
        );
        assert_eq!(
            active_chords(&rebound, WorkspaceKind::Switch, ws2),
            vec![chord("alt+2")]
        );

        let list = rows(&rebound, &[]);
        assert_eq!(
            list[0],
            WorkspaceRow {
                key: "switch-1".into(),
                title: "Switch to workspace 1".into(),
                keys: RowKeys::Chords(vec![chord("ctrl+alt+1")]),
            }
        );
        assert_eq!(
            list[1],
            WorkspaceRow {
                key: "switch".into(),
                title: "Switch to workspace 2–10".into(),
                keys: RowKeys::Range(vec!["⌥".into(), "2…9, 0".into()]),
            }
        );
        // Move family is untouched.
        assert_eq!(list[2].title, "Move window to workspace 1–10");

        // Removing both bindings restores the default Option+1..0 family row.
        let restored = rows(&parse(""), &[]);
        assert_eq!(restored[0].title, "Switch to workspace 1–10");
        assert_eq!(
            restored[0].keys,
            RowKeys::Range(vec!["⌥".into(), "1…9, 0".into()])
        );
    }

    #[test]
    fn unbinding_or_stealing_a_workspace_chord_shows_not_set_and_splits_the_range() {
        let unbound = parse("[shortcuts.bindings]\n\"alt+3\" = \"none\"\n");
        let list = rows(&unbound, &[]);
        assert_eq!(
            list[0],
            WorkspaceRow {
                key: "switch".into(),
                title: "Switch to workspace 1–2, 4–10".into(),
                keys: RowKeys::Range(vec!["⌥".into(), "1, 2, 4…9, 0".into()]),
            }
        );
        assert_eq!(
            list[1],
            WorkspaceRow {
                key: "switch-3".into(),
                title: "Switch to workspace 3".into(),
                keys: RowKeys::Chords(vec![]),
            }
        );
    }

    #[test]
    fn stealing_workspace_10_chord_omits_0_from_the_default_range() {
        let stolen = parse("[shortcuts.bindings]\n\"alt+0\" = \"float\"\n");
        let list = rows(&stolen, &[]);
        assert_eq!(
            list[0],
            WorkspaceRow {
                key: "switch".into(),
                title: "Switch to workspace 1–9".into(),
                keys: RowKeys::Range(vec!["⌥".into(), "1…9".into()]),
            }
        );
        assert_eq!(
            list[1],
            WorkspaceRow {
                key: "switch-10".into(),
                title: "Switch to workspace 10".into(),
                keys: RowKeys::Chords(vec![]),
            }
        );
    }

    #[test]
    fn defaults_false_still_shows_explicit_workspace_bindings() {
        let custom = parse(
            "[shortcuts]\ndefaults = false\n[shortcuts.bindings]\n\"ctrl+alt+1\" = \"switch 1\"\n\"ctrl+alt+shift+1\" = \"move 1\"\n",
        );
        assert_eq!(
            rows(&custom, &[]),
            vec![
                WorkspaceRow {
                    key: "switch-1".into(),
                    title: "Switch to workspace 1".into(),
                    keys: RowKeys::Chords(vec![chord("ctrl+alt+1")]),
                },
                WorkspaceRow {
                    key: "move-1".into(),
                    title: "Move window to workspace 1".into(),
                    keys: RowKeys::Chords(vec![chord("ctrl+alt+shift+1")]),
                },
            ]
        );
    }

    #[test]
    fn rebinding_an_enabled_named_workspace_updates_the_named_rows() {
        let rebound =
            parse("[shortcuts.bindings]\n\"alt+a\" = \"none\"\n\"ctrl+alt+a\" = \"switch A\"\n");
        let named = [
            WorkspaceId::named('A').unwrap(),
            WorkspaceId::named('D').unwrap(),
        ];
        let list = rows(&rebound, &named);
        assert_eq!(
            list[2],
            WorkspaceRow {
                key: "switch-A".into(),
                title: "Switch to workspace A".into(),
                keys: RowKeys::Chords(vec![chord("ctrl+alt+a")]),
            }
        );
        assert_eq!(
            list[3],
            WorkspaceRow {
                key: "switch-named".into(),
                title: "Switch to workspace D".into(),
                keys: RowKeys::Range(vec!["⌥".into(), "D".into()]),
            }
        );
        assert_eq!(list[4].title, "Move window to a named workspace");
    }

    #[test]
    fn function_key_workspaces_list_after_the_letters() {
        let named = [
            WorkspaceId::named('D').unwrap(),
            WorkspaceId::function(1).unwrap(),
            WorkspaceId::function(3).unwrap(),
        ];
        let list = rows(
            &parse("[shortcuts.bindings]\n\"alt+f3\" = \"none\"\n"),
            &named,
        );
        assert_eq!(list[2].title, "Switch to workspace D, F1");
        assert_eq!(
            list[2].keys,
            RowKeys::Range(vec!["⌥".into(), "D, F1".into()])
        );
        assert_eq!(list[3].title, "Switch to workspace F3");
        assert_eq!(list[3].keys, RowKeys::Chords(Vec::new()));
        // Nothing about Move was changed, so it keeps the one row for every name.
        assert_eq!(list[4].title, "Move window to a named workspace");
        assert_eq!(
            list[4].keys,
            RowKeys::Range(vec!["⌥".into(), "⇧".into(), NAMED_KEYCAP.into()])
        );
    }

    #[test]
    fn a_workspace_group_has_its_own_row_in_place_of_an_unset_one() {
        let shortcuts = parse(
            "[shortcuts.bindings]\n\"alt+5\" = \"switch 5 S\"\n\"ctrl+alt+g\" = \"switch 5 S\"\n\"alt+6\" = \"switch 7 8\"\n",
        );
        let list = rows(&shortcuts, &[WorkspaceId::named('S').unwrap()]);
        let titles: Vec<_> = list.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles[0], "Switch to workspace 1–4, 7–10");
        // Workspace 6's key shows other workspaces, so 6 really has no shortcut; 5's does show 5.
        assert_eq!(titles[1], "Switch to workspace 6");
        assert_eq!(list[1].keys, RowKeys::Chords(Vec::new()));
        assert!(!titles.contains(&"Switch to workspace 5"), "{titles:?}");
        let groups = &list[list.len() - 2..];
        assert_eq!(groups[0].title, "Switch to workspaces 5, S");
        assert_eq!(
            groups[0].keys,
            RowKeys::Chords(vec![chord("alt+5"), chord("ctrl+alt+g")])
        );
        assert_eq!(groups[1].title, "Switch to workspaces 7, 8");
    }

    #[test]
    fn a_rejected_defaults_off_table_lists_the_workspace_keys_that_still_run() {
        let saved = parse(
            "[shortcuts]\ndefaults = false\n[shortcuts.bindings]\n\"ctrl+alt+d\" = \"switch next\"\n",
        );
        // The saved table has no workspace rows, so the running family gets its own.
        assert!(rows(&saved, &[]).is_empty());
        let running = parse("[shortcuts]\nmodifier = \"ctrl+alt\"\n");
        let list = running_only_rows(&running, &saved, &[]);
        assert_eq!(
            list.iter()
                .map(|row| row.title.as_str())
                .collect::<Vec<_>>(),
            ["Switch to workspace 1–10", "Move window to workspace 1–10"]
        );
        assert_eq!(
            list[0].keys,
            RowKeys::Range(vec!["⌃".into(), "⌥".into(), "1…9, 0".into()])
        );

        // A rebound number shows its own chord; a disabled one runs nothing and gets no row.
        let running = parse(
            "[shortcuts.bindings]\n\"ctrl+alt+y\" = \"switch 2\"\n\"alt+2\" = \"none\"\n\"alt+8\" = \"none\"\n",
        );
        let switch: Vec<_> = running_only_rows(&running, &saved, &[])
            .into_iter()
            .filter(|row| row.key.starts_with("switch"))
            .collect();
        assert_eq!(
            switch,
            vec![
                WorkspaceRow {
                    key: "switch".into(),
                    title: "Switch to workspace 1, 3–7, 9–10".into(),
                    keys: RowKeys::Range(vec!["⌥".into(), "1, 3…7, 9, 0".into()]),
                },
                WorkspaceRow {
                    key: "switch-2".into(),
                    title: "Switch to workspace 2".into(),
                    keys: RowKeys::Chords(vec![chord("ctrl+alt+y")]),
                },
            ]
        );

        // A workspace the saved table still binds keeps its saved row and is not repeated.
        let saved_one = parse(
            "[shortcuts]\ndefaults = false\n[shortcuts.bindings]\n\"ctrl+alt+1\" = \"switch 1\"\n",
        );
        let running = parse("[shortcuts]\nmodifier = \"ctrl+alt\"\n");
        assert_eq!(
            running_only_rows(&running, &saved_one, &[])[0].title,
            "Switch to workspace 2–10"
        );
        // With the built-ins on, every workspace already has a saved row.
        assert!(running_only_rows(&running, &parse(""), &[]).is_empty());
    }

    #[test]
    fn shortcuts_pane_renders_rebound_and_unbound_workspace_rows() {
        let mut ui = crate::playground::blank_fixture();
        ui.doc = crate::rules::Doc::parse(
            "version = 1\n[shortcuts.bindings]\n\"alt+1\" = \"none\"\n\"ctrl+alt+1\" = \"switch 1\"\n\"alt+3\" = \"none\"\n",
        );
        let p = crate::controls::Paint::new(true, 2.0);
        let _ = super::super::pane(&ui, p);
    }
}
