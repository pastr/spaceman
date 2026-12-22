//! The active `[[profiles]]` entry in Settings › Shortcuts: its bindings, listed apart from the
//! rows below because those show and edit `[shortcuts]`, which the profile covers.

use rune::El;
use spaceman::{
    WorkspaceId,
    config::DisplayProfile,
    shortcuts::{Binding, Command, Shortcuts},
};

use super::{catalog, keys_face, workspaces::group_title};
use crate::controls::{self, Paint};

/// What a binding does, and a note when it turns a shortcut off.
#[derive(Debug, Eq, PartialEq)]
struct Row {
    title: String,
    note: Option<&'static str>,
}

fn describe(base: &Shortcuts, named: &[WorkspaceId], binding: &Binding) -> Row {
    let title = match &binding.command {
        Some(Command::SwitchGroup(group)) => group_title(group),
        Some(Command::Switch(workspace)) => format!("Switch to workspace {workspace}"),
        Some(command) => catalog::command_title(command),
        None => {
            return Row {
                title: catalog::occupant(base, named, binding.chord).map_or_else(
                    || "No shortcut".to_owned(),
                    |occupant| occupant.title().to_owned(),
                ),
                note: Some("Off in this profile"),
            };
        }
    };
    Row { title, note: None }
}

pub fn section(p: Paint, profile: &DisplayProfile, base: &Shortcuts, named: &[WorkspaceId]) -> El {
    let rows = profile
        .bindings()
        .iter()
        .enumerate()
        .map(|(index, binding)| {
            let Row { title, note } = describe(base, named, binding);
            controls::setting_row(
                p,
                &format!("profile-{index}-row"),
                &title,
                note.map(|note| (note.to_owned(), p.muted())),
                keys_face(p, &[binding.chord], false),
            )
        })
        .collect();
    controls::section_with(
        p,
        "display-profile",
        &format!("Display profile: {}", profile.name),
        controls::caption(p, "Overrides these keys below"),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use spaceman::config::Config;

    use super::*;

    #[test]
    fn each_binding_says_what_it_does_or_what_it_turns_off() {
        let config = Config::parse(
            r#"
version = 1
[[profiles]]
name = "laptop"
displays = 1
[profiles.bindings]
"alt+1" = "switch 2"
"alt+2" = "switch 5 S"
"alt+b" = "balance"
"alt+h" = "none"
"alt+w" = "resize width 1200"
"alt+z" = "none"
"#,
        )
        .unwrap();
        let rows: Vec<_> = config.profiles()[0]
            .bindings()
            .iter()
            .map(|binding| {
                let row = describe(config.shortcuts(), &[], binding);
                (row.title, row.note)
            })
            .collect();
        let off = Some("Off in this profile");
        assert_eq!(
            rows,
            [
                ("Switch to workspace 2".to_owned(), None),
                ("Switch to workspaces 5, S".to_owned(), None),
                ("Balance layout".to_owned(), None),
                ("Focus left".to_owned(), off),
                ("Resize focused window to 1200 wide".to_owned(), None),
                ("No shortcut".to_owned(), off),
            ]
        );
    }
}
