//! Which conversation an agent replaced in its terminal.
#![cfg(any(target_os = "macos", target_os = "linux"))]

use azami_plugin::{
    unix_process::{process_info, worker_effective_uid},
    worker::{EndedWindow, WindowOccupant, replaced_conversation},
};
use std::{collections::HashMap, num::NonZeroU64, process::Command};

type Process = (u32, NonZeroU64);

struct Terminal {
    seen: HashMap<String, WindowOccupant>,
    uid: u32,
}

impl Terminal {
    fn new() -> Self {
        Self {
            seen: HashMap::new(),
            uid: worker_effective_uid().unwrap(),
        }
    }

    fn see(&mut self, process: Process, session: &str, can_switch: bool) -> Option<String> {
        replaced_conversation(
            &mut self.seen,
            "terminal".into(),
            process,
            conversation(session),
            can_switch,
            self.uid,
        )
        .map(|old| old.session_id)
    }
}

fn conversation(session: &str) -> EndedWindow {
    EndedWindow {
        destination_alias: None,
        pane_id: "pane".into(),
        session_id: session.into(),
        window_id: "window".into(),
    }
}

fn this_process() -> Process {
    let pid = std::process::id();
    (pid, process_info(pid).unwrap().generation)
}

/// A launch whose process ID now belongs to another generation has ended.
fn ended(offset: u64) -> Process {
    let (pid, start) = this_process();
    (pid, start.checked_add(offset).unwrap())
}

#[test]
fn a_launch_that_follows_an_ended_one_names_the_conversation_it_replaced() {
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(ended(1), "old", false), None);
    for _ in 0..2 {
        assert_eq!(
            terminal.see(this_process(), "new", false).as_deref(),
            Some("old")
        );
    }
}

#[test]
fn the_same_conversation_in_a_new_launch_replaced_nothing() {
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(ended(1), "same", true), None);
    assert_eq!(terminal.see(this_process(), "same", true), None);
}

#[test]
fn one_launch_changes_its_conversation_only_with_host_proof() {
    for can_switch in [false, true] {
        let mut terminal = Terminal::new();
        assert_eq!(terminal.see(this_process(), "old", true), None);
        assert_eq!(
            terminal.see(this_process(), "new", can_switch).as_deref(),
            can_switch.then_some("old")
        );
    }
}

#[test]
fn an_agent_started_inside_another_never_follows_it() {
    let mut outer = Command::new("sleep").arg("60").spawn().unwrap();
    let launch = (outer.id(), process_info(outer.id()).unwrap().generation);
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(launch, "outer", false), None);
    assert_eq!(terminal.see(this_process(), "inner", true), None);

    outer.kill().unwrap();
    outer.wait().unwrap();
    assert_eq!(terminal.see(this_process(), "inner", true), None);
    assert_eq!(
        terminal.see(ended(1), "next", false).as_deref(),
        Some("outer")
    );
}

#[test]
fn an_unreadable_earlier_launch_is_not_an_ended_one() {
    let mut terminal = Terminal::new();
    terminal.uid ^= 1;
    assert_eq!(terminal.see(this_process(), "old", false), None);
    assert_eq!(terminal.see(ended(1), "new", false), None);
}
