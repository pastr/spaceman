//! `[[profiles]]` with `monitors`: the workspaces follow the user from one desk to another, each
//! onto the monitor that desk's profile gives it, and windows go with them.

use super::*;

const CONFIG: &str = r#"
version = 1
[[workspaces]]
workspace = "S"
monitor = "Office left"
[[workspaces]]
workspace = "F1"
monitor = "Office right"
[[workspaces]]
workspace = "F2"
monitor = "Office right"
[[profiles]]
name = "home"
displays = ["Home left"]
[profiles.monitors]
"Home left" = ["F1", "F2"]
"Laptop" = ["S"]
"#;

fn desk(displays: &[(&str, i32)]) -> macos::DisplayOutputs {
    macos::DisplayOutputs::new(
        displays
            .iter()
            .map(|&(name, x)| macos::DisplayOutput {
                id: format!("{name}-uuid"),
                name: name.into(),
                frame: crate::Rect {
                    x,
                    y: 0,
                    width: 1000,
                    height: 800,
                },
                is_main: x == 0,
            })
            .collect(),
    )
    .unwrap()
}

fn office() -> macos::DisplayOutputs {
    desk(&[
        ("Office main", 0),
        ("Office left", -1000),
        ("Office right", 1000),
    ])
}

fn home() -> macos::DisplayOutputs {
    desk(&[("Home main", 0), ("Home left", -1000), ("Laptop", 1000)])
}

fn named(name: &str) -> WorkspaceId {
    WorkspaceId::parse(name).unwrap()
}

fn win(id: u32) -> crate::PhysicalWindowId {
    crate::PhysicalWindowId {
        app: AppInstanceId {
            pid: id as i32,
            launched_at: 1,
        },
        window_id: id,
    }
}

fn act(
    rt: &mut WorkspaceRuntime<FakeBackend>,
    displays: &macos::DisplayOutputs,
    action: WorkerAction,
) {
    let Some(WorkerResult::Status { result, .. }) = rt.execute(
        WorkerCommand::Action(action, displays.clone()),
        &AtomicBool::new(false),
    ) else {
        panic!("missing worker status");
    };
    assert_eq!(result.unwrap().failed, 0);
    rt.focus.age_request(super::super::focus::FOCUS_SETTLE);
}

/// Plugs in at `displays` and lets a second pass: a window hidden when its monitor went away
/// comes back on a restore retry, as on any reconnect.
fn arrive(rt: &mut WorkspaceRuntime<FakeBackend>, displays: &macos::DisplayOutputs) {
    for _ in 0..4 {
        act(rt, displays, WorkerAction::Retile);
        rt.backend.advance(Duration::from_millis(500));
    }
}

/// At the office with 1, S and F1 shown on their monitors, and F2 hidden.
fn at_the_office() -> WorkspaceRuntime<FakeBackend> {
    let windows = [
        (10, "1", 0),
        (20, "S", -1000),
        (30, "F1", 1000),
        (40, "F2", 1000),
    ];
    let at = |x| crate::Rect {
        x,
        y: 0,
        width: 1000,
        height: 800,
    };
    let backend = FakeBackend {
        focused: Some(win(10)),
        frontmost: Some(win(10).app),
        frames: windows.iter().map(|&(id, _, x)| (win(id), at(x))).collect(),
        observation: Some(crate::NativeObservation {
            cycle: 0,
            mouse_down: false,
            applications: windows
                .iter()
                .map(|&(id, _, x)| crate::AppObservation::Complete {
                    app: crate::ObservedApplication {
                        id: win(id).app,
                        bundle_id: format!("com.example.A{id}"),
                    },
                    focused: Some(win(id)),
                    windows: vec![crate::ObservedWindow {
                        id: win(id),
                        frame: at(x),
                        resizable: true,
                        title: None,
                        document: None,
                    }],
                })
                .collect(),
        }),
        ..FakeBackend::default()
    };
    let mut rt = runtime_with_config(backend, Config::parse(CONFIG).unwrap());
    for (id, workspace, _) in windows {
        bind(&mut rt, named(workspace), &win(id));
    }
    act(&mut rt, &office(), WorkerAction::Retile);
    act(&mut rt, &office(), group());
    assert_placed(&rt, &office(), &[("1", 10, 0), ("S", 20, 1), ("F1", 30, 2)]);
    rt
}

/// Each workspace is shown on `displays[index]`, with its window there and not parked.
fn assert_placed(
    rt: &WorkspaceRuntime<FakeBackend>,
    displays: &macos::DisplayOutputs,
    placed: &[(&str, u32, usize)],
) {
    let shown = rt.visible_workspaces(displays);
    for &(workspace, id, index) in placed {
        let display = &displays.displays()[index];
        assert!(
            shown.iter().any(|resolved| {
                resolved.workspace == named(workspace) && resolved.display_id == display.id
            }),
            "{workspace} on {}: {:?}",
            display.name,
            shown
                .iter()
                .map(|resolved| (resolved.workspace.to_string(), &resolved.display_id))
                .collect::<Vec<_>>()
        );
        assert!(!rt.parked.contains_key(&win(id)), "{workspace} is parked");
        assert_eq!(rt.backend.frames[&win(id)], display.frame, "{workspace}");
    }
}

fn group() -> WorkerAction {
    WorkerAction::SwitchGroup(vec![named("1"), named("S"), named("F1")])
}

#[test]
fn workspaces_move_to_the_home_monitors_and_back() {
    let mut rt = at_the_office();

    // Monitors arrive one at a time; until the profile matches everything is on the main one.
    arrive(&mut rt, &desk(&[("Home main", 0)]));
    assert_eq!(rt.config.active_profile_name(), None);
    arrive(&mut rt, &home());
    assert_eq!(rt.config.active_profile_name(), Some("home"));
    act(&mut rt, &home(), group());
    assert_placed(&rt, &home(), &[("1", 10, 0), ("F1", 30, 1), ("S", 20, 2)]);
    assert!(rt.parked.contains_key(&win(40)));

    act(&mut rt, &home(), WorkerAction::SwitchWorkspace(named("F2")));
    assert_placed(&rt, &home(), &[("1", 10, 0), ("F2", 40, 1), ("S", 20, 2)]);

    arrive(&mut rt, &office());
    assert_eq!(rt.config.active_profile_name(), None);
    act(&mut rt, &office(), group());
    assert_placed(&rt, &office(), &[("1", 10, 0), ("S", 20, 1), ("F1", 30, 2)]);
    // Nothing was written to config.toml on the way.
    assert!(rt.backend.persisted_monitors.is_empty());
}

#[test]
fn every_window_is_on_its_monitor_or_parked_after_plugging_in() {
    let mut rt = at_the_office();
    arrive(&mut rt, &home());
    let shown: HashSet<_> = rt
        .visible_workspaces(&home())
        .into_iter()
        .map(|resolved| resolved.workspace)
        .collect();
    for (id, workspace) in [(10, "1"), (20, "S"), (30, "F1"), (40, "F2")] {
        let workspace = named(workspace);
        assert_eq!(rt.workspaces.workspace_of(&win(id)), Some(workspace));
        assert_eq!(
            rt.parked.contains_key(&win(id)),
            !shown.contains(&workspace),
            "{workspace}"
        );
        if shown.contains(&workspace) {
            let output = output_for(&rt.workspaces, workspace, &home());
            assert!(output.contains_center(rt.backend.frames[&win(id)]));
        }
    }
}

#[test]
fn a_workspace_the_profile_places_moves_by_hand_only_until_the_next_time() {
    let mut rt = at_the_office();
    arrive(&mut rt, &home());
    act(&mut rt, &home(), group());
    let laptop = DisplaySelector::Preferred("Laptop-uuid".into());
    act(&mut rt, &home(), WorkerAction::SwitchWorkspace(named("F1")));
    act(
        &mut rt,
        &home(),
        WorkerAction::MoveWorkspaceToDisplay(crate::DisplayTarget::Selector(laptop.clone())),
    );
    assert_placed(&rt, &home(), &[("F1", 30, 2)]);
    assert!(rt.backend.persisted_monitors.is_empty());

    // An unrelated config edit reloads the file and leaves the move alone.
    rt.replace_config(
        Config::parse(&CONFIG.replace("version = 1", "version = 1\n[settings.gaps]\ninner = 0"))
            .unwrap(),
    );
    arrive(&mut rt, &home());
    assert_placed(&rt, &home(), &[("F1", 30, 2)]);

    arrive(&mut rt, &office());
    arrive(&mut rt, &home());
    act(&mut rt, &home(), group());
    assert_placed(&rt, &home(), &[("1", 10, 0), ("F1", 30, 1), ("S", 20, 2)]);
}

#[test]
fn a_workspace_the_profile_leaves_alone_still_saves_its_move() {
    let mut rt = at_the_office();
    arrive(&mut rt, &home());
    act(&mut rt, &home(), WorkerAction::SwitchWorkspace(named("1")));
    let left = DisplaySelector::Preferred("Home left-uuid".into());
    act(
        &mut rt,
        &home(),
        WorkerAction::MoveWorkspaceToDisplay(crate::DisplayTarget::Selector(left)),
    );
    let saved: Vec<_> = rt
        .backend
        .persisted_monitors
        .iter()
        .map(|(ws, _)| *ws)
        .collect();
    assert_eq!(saved, vec![named("1")]);
}

#[test]
fn editing_the_active_profile_applies_at_once() {
    let mut rt = at_the_office();
    arrive(&mut rt, &home());
    let swapped = CONFIG
        .replace(r#""Home left" = ["F1", "F2"]"#, r#""Home left" = ["S"]"#)
        .replace(r#""Laptop" = ["S"]"#, r#""Laptop" = ["F1", "F2"]"#);
    rt.replace_config(Config::parse(&swapped).unwrap());
    arrive(&mut rt, &home());
    act(&mut rt, &home(), group());
    assert_placed(&rt, &home(), &[("1", 10, 0), ("S", 20, 1), ("F1", 30, 2)]);
}

/// A restart at home brings back the workspace each monitor showed, which is saved under the
/// display the profile assigns.
#[test]
fn a_restart_at_home_restores_what_each_monitor_showed() {
    let mut rt = at_the_office();
    arrive(&mut rt, &home());
    act(&mut rt, &home(), group());
    act(&mut rt, &home(), WorkerAction::SwitchWorkspace(named("F2")));

    let mut config = Config::parse(CONFIG).unwrap();
    config.select_profile(&home().connected());
    let restarted = WorkspaceRuntime::with_backend_config_state(
        ManagementScope::Both,
        FakeBackend::default(),
        HashMap::new(),
        config,
        Some(rt.workspaces.state()),
    );
    let shown = |rt: &WorkspaceRuntime<FakeBackend>| {
        rt.visible_workspaces(&home())
            .into_iter()
            .map(|resolved| (resolved.display_id, resolved.workspace))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&restarted), shown(&rt));
    assert!(shown(&rt).contains(&("Home left-uuid".into(), named("F2"))));
}

/// Monitors usually connect while the Mac is locked, one by one. The workspaces move once, when
/// it is unlocked.
#[test]
fn plugging_in_while_locked_moves_workspaces_on_unlock() {
    let mut rt = at_the_office();
    rt.backend.screen_locked = true;
    arrive(&mut rt, &home());
    assert_eq!(rt.config.active_profile_name(), None);

    rt.backend.screen_locked = false;
    arrive(&mut rt, &home());
    assert_eq!(rt.config.active_profile_name(), Some("home"));
    act(&mut rt, &home(), group());
    assert_placed(&rt, &home(), &[("1", 10, 0), ("F1", 30, 1), ("S", 20, 2)]);
}

/// Picking a profile in Settings moves the workspaces with the shortcuts, and going back to
/// automatic returns them.
#[test]
fn workspaces_follow_a_profile_picked_by_hand() {
    let config = CONFIG.replace(
        "[[profiles]]",
        "[[profiles]]\nname = \"swapped\"\ndisplays = 9\n[profiles.monitors]\n\"Office left\" = [\"F1\"]\n\"Office right\" = [\"S\"]\n[[profiles]]",
    );
    let mut rt = at_the_office();
    rt.replace_config(Config::parse(&config).unwrap());
    let chosen = rt.config.chosen_profile().clone();

    chosen.set(Some("swapped".into()));
    arrive(&mut rt, &office());
    assert_eq!(rt.config.active_profile_name(), Some("swapped"));
    act(&mut rt, &office(), group());
    assert_placed(&rt, &office(), &[("1", 10, 0), ("F1", 30, 1), ("S", 20, 2)]);

    // Saving config.toml keeps the choice.
    rt.replace_config(Config::parse(&config).unwrap());
    assert_eq!(rt.config.active_profile_name(), Some("swapped"));

    chosen.set(None);
    arrive(&mut rt, &office());
    assert_eq!(rt.config.active_profile_name(), None);
    act(&mut rt, &office(), group());
    assert_placed(&rt, &office(), &[("1", 10, 0), ("S", 20, 1), ("F1", 30, 2)]);
}
