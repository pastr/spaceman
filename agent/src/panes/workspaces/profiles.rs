//! The `[[profiles]]` section of Settings › Workspaces: which profile is active and why the
//! others are not, and a menu to pick one by hand. Profiles themselves are edited in
//! `config.toml`.

use rune::{Color, El, icon, row, text};
use rune_kit::{Menu as KitMenu, MenuItem, Placement};
use spaceman::{
    app::UiAction,
    config::{ConnectedDisplay, DisplayProfile, ProfileMatch},
};

use crate::{
    Menu, Ui,
    controls::{self, METRICS, Paint},
};

/// What a profile's row says about it.
#[derive(Debug, Eq, PartialEq)]
struct Status {
    active: bool,
    note: String,
    /// The note is about something to look at: a display the active profile can't find.
    warns: bool,
}

/// `active` is the active profile's name, picked by hand when `by_hand`.
fn status(
    profile: &DisplayProfile,
    active: Option<&str>,
    by_hand: bool,
    connected: &[ConnectedDisplay],
) -> Status {
    if active == Some(&profile.name) {
        let absent = profile.absent_monitors(connected);
        let warns = !absent.is_empty();
        let mut notes = Vec::new();
        if by_hand {
            notes.push("Picked by hand until your displays change".to_owned());
        }
        if warns {
            let their = "its workspaces are on the main display";
            notes.push(format!("Not connected: {}, so {their}", absent.join(", ")));
        }
        if notes.is_empty() {
            notes.push("Matches your displays".to_owned());
        }
        return Status {
            active: true,
            note: notes.join(" · "),
            warns,
        };
    }
    let note = match profile.check(connected) {
        ProfileMatch::Matches if by_hand => "Matches your displays".to_owned(),
        ProfileMatch::Matches => active.map_or_else(
            || "Matches your displays".to_owned(),
            |first| format!("Matches too, but {first} is listed first"),
        ),
        ProfileMatch::Missing(names) => format!("Not connected: {}", names.join(", ")),
        ProfileMatch::Count { wanted, connected } => {
            let displays = if wanted == 1 { "display" } else { "displays" };
            format!("For {wanted} {displays}, {connected} connected")
        }
    };
    Status {
        active: false,
        note,
        warns: false,
    }
}

/// The section, or `None` while the config has no profile.
pub(super) fn section(ui: &Ui, p: Paint, layer: &mut Vec<El>) -> Option<El> {
    let profiles = ui.doc.profiles();
    if profiles.is_empty() {
        return None;
    }
    let connected: Vec<ConnectedDisplay> = ui
        .displays
        .iter()
        .map(|display| ConnectedDisplay {
            id: display.id.clone(),
            name: display.name.clone(),
        })
        .collect();
    let agent = ui.agent.as_ref();
    let active = agent
        .and_then(|agent| agent.display_profile.as_ref())
        .map(|profile| profile.name.as_str());
    let by_hand = agent.is_some_and(|agent| agent.profile_by_hand);
    let mut rows = vec![controls::setting_row(
        p,
        "profile-choice",
        "Use profile",
        Some((
            "Automatic picks the first one that matches your displays".into(),
            p.muted(),
        )),
        choice_menu(p, ui, &profiles, active.filter(|_| by_hand), layer),
    )];
    rows.extend(profiles.iter().enumerate().map(|(index, profile)| {
        let status = status(profile, active, by_hand, &connected);
        let color = if status.warns { p.warning() } else { p.muted() };
        controls::setting_row(
            p,
            &format!("profile-{index}"),
            &profile.name,
            Some((status.note, color)),
            active_mark(p, status.active),
        )
    }));
    Some(controls::section_with(
        p,
        "display-profiles",
        "Display profiles",
        controls::caption(p, "Edit in config.toml"),
        rows,
    ))
}

fn active_mark(p: Paint, active: bool) -> El {
    let mark = row().key("active").gap(6.0).center_y();
    if !active {
        return mark;
    }
    let label = |color: Color| text("Active").key("label").font(p.label()).color(color);
    mark.child(controls::status_dot(p.success()))
        .child(label(p.text()))
}

fn choice_menu(
    p: Paint,
    ui: &Ui,
    profiles: &[DisplayProfile],
    chosen: Option<&str>,
    layer: &mut Vec<El>,
) -> El {
    let c = &p.k.c;
    let open = ui.menu == Some(Menu::Profile);
    let current = chosen.unwrap_or("Automatic");
    let trigger = row()
        .key("profile-menu")
        .role("button")
        .label(format!("Use profile: {current}"))
        .h(METRICS.row_h_compact)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(p.k.radius.md)
        .fill(if open { c.hover } else { c.layer_02 })
        .hover(c.hover)
        .press(c.pressed)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.border_focus)
        .on_press(|ui: &mut Ui| {
            ui.menu = (ui.menu != Some(Menu::Profile)).then_some(Menu::Profile);
        })
        .child(
            text(current.to_owned())
                .key("current")
                .font(p.row_title())
                .color(p.text())
                .max_w(super::APP_NAME_MAX_W)
                .truncate(),
        )
        .child(icon(p.k.glyph.chevron_down, super::CHEVRON).color(c.icon_muted));
    let mut menu = KitMenu::new("profile-choice-menu")
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .gutter(4.0)
        .min_width(super::MENU_W)
        .open(open)
        .on_close(|ui: &mut Ui| ui.menu = None);
    if open {
        menu = menu
            .item(
                MenuItem::new("Automatic")
                    .checked(chosen.is_none())
                    .on_select(|ui: &mut Ui| choose(ui, None)),
            )
            .separator();
        for profile in profiles {
            let name = profile.name.clone();
            menu = menu.item(
                MenuItem::new(name.clone())
                    .checked(chosen == Some(name.as_str()))
                    .on_select(move |ui: &mut Ui| choose(ui, Some(name.clone()))),
            );
        }
    }
    menu.build(p.k, layer)
}

fn choose(ui: &mut Ui, name: Option<String>) {
    ui.menu = None;
    ui.send_action(UiAction::ChooseProfile(name));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected(names: &[&str]) -> Vec<ConnectedDisplay> {
        names
            .iter()
            .map(|name| ConnectedDisplay {
                id: format!("{name}-uuid"),
                name: (*name).to_owned(),
            })
            .collect()
    }

    #[test]
    fn each_profile_says_why_it_is_or_is_not_active() {
        let doc = crate::rules::Doc::parse(
            r#"
version = 1
[[profiles]]
name = "home"
displays = ["Left", "Right"]
[profiles.monitors]
Left = [1]
"Bilt-in" = ["A"]
[[profiles]]
name = "two"
displays = 2
[profiles.monitors]
main = [6]
"#,
        );
        let [home, two] = &doc.profiles()[..] else {
            panic!("two profiles");
        };
        let note = |profile, active, by_hand, names: &[&str]| {
            let status = status(profile, active, by_hand, &connected(names));
            (status.active, status.note, status.warns)
        };
        // A misspelled or closed display is named, not silently ignored.
        assert_eq!(
            note(home, Some("home"), false, &["Left", "Right"]),
            (
                true,
                "Not connected: Bilt-in, so its workspaces are on the main display".into(),
                true
            )
        );
        assert_eq!(
            note(two, Some("home"), false, &["Left", "Right"]),
            (false, "Matches too, but home is listed first".into(), false)
        );
        assert_eq!(
            note(home, Some("two"), false, &["Left", "Laptop"]),
            (false, "Not connected: Right".into(), false)
        );
        assert_eq!(
            note(two, None, false, &["Laptop"]),
            (false, "For 2 displays, 1 connected".into(), false)
        );
        assert_eq!(
            note(two, Some("two"), true, &["Laptop"]),
            (
                true,
                "Picked by hand until your displays change".into(),
                false
            )
        );
    }

    #[test]
    fn the_section_shows_only_with_a_profile() {
        let p = Paint::new(true, 2.0);
        let mut ui = crate::playground::blank_fixture();
        ui.doc = crate::rules::Doc::parse("version = 1\n");
        assert!(section(&ui, p, &mut Vec::new()).is_none());
        super::super::fixture_profile(&mut ui);
        assert!(section(&ui, p, &mut Vec::new()).is_some());
        ui.menu = Some(Menu::Profile);
        choose(&mut ui, Some("home".into()));
        assert_eq!(ui.menu, None);
    }
}
