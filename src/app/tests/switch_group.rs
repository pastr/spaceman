//! `switch 5 S F`: one shortcut shows several workspaces, each on its own display.

use super::three_display::{CENTER, LEFT, RIGHT, act, focused, rig_with, trio, win};
use super::*;

/// Center shows 1 (window 10), left 6 (60), right 9 (90); 2, 7 and 10 wait hidden with
/// windows 20 and 21, 70 and 100.
fn desks(nine_on: &str) -> WorkspaceRuntime<FakeBackend> {
    let right = if nine_on == "right" { RIGHT } else { LEFT };
    rig_with(
        &[
            (10, 1, CENTER),
            (20, 2, CENTER),
            (21, 2, CENTER),
            (60, 6, LEFT),
            (70, 7, LEFT),
            (90, 9, right),
            (100, 10, right),
        ],
        "",
        nine_on,
    )
}

fn group(numbers: &[u8]) -> WorkerAction {
    WorkerAction::SwitchGroup(numbers.iter().copied().map(ws).collect())
}

fn shown(rt: &WorkspaceRuntime<FakeBackend>) -> Vec<WorkspaceId> {
    let mut shown: Vec<_> = rt
        .visible_workspaces(&trio())
        .into_iter()
        .map(|resolved| resolved.workspace)
        .collect();
    shown.sort_by_key(|workspace| workspace.index());
    shown
}

#[test]
fn a_group_changes_every_display_and_focuses_its_first_workspace() {
    let mut rt = desks("right");
    assert_eq!(shown(&rt), vec![ws(1), ws(6), ws(9)]);

    act(&mut rt, group(&[2, 7, 10]));

    assert_eq!(shown(&rt), vec![ws(2), ws(7), ws(10)]);
    assert!(matches!(focused(&rt), Some(20 | 21)), "{:?}", focused(&rt));
    for hidden in [10, 60, 90] {
        assert!(rt.parked.contains_key(&win(hidden)), "{hidden}");
    }
    for visible in [20, 21, 70, 100] {
        assert!(!rt.parked.contains_key(&win(visible)), "{visible}");
    }
}

#[test]
fn back_and_forth_after_a_group_returns_to_where_it_was_pressed() {
    let mut rt = desks("right");
    act(&mut rt, WorkerAction::SwitchWorkspace(ws(1)));
    act(&mut rt, group(&[2, 7, 10]));
    act(&mut rt, WorkerAction::WorkspaceBackAndForth);
    assert_eq!(shown(&rt), vec![ws(1), ws(7), ws(10)]);
    assert_eq!(focused(&rt), Some(10));
}

#[test]
fn pressing_a_shown_group_again_cycles_the_first_workspace_only() {
    let mut rt = desks("right");
    act(&mut rt, group(&[2, 7, 10]));
    let first = focused(&rt);
    rt.backend.calls.clear();

    act(&mut rt, group(&[2, 7, 10]));

    assert_eq!(shown(&rt), vec![ws(2), ws(7), ws(10)]);
    assert_ne!(focused(&rt), first);
    for call in &rt.backend.calls {
        if let BackendCall::Focus(window) = call {
            assert!(matches!(window.window_id, 20 | 21), "focused {window:?}");
        }
    }
}

#[test]
fn a_group_restores_only_the_display_that_drifted() {
    let mut rt = desks("right");
    act(&mut rt, group(&[2, 7, 10]));
    act(&mut rt, WorkerAction::SwitchWorkspace(ws(6)));
    assert_eq!(shown(&rt), vec![ws(2), ws(6), ws(10)]);

    act(&mut rt, group(&[2, 7, 10]));

    assert_eq!(shown(&rt), vec![ws(2), ws(7), ws(10)]);
    assert!(matches!(focused(&rt), Some(20 | 21)), "{:?}", focused(&rt));
}

#[test]
fn members_sharing_a_display_show_the_earliest_listed() {
    let mut rt = desks("left");
    act(&mut rt, group(&[2, 7, 10]));
    assert_eq!(shown(&rt), vec![ws(2), ws(7)]);
    assert!(rt.parked.contains_key(&win(100)));
}

#[test]
fn a_group_with_an_unconfigured_workspace_changes_nothing() {
    let mut rt = desks("right");
    let z = WorkspaceId::named('Z').unwrap();
    let action = WorkerAction::SwitchGroup(vec![ws(2), ws(7), z]);
    let Some(WorkerResult::Status { result, .. }) = rt.execute(
        WorkerCommand::Action(action, trio()),
        &AtomicBool::new(false),
    ) else {
        panic!("expected status");
    };
    assert!(result.is_err());
    assert_eq!(shown(&rt), vec![ws(1), ws(6), ws(9)]);
}

/// With per-display workspaces a number means the display focused when the group was pressed,
/// even though showing the other members moves focus first.
#[test]
fn per_display_numbers_resolve_before_focus_moves() {
    let s = WorkspaceId::named('S').unwrap();
    let on_main = window(10);
    let on_s = win(30);
    let mut backend = FakeBackend {
        focused: Some(on_main.clone()),
        frontmost: Some(on_main.app.clone()),
        ..FakeBackend::default()
    };
    backend.frames.insert(on_main.clone(), frame(50));
    backend.frames.insert(on_s.clone(), frame(1050));
    let config = Config::parse(
        "version = 1\n[settings]\nper_display_workspaces = true\n\
         [[workspaces]]\nworkspace = 'S'\nmonitor = 'secondary'\n",
    )
    .unwrap();
    let mut rt = runtime_with_config(backend, config);
    rt.sync_display_pools(&outputs());
    bind(&mut rt, ws(1), &on_main);
    bind(&mut rt, s, &on_s);

    let action = WorkerAction::SwitchGroup(vec![ws(2), s]);
    let Some(WorkerResult::Status { result, .. }) = rt.execute(
        WorkerCommand::Action(action, outputs()),
        &AtomicBool::new(false),
    ) else {
        panic!("expected status");
    };
    assert_eq!(result.unwrap().active, vec![ws(2), s]);
}

/// Numbers, letters and function keys, each kind on its own monitor.
#[test]
fn a_group_mixes_numbers_letters_and_function_keys() {
    let s = WorkspaceId::named('S').unwrap();
    let f3 = WorkspaceId::function(3).unwrap();
    let mut rt = rig_with(
        &[(10, 1, CENTER), (60, 6, LEFT), (90, 9, RIGHT)],
        "[[workspaces]]\nworkspace = 'S'\nmonitor = 'left'\n\
         [[workspaces]]\nworkspace = 'F3'\nmonitor = 'right'\n",
        "right",
    );
    act(&mut rt, WorkerAction::SwitchGroup(vec![ws(5), s, f3]));
    assert_eq!(shown(&rt), vec![ws(5), s, f3]);
    for hidden in [10, 60, 90] {
        assert!(rt.parked.contains_key(&win(hidden)), "{hidden}");
    }
}
