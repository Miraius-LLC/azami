//! Which conversation an agent replaced in its terminal.
#![cfg(any(target_os = "macos", target_os = "linux"))]

use azami_plugin::{
    unix_process::{process_info, worker_effective_uid},
    worker::{EndedWindow, WindowOccupant, replaced_conversations},
};
use std::{collections::HashMap, num::NonZeroU64, process::Command};

type Process = (u32, NonZeroU64);

const NOTHING: [&str; 0] = [];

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

    fn see(&mut self, process: Process, session: &str, can_switch: bool) -> Vec<String> {
        replaced_conversations(
            &mut self.seen,
            "terminal".into(),
            process,
            conversation(session),
            // These addresses name their conversation after the last colon.
            (can_switch, |left, right| {
                left.rsplit(':').next() == right.rsplit(':').next()
            }),
            self.uid,
        )
        .into_iter()
        .map(|old| old.window.session_id)
        .collect()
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
    assert_eq!(terminal.see(ended(1), "old", false), NOTHING);
    for _ in 0..2 {
        assert_eq!(terminal.see(this_process(), "new", false), ["old"]);
    }
}

#[test]
fn the_same_conversation_in_a_new_launch_replaced_nothing() {
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(ended(1), "same", true), NOTHING);
    assert_eq!(terminal.see(this_process(), "same", true), NOTHING);
}

#[test]
fn one_launch_changes_its_conversation_only_with_host_proof() {
    for can_switch in [false, true] {
        let mut terminal = Terminal::new();
        assert_eq!(terminal.see(this_process(), "old", true), NOTHING);
        assert_eq!(
            terminal.see(this_process(), "new", can_switch),
            can_switch.then_some("old").into_iter().collect::<Vec<_>>()
        );
    }
}

#[test]
fn an_agent_started_inside_another_never_follows_it() {
    let mut outer = Command::new("sleep").arg("60").spawn().unwrap();
    let launch = (outer.id(), process_info(outer.id()).unwrap().generation);
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(launch, "outer", false), NOTHING);
    assert_eq!(terminal.see(this_process(), "inner", true), NOTHING);

    outer.kill().unwrap();
    outer.wait().unwrap();
    assert_eq!(terminal.see(this_process(), "inner", true), NOTHING);
    assert_eq!(terminal.see(ended(1), "next", false), ["outer"]);
}

#[test]
fn an_unreadable_earlier_launch_is_not_an_ended_one() {
    let mut terminal = Terminal::new();
    terminal.uid ^= 1;
    assert_eq!(terminal.see(this_process(), "old", false), NOTHING);
    assert_eq!(terminal.see(ended(1), "new", false), NOTHING);
}

#[test]
fn another_address_of_the_running_conversation_replaced_nothing() {
    for addresses in [["tty:same", "host:same"], ["host:same", "tty:same"]] {
        let mut terminal = Terminal::new();
        for address in addresses {
            assert_eq!(terminal.see(this_process(), address, true), NOTHING);
        }
    }
}

#[test]
fn a_resumed_conversation_keeps_its_earlier_address() {
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(ended(1), "first:same", true), NOTHING);
    assert_eq!(terminal.see(ended(2), "other", true), ["first:same"]);
    assert_eq!(
        terminal.see(this_process(), "second:same", true),
        ["first:same", "other"]
    );
}

#[test]
fn a_conversation_left_without_proof_ends_with_its_launch() {
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(ended(1), "seated", false), NOTHING);
    assert_eq!(terminal.see(ended(1), "cleared", false), NOTHING);
    assert_eq!(
        terminal.see(this_process(), "next", false),
        ["seated", "cleared"]
    );
}

#[test]
fn only_the_latest_ended_conversations_are_remembered() {
    let mut terminal = Terminal::new();
    for launch in 1..=10 {
        terminal.see(ended(launch), &launch.to_string(), false);
    }
    assert_eq!(
        terminal.see(this_process(), "next", false),
        ["3", "4", "5", "6", "7", "8", "9", "10"]
    );
}

#[test]
fn several_agents_started_inside_another_never_follow_it() {
    let sleep = || {
        let child = Command::new("sleep").arg("60").spawn().unwrap();
        let launch = (child.id(), process_info(child.id()).unwrap().generation);
        (child, launch)
    };
    let (mut outer, launch) = sleep();
    let (mut second, other) = sleep();
    let mut terminal = Terminal::new();
    assert_eq!(terminal.see(launch, "outer", false), NOTHING);
    assert_eq!(terminal.see(this_process(), "first", true), NOTHING);
    assert_eq!(terminal.see(other, "second", true), NOTHING);
    outer.kill().unwrap();
    outer.wait().unwrap();
    assert_eq!(terminal.see(other, "second", true), NOTHING);
    second.kill().unwrap();
    second.wait().unwrap();
    assert_eq!(terminal.see(this_process(), "first", true), NOTHING);
}

#[test]
fn an_unreadable_moment_does_not_mark_the_next_launch_as_nested() {
    let mut terminal = Terminal::new();
    let uid = terminal.uid;
    terminal.uid ^= 1;
    assert_eq!(terminal.see(ended(1), "old", false), NOTHING);
    assert_eq!(terminal.see(this_process(), "new", false), NOTHING);
    terminal.uid = uid;
    assert_eq!(terminal.see(this_process(), "new", false), ["old"]);
}

#[test]
fn a_switched_conversation_ends_for_good_with_its_launch() {
    let mut terminal = Terminal::new();
    terminal.see(ended(1), "old", true);
    terminal.see(ended(1), "switched", true);
    let states = |terminal: &Terminal| {
        let ended = &terminal.seen["terminal"].ended;
        ended.iter().map(|old| old.launch_ended).collect::<Vec<_>>()
    };
    assert_eq!(states(&terminal), [false]);
    terminal.see(this_process(), "next", false);
    assert_eq!(states(&terminal), [true, true]);
}

#[test]
fn every_address_of_an_ended_conversation_is_named() {
    for can_switch in [false, true] {
        let mut terminal = Terminal::new();
        terminal.see(ended(1), "host:same", can_switch);
        terminal.see(ended(1), "tty:same", can_switch);
        assert_eq!(
            terminal.see(this_process(), "next", false),
            ["host:same", "tty:same"]
        );
    }
}
