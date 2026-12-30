//! An offline hook peer with explicitly scripted conversation boundaries.

use std::{
    ffi::OsString,
    io::{self, BufRead as _, Write},
};

use serde_json::{Value, json};

use super::PeerResult;

pub(super) fn peer(args: &[OsString]) -> Option<PeerResult<'_>> {
    if args.first()?.to_str()? != "agy-peer" {
        return None;
    }
    Some(Box::pin(async {
        let session = args
            .get(1)
            .and_then(|arg| arg.to_str())
            .ok_or_else(crate::peer::invalid)?;
        serve(session.to_owned())
    }))
}

fn serve(mut conversation: String) -> io::Result<()> {
    let mut output = io::stdout().lock();
    emit(
        &mut output,
        json!({"hookEventName":"SessionStart","conversationId":conversation}),
    )?;
    for line in io::stdin().lock().lines() {
        let action: Value = serde_json::from_str(&line?)?;
        match (action["start"].as_str(), action["prompt"].as_str()) {
            (Some(session), None) => {
                conversation = session.to_owned();
                emit(
                    &mut output,
                    json!({"hookEventName":"SessionStart","conversationId":conversation}),
                )?;
            }
            (None, Some(prompt)) => {
                emit(
                    &mut output,
                    json!({"hookEventName":"PreInvocation","conversationId":conversation,"lastUserInput":prompt}),
                )?;
                emit(
                    &mut output,
                    json!({"hookEventName":"Stop","conversationId":conversation,"fullyIdle":true,"continuationActive":false}),
                )?;
            }
            _ => return Err(crate::peer::invalid()),
        }
    }
    Ok(())
}

fn emit(output: &mut impl Write, event: Value) -> io::Result<()> {
    writeln!(output, "{event}")?;
    output.flush()
}
