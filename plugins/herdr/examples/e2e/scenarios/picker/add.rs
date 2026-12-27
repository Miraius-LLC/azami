//! Add a working window through the visible Herdr Picker.

use std::{io, path::Path, time::Duration};

use azami_e2e::{
    Member, Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    trace::Signal,
    world::formation::starts_team,
};

use crate::{
    formation::{TeamPanes, Window, split},
    real::Session,
};

#[path = "seats.rs"]
mod seats;
pub(super) use seats::{create_from_shell, run as seats};

const TEAM: &str = "picker-add";
const ROLE: &str = "member-2";

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    if azami_e2e::world::AgentMode::selected()? == azami_e2e::world::AgentMode::Real {
        return real_cases::run(binary, peer, herdr, providers).await;
    }
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            run_one(binary, peer, herdr, first, second).await?;
        }
    }
    Ok(())
}

async fn run_one(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    first: &Provider,
    second: &Provider,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    init_repository(&world).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows = TeamPanes::start(&world, &host, "picker", first, second).await?;
    let (team, first_id) = seat_first(&mut windows).await?;
    run_substitute(world, host, windows, second, team, &first_id).await
}

pub(super) async fn init_repository(world: &World) -> Result<()> {
    let mut git = tokio::process::Command::new("git");
    git.args(["init", "--quiet", "--template="])
        .current_dir(world.root())
        .kill_on_drop(true);
    let initialized = tokio::time::timeout_at(world.deadline, git.output()).await??;
    if !initialized.status.success() {
        return Err(io::Error::other(format!(
            "initialize the Picker's shared repository: {}",
            String::from_utf8_lossy(&initialized.stderr)
        ))
        .into());
    }
    Ok(())
}

async fn seat_first(windows: &mut TeamPanes) -> Result<(String, String)> {
    let team = starts_team(&mut windows.lead.member, TEAM).await?;
    windows
        .lead
        .member
        .await_seating_target(&windows.members[0].pane)
        .await?;
    let first_selection = format!("first@{}", windows.members[0].pane);
    let added = windows
        .lead
        .member
        .invoke(
            &[
                "member",
                "add",
                "--new-role",
                &first_selection,
                "--team",
                &team,
            ],
            None,
        )
        .await?;
    let first_id = added["result"]["added"][0]["member_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("member add omitted the ID: {added}")))?
        .to_owned();
    Ok((team, first_id))
}

async fn run_substitute(
    mut world: World,
    host: Session,
    mut windows: TeamPanes,
    second: &Provider,
    team: String,
    first_id: &str,
) -> Result<()> {
    let source = windows.lead.pane.clone();
    let pane = open_picker(&world, &host, &source).await?;
    let checked = async {
        visible(&host, &pane, "--match", TEAM).await?;
        review_second_seat(
            &host,
            &pane,
            &windows.members[1].pane,
            &mut windows.lead.member,
        )
        .await?;

        // Keep the pending review open across the Worker replacement.
        world.stop_worker().await?;
        host.invoke(&["pane", "close", &windows.members[1].pane])
            .await?;
        let replacement_pane = split(&host, &source).await?;
        world.start_worker().await?;
        let replacement = Window::start(
            &world,
            &host,
            second,
            "picker-c-replacement",
            &replacement_pane,
        )
        .await?;
        host.invoke(&["pane", "rename", &replacement_pane, "picker-c"])
            .await?;
        windows
            .lead
            .member
            .await_target_labels(&["picker-c"])
            .await?;
        windows.members[1] = replacement;

        host.invoke(&["pane", "send-keys", &pane, "enter"]).await?;
        visible(
            &host,
            &pane,
            "--match",
            "A selected window or the seating plan changed.",
        )
        .await?;
        println!("Picker refused the stale seat review after Worker replacement");
        let status = windows
            .lead
            .member
            .invoke(&["team", "show", &team], None)
            .await?;
        assert_eq!(
            status["result"]["contexts"][0]["result"]["seated_roles"], 2,
            "{status}"
        );

        host.invoke(&["pane", "send-keys", &pane, "r"]).await?;
        visible(
            &host,
            &pane,
            "--match",
            copy("herdr-picker-seat-changed-help")?,
        )
        .await?;
        review_second_seat(
            &host,
            &pane,
            &windows.members[1].pane,
            &mut windows.lead.member,
        )
        .await?;
        host.invoke(&["pane", "send-keys", &pane, "enter"]).await?;
        visible(&host, &pane, "--match", copy("herdr-picker-add-committed")?).await?;
        let shown = windows.members[1]
            .member
            .invoke(&["member", "show", "--team", &team], None)
            .await?;
        let second_id = shown["result"]["contexts"][0]["actor"]["member_id"]
            .as_str()
            .ok_or_else(|| {
                io::Error::other(format!("Picker target did not become seated: {shown}"))
            })?;
        let history = windows
            .lead
            .member
            .invoke(&["message", "read", "--history", "--team", &team], None)
            .await?;
        let notice = history["result"]["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|message| message["body"].as_str())
            .find(|body| {
                body.starts_with("Seats added to Team ")
                    && body
                        .lines()
                        .any(|row| row.contains(&format!(" — {ROLE} / ")))
            })
            .ok_or_else(|| io::Error::other("The coordinator has no notice for the new Role"))?;
        windows.lead.member.conversation_shows_once(notice).await?;
        let [a, b] = &mut windows.members;
        assert_team_alive(
            TeamCheck::new(&team),
            [
                Seat::new("lead", "lead", &mut windows.lead.member),
                Seat::new(first_id, "first", &mut a.member),
                Seat::new(second_id, ROLE, &mut b.member),
            ],
        )
        .await?;
        Ok(())
    }
    .await;
    let outside = async {
        let parent = world
            .root()
            .parent()
            .ok_or_else(|| io::Error::other("fixture has no parent"))?;
        let directory = tempfile::Builder::new()
            .prefix("aze-outside-")
            .tempdir_in(parent)?;
        let label = "picker-outside-repo";
        let outside = host.workspace_pane(directory.path()).await?;
        host.invoke(&["pane", "rename", &outside, label]).await?;
        let launch = |mut command: tokio::process::Command| -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<()>> + '_>,
            > {
                command.current_dir(directory.path());
                Box::pin(host.launch_substitute(&outside, command))
            };
        let _member = second.start_in(&world, label, &launch).await?;
        host.invoke(&["pane", "send-keys", &pane, "q"]).await?;
        let pane = open_picker(&world, &host, &source).await?;
        visible(&host, &pane, "--match", TEAM).await?;
        host.invoke(&["pane", "send-keys", &pane, "l"]).await?;
        if let Err(error) = host
            .invoke(&[
                "pane",
                "wait-output",
                &pane,
                "--source",
                "visible",
                "--match",
                label,
                "--timeout",
                "2000",
            ])
            .await
        {
            eprintln!("Picker did not show the repository-free candidate: {error}");
        }
        capture_candidate(
            &host,
            &pane,
            &outside,
            &mut windows.lead.member,
            "outside repository, observation only",
        )
        .await;
        Result::Ok(())
    }
    .await;
    if let Err(error) = outside {
        eprintln!("Picker outside-repository observation unavailable: {error}");
    }
    checked
        .and(host.stop().await.map_err(Into::into))
        .and(world.finish().await)
}

async fn review_second_seat(
    host: &Session,
    pane: &str,
    candidate: &str,
    coordinator: &mut Member,
) -> Result<()> {
    select_candidate(host, pane, "picker-c").await?;
    let ready = copy("herdr-picker-unselected")?;
    visible(
        host,
        pane,
        "--regex",
        &format!("❯[^\\n]*picker-c[^\\n]*{ready}"),
    )
    .await?;
    host.invoke(&["pane", "send-keys", pane, "space"]).await?;
    if let Err(error) = visible(host, pane, "--match", copy("herdr-picker-mark-member")?).await {
        capture_candidate(host, pane, candidate, coordinator, "seat draft").await;
        return Err(error);
    }
    host.invoke(&["pane", "send-keys", pane, "tab", "enter"])
        .await?;
    visible(host, pane, "--match", copy("herdr-picker-add-review")?).await
}

pub(super) fn copy(key: &str) -> Result<&'static str> {
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/en.ftl"))
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .find_map(|(name, value)| (name == key).then_some(value))
        .ok_or_else(|| io::Error::other(format!("missing Picker translation key: {key}")).into())
}

fn selection_positions(screen: &str, label: &str) -> Result<(usize, usize)> {
    let rows: Vec<_> = screen
        .lines()
        .filter(|row| {
            row.split_whitespace()
                .any(|word| word.starts_with('#') || word.starts_with("❯#"))
        })
        .collect();
    let current = rows.iter().position(|row| row.contains('❯'));
    let target = rows.iter().position(|row| row.contains(label));
    let (Some(current), Some(target)) = (current, target) else {
        return Err(io::Error::other(format!("Picker selection is missing: {screen}")).into());
    };
    Ok((current, target))
}

const PICKER_WAIT_MS: u64 = 8000;
// The footer is painted last. Herdr matches a single line and returns the
// snapshot containing it, so do not read the pane again after the match.
const PICKER_FOOTER: &str = r"(?:^|[[:blank:]])q (?:close|閉じる)[[:blank:]]*$";

async fn complete_frame(
    mut wait: impl AsyncFnMut(&str, &str) -> Result<String>,
    matcher: &str,
    expected: &str,
) -> Result<String> {
    tokio::time::timeout(Duration::from_millis(PICKER_WAIT_MS), async {
        wait(matcher, expected).await?;
        wait("--regex", PICKER_FOOTER).await
    })
    .await
    .map_err(|_| io::Error::other(format!("Picker did not finish drawing {expected}")))?
}

pub(super) async fn completed_screen(
    host: &Session,
    pane: &str,
    matcher: &str,
    expected: &str,
) -> Result<String> {
    complete_frame(
        async |matcher, expected| matched_screen(host, pane, matcher, expected).await,
        matcher,
        expected,
    )
    .await
}

#[cfg(test)]
#[tokio::test]
async fn picker_selection_uses_the_complete_frame() {
    const PARTIAL: &str = "│ ❯#1 seat-cycle-b │\n";
    const COMPLETE: &str = "│ ❯#1 seat-cycle-a │\n│ #2 seat-cycle-b │\n  ←→ tabs   q close\n";
    let mut snapshots = [
        ("--match", "seat-cycle-b", PARTIAL),
        ("--regex", PICKER_FOOTER, COMPLETE),
    ]
    .into_iter();
    let frame = complete_frame(
        async |matcher, expected| {
            let (want_matcher, want_expected, frame) = snapshots.next().unwrap();
            assert_eq!((matcher, expected), (want_matcher, want_expected));
            Ok(frame.into())
        },
        "--match",
        "seat-cycle-b",
    )
    .await
    .unwrap();
    assert_eq!(selection_positions(&frame, "seat-cycle-b").unwrap(), (0, 1));
    assert!(snapshots.next().is_none());
}

async fn select_candidate(host: &Session, pane: &str, label: &str) -> Result<()> {
    let frame = completed_screen(host, pane, "--match", label).await?;
    let (current, target) = selection_positions(&frame, label)?;
    if current != target {
        let direction = if current < target { "down" } else { "up" };
        let mut keys = vec!["pane", "send-keys", pane];
        keys.extend(std::iter::repeat_n(direction, current.abs_diff(target)));
        host.invoke(&keys).await?;
    }
    visible(host, pane, "--regex", &format!("❯[^\\n]*{label}")).await
}

pub(super) async fn screen(host: &Session, pane: &str) -> Result<String> {
    let output = host
        .output(&["pane", "read", pane, "--source", "visible"])
        .await?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "read Picker pane: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

async fn capture_candidate(
    host: &Session,
    picker: &str,
    candidate: &str,
    coordinator: &mut Member,
    stage: &str,
) {
    let signal = Signal::begin(format!("Picker observation: {stage}"));
    let screen = ["pane", "read", picker, "--source", "visible"];
    let pane = ["pane", "get", candidate];
    let (screen, inventory, pane) = tokio::join!(
        host.output(&screen),
        coordinator.invoke(&["pane", "list"], None),
        host.invoke(&pane),
    );
    signal.seen(candidate);
    println!("Picker observation ({stage}), candidate {candidate}");
    match screen {
        Ok(output) => println!(
            "Picker screen:\n{}",
            String::from_utf8_lossy(&output.stdout)
        ),
        Err(error) => println!("Picker screen error: {error}"),
    }
    match inventory {
        Ok(output) => println!("Azami pane list: {output}"),
        Err(error) => println!("Azami pane list error: {error}"),
    }
    match pane {
        Ok(output) => println!("Herdr pane get: {output}"),
        Err(error) => println!("Herdr pane get error: {error}"),
    }
}

pub(super) async fn visible(
    host: &Session,
    pane: &str,
    matcher: &str,
    expected: &str,
) -> Result<()> {
    matched_screen(host, pane, matcher, expected)
        .await
        .map(|_| ())
}

async fn matched_screen(
    host: &Session,
    pane: &str,
    matcher: &str,
    expected: &str,
) -> Result<String> {
    let signal = Signal::begin(format!("Herdr Picker visibility: {expected}"));
    let budget = PICKER_WAIT_MS.to_string();
    let response = host
        .invoke(&[
            "pane",
            "wait-output",
            pane,
            "--source",
            "visible",
            matcher,
            expected,
            "--timeout",
            &budget,
        ])
        .await;
    let mut response = match response {
        Ok(response) => response,
        Err(error) => {
            signal.missing();
            let screen = screen(host, pane).await?;
            return Err(io::Error::other(format!("{error}\n{screen}")).into());
        }
    };
    let serde_json::Value::String(screen) = response["result"]["read"]["text"].take() else {
        return Err(io::Error::other("Herdr wait-output omitted the matching frame").into());
    };
    signal.seen("matched visible output");
    Ok(screen)
}

pub(super) async fn open_picker(world: &World, host: &Session, source: &str) -> Result<String> {
    open_picker_in(world, host, source, "en").await
}

pub(super) async fn open_picker_in(
    world: &World,
    host: &Session,
    source: &str,
    language: &str,
) -> Result<String> {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/popup");
    host.invoke(&["plugin", "link", manifest, "--enabled"])
        .await?;
    let command = world.cli()?;
    let mut args = vec![
        "plugin".into(),
        "pane".into(),
        "open".into(),
        "--plugin".into(),
        "azami".into(),
        "--entrypoint".into(),
        "picker".into(),
        "--placement".into(),
        "zoomed".into(),
        "--target-pane".into(),
        source.into(),
    ];
    for (name, value) in command.as_std().get_envs() {
        if let Some(value) = value {
            args.push("--env".into());
            args.push(format!(
                "{}={}",
                name.to_string_lossy(),
                value.to_string_lossy()
            ));
        }
    }
    args.extend(["--env".into(), format!("AZAMI_LANG={language}")]);
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let opened = host.invoke(&args).await?;
    opened["result"]["plugin_pane"]["pane"]["pane_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| {
            io::Error::other(format!("Herdr Picker omitted its pane ID: {opened}")).into()
        })
}

mod real_cases {
    //! Compare Picker seating before input, after a turn, and after a conversation changes.

    use tokio::time::timeout_at;

    use super::*;
    use crate::member_show::await_shell;

    const CANDIDATE: &str = "picker-c";
    const FIRST_MESSAGE_HELP: &str = "herdr-picker-first-message-help";

    #[derive(Clone, Copy, Debug)]
    enum Case {
        ManagedCold,
        StockCold,
        Changed,
        Warm,
    }

    pub(super) async fn run(
        binary: &Path,
        peer: &Path,
        herdr: &Path,
        providers: &[&Provider],
    ) -> Result<()> {
        let [lead, recipient] = providers else {
            return Err(io::Error::other("Picker needs a coordinator and recipient").into());
        };
        let mut failed = Vec::new();
        let cases = if recipient.terminal_agent() == "codex" {
            &[
                Case::ManagedCold,
                Case::StockCold,
                Case::Changed,
                Case::Warm,
            ][..]
        } else {
            &[Case::Warm][..]
        };
        for &case in cases {
            println!("RUN Picker {case:?}");
            match run_case(binary, peer, herdr, lead, recipient, case).await {
                Ok(()) => println!("PASS Picker {case:?}"),
                Err(error) => {
                    eprintln!("FAIL Picker {case:?}: {error}");
                    failed.push(format!("{case:?}: {error}"));
                }
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(io::Error::other(failed.join(" | ")).into())
        }
    }

    async fn run_case(
        binary: &Path,
        peer: &Path,
        herdr: &Path,
        lead: &Provider,
        recipient: &Provider,
        case: Case,
    ) -> Result<()> {
        let mut world = World::start_real(binary, peer).await?;
        init_repository(&world).await?;
        let host = Session::start(herdr, &world).await?;
        let result = exercise(&mut world, &host, lead, recipient, case).await;
        result
            .and(host.stop().await.map_err(Into::into))
            .and(world.finish().await)
    }

    async fn exercise(
        world: &mut World,
        host: &Session,
        coordinator: &Provider,
        recipient: &Provider,
        case: Case,
    ) -> Result<()> {
        host.enable_worker(world)?;
        world.start_worker().await?;
        let lead = host.workspace_pane(world.root()).await?;
        let first = split(host, &lead).await?;
        let candidate = split(host, &first).await?;
        let lead = Window::start(world, host, coordinator, "picker-a", &lead).await?;
        let first = Window::start(world, host, recipient, "picker-b", &first).await?;
        host.invoke(&["pane", "rename", &candidate, CANDIDATE])
            .await?;
        let stock = matches!(case, Case::StockCold);
        let member = host
            .start_real_member(world, recipient, CANDIDATE, &candidate, stock)
            .await?;
        let mut windows = TeamPanes {
            lead,
            members: [
                first,
                Window {
                    pane: candidate.clone(),
                    label: CANDIDATE.into(),
                    member,
                },
            ],
        };

        warm(world, host, &windows.members[0], "picker peer", None).await?;
        let (team, first_id) = seat_first(&mut windows).await?;
        let initial = session(host, &candidate).await?;
        println!(
            "Picker {case:?} before fixture input: pane={candidate}, Herdr conversation={initial:?}"
        );
        let source = windows.lead.pane.clone();

        let mut cold_check = Ok(());
        let mut original = None;
        let picker = if stock {
            let japanese = open_picker_in(world, host, &source, "ja").await?;
            select_candidate(host, &japanese, CANDIDATE).await?;
            visible(
                host,
                &japanese,
                "--regex",
                "picker-c[^\\n]*Codex[^\\n]*会話待ち",
            )
            .await?;
            let frame = completed_screen(
                host,
                &japanese,
                "--match",
                "最初のメッセージを送ると、この窓を選べます",
            )
            .await?;
            let waiting = frame.lines().any(|line| {
                line.contains('❯')
                    && line.contains(CANDIDATE)
                    && line.trim_end_matches(['│', ' ']).ends_with("会話待ち")
            });
            if !waiting {
                return Err(
                    io::Error::other(format!("Awaiting window has a Role: {frame}")).into(),
                );
            }
            println!("Picker awaiting conversation (ja):\n{frame}");
            for seated in [&source, &windows.members[0].pane] {
                let view = host.invoke(&["pane", "get", seated]).await?;
                println!(
                    "Picker activity from Herdr for {seated}: {}",
                    view["result"]["pane"]["agent_status"],
                );
            }
            host.invoke(&["pane", "close", &japanese]).await?;

            let picker = open_picker(world, host, &source).await?;
            visible(host, &picker, "--match", TEAM).await?;
            cold_check = check_stock_cold(host, &picker, &mut windows, &team).await;
            if let Err(error) = &cold_check {
                eprintln!("Picker stock before input: {error}");
            }
            warm(world, host, &windows.members[1], "picker first", None).await?;
            visible(
                host,
                &picker,
                "--regex",
                &format!("{CANDIDATE}[^\\n]*{}", copy("herdr-picker-unselected")?),
            )
            .await?;
            picker
        } else {
            if !matches!(case, Case::ManagedCold) {
                original =
                    Some(warm(world, host, &windows.members[1], "picker first", None).await?);
            }
            open_picker(world, host, &source).await?
        };
        visible(host, &picker, "--match", TEAM).await?;
        review_second_seat(host, &picker, &candidate, &mut windows.lead.member).await?;
        if matches!(case, Case::Changed) {
            host.invoke(&["pane", "send-keys", &candidate, "ctrl+c"])
                .await?;
            await_shell(host, &candidate, world).await?;
            let replacement = host
                .start_real_member(world, recipient, "picker-changed", &candidate, false)
                .await?;
            windows.members[1].member = replacement;
            let current = warm(
                world,
                host,
                &windows.members[1],
                "picker changed",
                original.as_deref(),
            )
            .await?;
            println!(
                "Same pane {candidate}: reviewed conversation {original:?}, current conversation {current}"
            );
            host.invoke(&["pane", "send-keys", &picker, "enter"])
                .await?;
            let changed = copy("herdr-picker-add-changed")?;
            visible(
                host,
                &picker,
                "--match",
                changed.split_inclusive('.').next().unwrap_or(changed),
            )
            .await?;
            return only_original_seats(&mut windows.lead.member, &team).await;
        }
        host.invoke(&["pane", "send-keys", &picker, "enter"])
            .await?;
        visible(
            host,
            &picker,
            "--match",
            copy("herdr-picker-add-committed")?,
        )
        .await?;
        if !stock {
            let notice = format!(
                "azami: You joined Team {TEAM}. Your role is {ROLE}. Your coordinator is lead. Wait for work from the coordinator. No reply needed."
            );
            windows.members[1].member.await_turn_after(&notice).await?;
        }
        let shown = windows.members[1]
            .member
            .invoke(&["member", "show", "--team", &team], None)
            .await?;
        let context = &shown["result"]["contexts"][0];
        let actor = &context["actor"];
        let id = actor["member_id"]
            .as_str()
            .filter(|id| {
                actor["team_id"] == team
                    && context["result"]["member_overview"]["members"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|row| {
                            row["member_id"] == *id
                                && row["role_id"] == ROLE
                                && row["seat"]["pane_id"] == candidate
                        })
            })
            .ok_or_else(|| {
                io::Error::other(format!(
                    "Picker target has no confirmed {ROLE} seat: {shown}"
                ))
            })?;
        println!("Picker confirmed {id} as {ROLE} in pane {candidate}");
        if stock {
            // The isolated stock launch uses no daemon. The warm comparison here is
            // seating, while the managed and warm controls check actual delivery.
            return cold_check;
        }
        let [a, b] = &mut windows.members;
        assert_team_alive(
            TeamCheck::new(&team),
            [
                Seat::new("lead", "lead", &mut windows.lead.member),
                Seat::new(&first_id, "first", &mut a.member),
                Seat::new(id, ROLE, &mut b.member),
            ],
        )
        .await
    }

    async fn check_stock_cold(
        host: &Session,
        picker: &str,
        windows: &mut TeamPanes,
        team: &str,
    ) -> Result<()> {
        select_candidate(host, picker, CANDIDATE).await?;
        visible(
            host,
            picker,
            "--regex",
            "picker-c[^\\n]*Codex[^\\n]*First input",
        )
        .await?;
        let screen = completed_screen(host, picker, "--match", copy(FIRST_MESSAGE_HELP)?).await?;
        let candidate = &windows.members[1].pane;
        let row = screen
            .lines()
            .find(|line| line.contains('❯') && line.contains(CANDIDATE))
            .ok_or_else(|| io::Error::other("Picker candidate row is missing"))?;
        let inventory = windows.lead.member.invoke(&["pane", "list"], None).await?;
        let target = inventory["result"]["contexts"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|context| {
                context["result"]["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .find(|target| target["label"] == CANDIDATE)
            .ok_or_else(|| {
                io::Error::other(format!("CLI omitted Picker candidate: {inventory}"))
            })?;
        let cli = &target["seating"]["status"];
        let active = session(host, candidate).await?;
        println!(
            "Stock before input: pane={candidate}, Herdr conversation={active:?}, CLI seating={cli}, Picker row={row}"
        );
        println!("Picker awaiting conversation:\n{screen}");
        host.invoke(&["pane", "send-keys", picker, "space"]).await?;
        only_original_seats(&mut windows.lead.member, team).await?;
        let expected = copy(FIRST_MESSAGE_HELP);
        let expanded = completed_screen(host, picker, "--match", copy(FIRST_MESSAGE_HELP)?).await?;
        let selectable = expanded.contains(copy("herdr-picker-mark-member")?);
        if active.is_some() {
            return Err(io::Error::other(
                "Stock fixture had a conversation before the test supplied its first input",
            )
            .into());
        }
        if cli != "identity_pending" || row.contains(copy("herdr-picker-unselected")?) || selectable
        {
            return Err(io::Error::other(format!(
            "Unprompted stock pane is selectable: CLI seating={cli}, draft marked={selectable}; expected {FIRST_MESSAGE_HELP}\n{expanded}"
        )).into());
        }
        let expected = expected?;
        visible(host, picker, "--match", expected).await
    }

    async fn only_original_seats(lead: &mut Member, team: &str) -> Result<()> {
        let status = lead.invoke(&["team", "show", team], None).await?;
        let state = &status["result"]["contexts"][0]["result"];
        if state["seated_roles"] != 2
            || state["vacant_role_ids"]
                .as_array()
                .is_some_and(|roles| roles.iter().any(|role| role == ROLE))
        {
            return Err(io::Error::other(format!(
                "Picker changed the Team before valid confirmation: {status}"
            ))
            .into());
        }
        Ok(())
    }

    async fn session(host: &Session, pane: &str) -> Result<Option<String>> {
        let view = host.invoke(&["pane", "get", pane]).await?;
        Ok(view["result"]["pane"]["agent_session"]["value"]
            .as_str()
            .map(str::to_owned))
    }

    async fn warm(
        world: &World,
        host: &Session,
        window: &Window,
        input: &str,
        previous: Option<&str>,
    ) -> Result<String> {
        host.submit_prompt(&window.pane, input)
            .await
            .map_err(|error| {
                io::Error::other(format!("submit fixture turn in {}: {error}", window.label))
            })?;
        window
            .member
            .await_turn_after(input)
            .await
            .map_err(|error| {
                io::Error::other(format!("finish fixture turn in {}: {error}", window.label))
            })?;
        await_session(world, host, window, previous).await
    }

    async fn await_session(
        world: &World,
        host: &Session,
        window: &Window,
        previous: Option<&str>,
    ) -> Result<String> {
        timeout_at(world.deadline, async {
            loop {
                if let Some(current) = session(host, &window.pane).await?
                    && Some(current.as_str()) != previous
                {
                    return Ok(current);
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .map_err(|_| {
            io::Error::other(format!(
                "Herdr did not report the conversation for {}",
                window.label
            ))
        })?
    }
}
