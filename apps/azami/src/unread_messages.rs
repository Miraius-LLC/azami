//! Local read markers for received Messages.

use std::os::fd::OwnedFd;

use azami_client::team_messages::TeamMessageReceipt;
use rustix::fs::{self, Mode, OFlags};
use sha2::{Digest as _, Sha256};

use crate::{
    formation_entry::MessageReadContext,
    private_state::{FILE_FLAGS, check_directory, check_file, open_directory, state_home},
    team_messages::is_recipient,
};

pub(super) struct UnreadMessages(OwnedFd);

impl UnreadMessages {
    pub(super) fn open() -> Option<Self> {
        open_directory(&state_home()?, "message-read")
            .ok()
            .map(Self)
    }

    pub(super) fn was_read(
        &self,
        context: &MessageReadContext,
        receipt: &TeamMessageReceipt,
    ) -> bool {
        check_file(&self.0, &marker(context, receipt)).unwrap_or(false)
    }

    pub(super) fn mark_read(&self, context: &MessageReadContext, receipt: &TeamMessageReceipt) {
        if !is_recipient(context, receipt) || check_directory(&self.0, true).is_err() {
            return;
        }
        // Creating an empty marker is atomic and has the same effect on retry.
        let _ = fs::openat(
            &self.0,
            marker(context, receipt).as_str(),
            FILE_FLAGS | OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY,
            Mode::RUSR | Mode::WUSR,
        );
    }
}

fn marker(context: &MessageReadContext, receipt: &TeamMessageReceipt) -> String {
    let scope = serde_json::to_vec(&(
        &context.origin,
        &context.team,
        &context.member,
        &receipt.message_id,
        receipt.accepted_unix_ms,
        &receipt.source_team_id,
        &receipt.source_member_id,
        receipt.operator_sender,
    ))
    .expect("Message receipt scope serializes");
    Sha256::digest(scope)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
