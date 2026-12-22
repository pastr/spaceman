//! `[[profiles]]`: which displays each one matches, and what a wrong one says.

use super::*;
use crate::shortcuts::parse_chord;

fn connected(names: &[&str]) -> Vec<ConnectedDisplay> {
    names
        .iter()
        .map(|name| ConnectedDisplay {
            id: format!("{name}-uuid"),
            name: (*name).to_owned(),
        })
        .collect()
}

fn active(config: &Config, names: &[&str]) -> Option<String> {
    active_profile(config.profiles(), &connected(names)).map(|profile| profile.name.clone())
}

#[test]
fn the_first_profile_that_matches_the_connected_displays_is_active() {
    let config = Config::parse(
        r#"
version = 1
[[profiles]]
name = "office"
displays = ["Dell A", "Dell B-uuid"]
bindings = { "alt+5" = "switch 5 6" }
[[profiles]]
name = "two"
displays = 2
bindings = { "alt+5" = "switch 5 7" }
"#,
    )
    .unwrap();
    // Named displays may come with others, by name or by UUID, in any order.
    assert_eq!(
        active(&config, &["Dell B", "Built-in", "Dell A"]).as_deref(),
        Some("office")
    );
    // Both match two Dells; the first listed wins.
    assert_eq!(
        active(&config, &["Dell A", "Dell B"]).as_deref(),
        Some("office")
    );
    assert_eq!(
        active(&config, &["Dell A", "Built-in"]).as_deref(),
        Some("two")
    );
    // A count is exact.
    assert_eq!(active(&config, &["Dell A"]), None);
    assert_eq!(active(&config, &["Dell A", "Built-in", "Other"]), None);
    assert_eq!(active(&config, &[]), None);
}

#[test]
fn a_profile_replaces_a_chord_however_it_is_spelled() {
    let config = Config::parse(
        r#"
version = 1
[shortcuts]
defaults = false
[shortcuts.bindings]
"alt+5" = "switch 5"
"alt+b" = "balance"
[[profiles]]
name = "desk"
displays = 3
bindings = { "option + 5" = "switch 5 6" }
"#,
    )
    .unwrap();
    let shortcuts = config.profiles()[0].shortcuts(config.shortcuts());
    assert_eq!(shortcuts.bindings.len(), 2);
    assert!(!shortcuts.defaults);
    let command = shortcuts.binding(parse_chord("alt+5").unwrap()).unwrap();
    assert_eq!(command.unwrap().description(), "switch workspaces 5, 6");
}

#[test]
fn a_wrong_profile_says_what_is_wrong() {
    let binding = "bindings = { \"alt+5\" = \"switch 5\" }";
    for (profile, message) in [
        (format!("displays = 1\n{binding}"), "missing field `name`"),
        (
            format!("name = \" \"\ndisplays = 1\n{binding}"),
            "name cannot be empty",
        ),
        (
            format!("name = \"a\"\n{binding}"),
            "missing field `displays`",
        ),
        (
            format!("name = \"a\"\ndisplays = 0\n{binding}"),
            "at least 1",
        ),
        (
            format!("name = \"a\"\ndisplays = []\n{binding}"),
            "at least one display",
        ),
        (
            format!("name = \"a\"\ndisplays = [\"\"]\n{binding}"),
            "empty name",
        ),
        (
            format!("name = \"a\"\ndisplays = [\"main\"]\n{binding}"),
            "name or UUID",
        ),
        (
            format!("name = \"a\"\ndisplays = [\"X\", \"X\"]\n{binding}"),
            "twice",
        ),
        (
            format!("name = \"a\"\ndisplays = \"X\"\n{binding}"),
            "a list of their names",
        ),
        (
            "name = \"a\"\ndisplays = 1\nbindings = {}".into(),
            "needs bindings or monitors",
        ),
        (
            "name = \"a\"\ndisplays = 1\nmonitors = { X = [1], Y = [2, 1] }".into(),
            "lists workspace 1 twice",
        ),
        (
            "name = \"a\"\ndisplays = 1\nmonitors = { X = [] }".into(),
            "no workspace",
        ),
        (
            "name = \"a\"\ndisplays = 1\nmonitors = { X = [\"F10\"] }".into(),
            "F1 through F9",
        ),
        (
            "name = \"a\"\ndisplays = 1\nbindings = { \"alt+5\" = \"explode\" }".into(),
            "profile \"a\": shortcut \"alt+5\": unknown command",
        ),
        (
            format!(
                "name = \"a\"\ndisplays = 1\n{binding}\n[[profiles]]\nname = \"a\"\ndisplays = 2\n{binding}"
            ),
            "more than once",
        ),
    ] {
        let error = Config::parse(&format!("version = 1\n[[profiles]]\n{profile}")).unwrap_err();
        assert!(error.contains(message), "{profile}: {error}");
    }
    // Unbinding the only shortcut would leave tiling with none.
    let error = Config::parse(
        "version = 1\n[shortcuts]\ndefaults = false\nbindings = { \"alt+b\" = \"balance\" }\n\
         [[profiles]]\nname = \"a\"\ndisplays = 1\nbindings = { \"alt+b\" = \"none\" }\n",
    )
    .unwrap_err();
    assert!(error.contains("needs at least one binding"), "{error}");
}

#[test]
fn a_matching_profiles_monitors_cover_the_saved_ones() {
    let mut config = Config::parse(
        r#"
version = 1
[[workspaces]]
workspace = 2
monitor = "Office"
[[profiles]]
name = "home"
displays = ["Home"]
[profiles.monitors]
Home = [2, "F1"]
main = [7]
"#,
    )
    .unwrap();
    let f1 = WorkspaceId::function(1).unwrap();
    let seven = WorkspaceId::new(7).unwrap();
    let on = |config: &Config, workspace| config.workspace_monitor_or_default(workspace);
    // Enabled whichever desk Spaceman starts at, so its shortcuts register.
    assert_eq!(config.named_workspaces().collect::<Vec<_>>(), [f1]);
    assert_eq!(
        on(&config, WorkspaceId::TWO),
        DisplaySelector::Preferred("Office".into())
    );

    config.select_profile(&connected(&["Home", "Laptop"]));
    let home = DisplaySelector::Preferred("Home".into());
    assert_eq!(on(&config, WorkspaceId::TWO), home);
    assert_eq!(on(&config, f1), home);
    assert_eq!(on(&config, seven), DisplaySelector::Main);
    assert!(!config.profile_places(WorkspaceId::ONE));

    config.select_profile(&connected(&["Office"]));
    assert_eq!(on(&config, seven), DisplaySelector::Secondary);
}

#[test]
fn a_profile_says_which_displays_it_misses() {
    let config = Config::parse(
        r#"
version = 1
[[profiles]]
name = "home"
displays = ["Left", "Right"]
[profiles.monitors]
Left = [1]
"Bilt-in" = ["A", "S"]
main = [2]
[[profiles]]
name = "one"
displays = 1
bindings = { "alt+5" = "switch 2" }
"#,
    )
    .unwrap();
    let [home, one] = config.profiles() else {
        panic!("two profiles");
    };
    assert_eq!(
        home.check(&connected(&["Left", "Laptop"])),
        ProfileMatch::Missing(vec!["Right".into()])
    );
    let desk = connected(&["Left", "Right", "Built-in"]);
    assert_eq!(home.check(&desk), ProfileMatch::Matches);
    // The misspelled one is named once, and roles always resolve.
    assert_eq!(home.absent_monitors(&desk), ["Bilt-in"]);
    assert_eq!(
        one.check(&desk),
        ProfileMatch::Count {
            wanted: 1,
            connected: 3
        }
    );
}
