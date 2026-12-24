//! Deliver a first Task to a newly opened pane before any human input.

use std::{io, path::Path};

use azami_e2e::{
    Result, World, providers::Provider, scenarios::task::create::check_seating_notice,
    team::await_task_delivery, trace::Signal,
};

use crate::{formation::TeamPanes, real::Session};

pub(super) const REAL_EVENTS: [[&str; 2]; 2] = [
    ["direct-cold", "direct-warm"],
    ["agent-create-cold", "agent-create-warm"],
];

pub(super) async fn first_task(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = World::start(binary, peer).await?;
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "new", first, second).await?;
            main.await_windows().await?;
            let team = main.form("first-task").await?;

            // The coordinator creates the Team and assigns the Task. No command
            // or prompt is sent from the new Member through the fixture.
            let recipient = format!("id={}", team.members[0]);
            let body = "First Task for the new pane.";
            let received = main
                .lead
                .member
                .invoke(
                    &[
                        "task",
                        "create",
                        &recipient,
                        "--summary",
                        body,
                        "--team",
                        &team.id,
                    ],
                    None,
                )
                .await?;
            let task = received["result"]["task_id"].as_str().ok_or_else(|| {
                io::Error::other(format!("task create omitted the ID: {received}"))
            })?;
            let first_input =
                Signal::begin("first Task input and receipt in the new Herdr conversation");
            if let Err(error) = await_task_delivery(
                &mut main.lead.member,
                &main.members[0].member,
                &team.id,
                task,
                body,
            )
            .await
            {
                first_input.missing();
                eprintln!("First Task {task} has no input: {error}");
                main.capture(&world, &host, &team).await;
                return Err(error);
            }
            first_input.seen("the new Member's conversation contains the first Task");

            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            neighbor.await_windows().await?;
            let other = neighbor.form("neighbor").await?;
            main.check(&team, &neighbor, Some(&other), &[], &[]).await?;
            check_seating_notice(&main.members[0].member, "first-task")?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}

/// Observe the real pane before any human input, then use that same pane as the control.
pub(super) async fn first_real_task(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    let [first, second] = providers else {
        return Err(io::Error::other("the real comparison needs two agents").into());
    };
    let mut failures = Vec::new();
    for (direct, events) in [true, false].into_iter().zip(REAL_EVENTS) {
        let launch = if direct {
            "direct (private, no daemon)"
        } else {
            "agent create"
        };
        println!("RUN first Task via {launch}");
        println!("EVENT BEGIN {}", events[0]);
        let signal = Signal::begin(format!("first Task preparation via {launch}"));
        let mut world = World::start_real(binary, peer).await?;
        let host = Session::start(herdr, world.root(), world.deadline).await?;
        host.enable_worker(&world)?;
        world.start_worker().await?;
        let result = real_trial(&world, &host, first, second, direct, events, &signal).await;
        let finish = host.stop().await;
        let worker = world.finish().await;
        if let Err(error) = result.and(finish.map_err(Into::into)).and(worker) {
            eprintln!("FAIL first Task via {launch}: {error}");
            failures.push(format!("{launch}: {error}"));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(failures.join(" | ")).into())
    }
}

async fn real_trial(
    world: &World,
    host: &Session,
    first: &Provider,
    second: &Provider,
    direct: bool,
    [cold_event, warm_event]: [&str; 2],
    preparation: &Signal,
) -> Result<()> {
    let panes = TeamPanes::start_with_first_input(world, host, "new", first, second, direct).await;
    let mut main = panes.inspect_err(|error| preparation.tool_failed(&error.to_string()))?;
    let recipient = main.members[0].label.clone();
    let pane = main.members[0].pane.clone();
    preparation.seen("opened the real recipient without a fixture prompt");

    let readiness = Signal::begin("unprompted recipient in the public window inventory");
    main.lead.member.await_target_labels(&[&recipient]).await?;
    let inventory = main.lead.member.invoke(&["pane", "list"], None).await?;
    let target = inventory["result"]["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|target| target["label"] == recipient)
        .ok_or_else(|| io::Error::other("the public inventory omitted the cold pane"))?;
    let seating = &target["seating"];
    let cold_ready = target["freshness"] == "current" && seating["status"] == "ready";
    let has_guidance = seating["guidance"]
        .as_str()
        .is_some_and(|guidance| !guidance.is_empty())
        && seating["next_commands"]
            .as_array()
            .is_some_and(|commands| !commands.is_empty());
    println!("Cold pane inventory: {inventory}");
    println!(
        "Cold Herdr pane: {}",
        host.invoke(&["pane", "get", &pane]).await?
    );

    let mut team = None;
    let mut first_task = None;
    let cold: Result<()> = async {
        if !cold_ready {
            let reason = if has_guidance {
                "unprompted recipient was not ready; the inventory provided guidance"
            } else {
                "unprompted recipient was not ready and the inventory omitted guidance"
            };
            readiness.product_failed(reason);
            return Err(io::Error::other(reason).into());
        }
        let formed = team.insert(main.form("first-task").await?);
        readiness.seen("recipient could be seated before human input");
        let summary = "First Task for the new pane.";
        let id = issue(&mut main, formed, summary).await?;
        let evidence = Signal::begin("first Task in the unprompted conversation");
        if let Err(error) = await_task_delivery(
            &mut main.lead.member,
            &main.members[0].member,
            &formed.id,
            &id,
            summary,
        )
        .await
        {
            evidence.missing();
            first_task = Some((id, summary));
            return Err(error);
        }
        evidence.seen("the Task appeared in the unprompted conversation");
        read_task(&mut main, formed, &id, summary).await?;
        main.check_alone(formed).await?;
        check_seating_notice(&main.members[0].member, "first-task")
    }
    .await;
    match &cold {
        Ok(()) => println!("EVENT PASS {cold_event}"),
        Err(error) => eprintln!("Cold first Task: {error}"),
    }

    println!("EVENT BEGIN {warm_event}");
    const HUMAN: &str = "Fixture human control turn.";
    host.submit_prompt(&pane, HUMAN).await?;
    let warm = Signal::begin("control input in the same conversation");
    if let Err(error) = main.members[0].member.await_turn_after(HUMAN).await {
        warm.missing();
        println!(
            "Warm input recorded: {:?}; pane: {:?}",
            main.members[0].member.has_input_line(HUMAN),
            host.invoke(&["pane", "get", &pane]).await
        );
        if let Ok(screen) = host.output(&["pane", "read", &pane, "--lines", "20"]).await {
            println!("Warm screen: {}", String::from_utf8_lossy(&screen.stdout));
        }
        return Err(io::Error::other(format!("warm control did not finish: {error}")).into());
    }
    warm.seen("the control turn finished in the original pane");
    main.lead.member.await_target_labels(&[&recipient]).await?;
    let team = match team {
        Some(formed) => formed,
        None => main.form("first-task").await?,
    };
    let (id, summary) = match first_task {
        Some(task) => task,
        None => {
            let summary = "Task after one human turn.";
            (issue(&mut main, &team, summary).await?, summary)
        }
    };
    match await_task_delivery(
        &mut main.lead.member,
        &main.members[0].member,
        &team.id,
        &id,
        summary,
    )
    .await
    {
        Ok(()) => warm.seen("the Task appeared after the control turn"),
        Err(error) => {
            warm.missing();
            return Err(error);
        }
    }
    match read_task(&mut main, &team, &id, summary).await {
        Ok(()) => println!("Warm control read Task {id} in the original window"),
        Err(error) => {
            task_status(&mut main, &team, &id).await;
            return Err(
                io::Error::other(format!("warm control did not read Task {id}: {error}")).into(),
            );
        }
    }
    main.check_alone(&team).await?;
    println!("EVENT PASS {warm_event}");
    cold
}

async fn issue(
    windows: &mut TeamPanes,
    team: &crate::formation::FormedTeam,
    summary: &str,
) -> Result<String> {
    let recipient = format!("id={}", team.members[0]);
    let response = windows
        .lead
        .member
        .invoke(
            &[
                "task",
                "create",
                &recipient,
                "--summary",
                summary,
                "--team",
                &team.id,
            ],
            None,
        )
        .await?;
    let id = response["result"]["task_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("Task create omitted the ID: {response}")))?;
    println!("Issued Task {id}");
    Ok(id.to_owned())
}

async fn read_task(
    windows: &mut TeamPanes,
    team: &crate::formation::FormedTeam,
    id: &str,
    summary: &str,
) -> Result<()> {
    let receiver = &mut windows.members[0].member;
    let list = receiver
        .invoke(&["task", "list", "--team", &team.id], None)
        .await?;
    let rows = list["result"]["contexts"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|context| {
            context["result"]["entries"]
                .as_array()
                .into_iter()
                .flatten()
        });
    if !rows
        .into_iter()
        .any(|row| row["task_id"] == id && row["summary"] == summary)
    {
        return Err(
            io::Error::other(format!("assignee CLI did not show Task {id}: {list}")).into(),
        );
    }
    Ok(())
}

async fn task_status(windows: &mut TeamPanes, team: &crate::formation::FormedTeam, id: &str) {
    println!(
        "Sender status for {id}: {:?}",
        windows
            .lead
            .member
            .invoke(&["task", "list", "--team", &team.id], None)
            .await
    );
}
