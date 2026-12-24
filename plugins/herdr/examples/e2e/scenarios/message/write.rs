//! Check the native and terminal inputs for the same delivered Message.

use std::{io, path::Path};

use azami_e2e::{Result, World, providers, world::formation::SeatedTeam};

use crate::real::Session;

const CONTROL: &str = "fixture-terminal-input-control";
const BODY: &str = "Use the native channel for this Message.";
const RECIPIENT: &str = "native-recipient";
pub(crate) const NATIVE_EVENT: &str = "native-input";

pub(super) async fn native_input(binary: &Path, peer: &Path, herdr: &Path) -> Result<()> {
    println!("EVENT BEGIN {NATIVE_EVENT}");
    let (mut world, host) = Session::attach(herdr, World::start(binary, peer).await?).await?;
    let outcome = async {
        let providers = providers::available(world.agents())?;
        let [sender, recipient] = providers.as_slice() else {
            return Err(io::Error::other("native input needs two substitute agents").into());
        };
        world.start_worker().await?;
        let mut windows = [
            sender.start(&world, "native-sender").await?,
            recipient
                .start_with(&world, RECIPIENT, &[("AZAMI_E2E_CAPTURE_TERMINAL_INPUT", "1")])
                .await?,
            recipient.start(&world, "native-verifier").await?,
        ];
        let panes = host.invoke(&["pane", "list"]).await?;
        let recipient = panes["result"]["panes"]
            .as_array()
            .and_then(|panes| panes.iter().find(|pane| pane["label"] == RECIPIENT))
            .and_then(|pane| pane["pane_id"].as_str())
            .ok_or_else(|| io::Error::other("the terminal input recorder has no pane"))?;

        // Check the recorder with real pane input before relying on an empty count.
        host.invoke(&["pane", "send-text", recipient, CONTROL]).await?;
        host.invoke(&["pane", "send-keys", recipient, "Enter"]).await?;
        windows[1].await_terminal_input(CONTROL).await?;
        if windows[1].terminal_input_count(CONTROL)? != 1 || windows[1].has_input_line(CONTROL)? {
            return Err(io::Error::other("the terminal input recorder failed its control").into());
        }

        let team = SeatedTeam::create(&world, &mut windows, "native-input").await?;
        let delivery = windows[0]
            .sends_to(&format!("id={}", team.reviewer_id), BODY)
            .await?;
        windows[1].await_input_line(BODY).await?;
        let terminal = windows[1].terminal_input_count(BODY)?;
        let transport = azami_e2e::trace::Signal::begin("exclusive native Message input");
        if terminal != 0 || !windows[1].has_input_line(BODY)? {
            let detail = format!(
                "Message {delivery} did not enter exclusively through the native channel: terminal={terminal}"
            );
            transport.product_failed(&detail);
            return Err(io::Error::other(detail).into());
        }
        transport.seen("terminal=0, native=1");
        team.check_alive(&mut windows, &[], &[], &[], &[]).await?;
        Ok(())
    }
    .await;
    let finish = Session::finish(host, world).await;
    outcome.and(finish)?;
    println!("EVENT PASS {NATIVE_EVENT}");
    Ok(())
}

pub(crate) async fn real_message(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&azami_e2e::providers::Provider],
) -> Result<()> {
    let [first, second] = providers else {
        return Err(io::Error::other("real Message needs two agents").into());
    };
    let mut world = World::start_real(binary, peer).await?;
    let host = Session::start(herdr, world.root(), world.deadline).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let result = async {
        let mut panes =
            crate::formation::TeamPanes::start(&world, &host, "message", first, second).await?;
        panes.await_windows().await?;
        let team = panes.form("real-message").await?;
        let member = format!("id={}", team.members[0]);
        let sent = panes.lead.member.sends_to(&member, BODY).await?;
        let receiver = &mut panes.members[0].member;
        receiver.await_input_line(BODY).await?;
        let read = receiver
            .invoke(&["message", "read", &sent, "--team", &team.id], None)
            .await?;
        let rows = read["result"]["messages"].as_array().into_iter().flatten();
        if !rows
            .into_iter()
            .any(|row| row["message_id"] == sent && row["body"] == BODY)
        {
            return Err(io::Error::other(format!(
                "assignee did not read the exact Message: {read}"
            ))
            .into());
        }
        let reply = "Reply from a real hosted conversation.";
        let sent = receiver.sends_to("lead", reply).await?;
        panes.lead.member.await_input_line(reply).await?;
        let read = panes
            .lead
            .member
            .invoke(&["message", "read", &sent, "--team", &team.id], None)
            .await?;
        let rows = read["result"]["messages"].as_array().into_iter().flatten();
        if !rows
            .into_iter()
            .any(|row| row["message_id"] == sent && row["body"] == reply)
        {
            return Err(io::Error::other(format!(
                "coordinator did not read the exact reply: {read}"
            ))
            .into());
        }
        panes.check_alone(&team).await
    }
    .await;
    let finish = host.stop().await.map_err(Into::into);
    let worker = world.finish().await;
    result.and(finish).and(worker)
}
