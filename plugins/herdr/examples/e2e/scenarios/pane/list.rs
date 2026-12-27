//! A missing first observation does not require a new CLI invocation.

use std::{fs, io, path::Path};

use azami_e2e::{Result, World, providers::Provider, trace::Signal};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::UnixListener,
    time::timeout_at,
};

use crate::real::Session;

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    provider: &Provider,
) -> Result<()> {
    let world = World::start(binary, peer).await?;
    let (mut world, host) = Session::attach(herdr, world).await?;
    let result = lists_after_first_observation(&mut world, &host, provider).await;
    result.and(Session::finish(host, world).await)
}

async fn lists_after_first_observation(
    world: &mut World,
    host: &Session,
    provider: &Provider,
) -> Result<()> {
    world.start_worker().await?;
    let pane = host.workspace_pane(world.root()).await?;
    let mut caller = host
        .start_member(world, provider, "first-pane", &pane)
        .await?;
    let expected = caller.await_adapter_seating_target(&pane).await?;

    let socket = world.root().join("runtime/azami-hooks/receipt.sock");
    let live = socket.with_file_name("receipt-live.sock");
    fs::rename(&socket, &live)?;
    let unpublished = UnixListener::bind(&socket)?;
    let observation = async {
        let (mut stream, _) = unpublished.accept().await?;
        let mut request = Vec::new();
        stream.read_to_end(&mut request).await?;
        let request: Value = serde_json::from_slice(&request)?;
        if request["resolve_targets"]["sources"] != json!([pane]) {
            return Err(io::Error::other("expected a lookup for the calling pane").into());
        }
        // Release the original listener before completing the empty response.
        // Any subsequent attempt can observe the same pane and conversation.
        fs::rename(&live, &socket)?;
        stream.write_all(b"[]").await?;
        Signal::begin("first pane-list lookup").seen("caller observation absent once");
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    };
    let (result, observed) = timeout_at(world.deadline.at(), async {
        tokio::join!(caller.invoke(&["pane", "list"], None), observation)
    })
    .await?;
    observed?;
    let listed = result?;
    if !listed
        .pointer("/result/targets")
        .and_then(Value::as_array)
        .is_some_and(|targets| {
            targets
                .iter()
                .any(|target| target["target_id"] == expected && target["eligible"] == true)
        })
    {
        return Err(io::Error::other("the same command did not return its ready pane").into());
    }
    Ok(())
}
