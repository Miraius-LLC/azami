use super::*;

/// A matching seat and the committed Event that established its placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPlacement {
    pub seat: ActiveMemberSeat,
    pub event_id: String,
    pub ended: bool,
}

/// The acting seat selector and the limited ended-Team status exception.
#[derive(Clone, Copy)]
pub struct MemberEntryQuery<'a> {
    pub binding: &'a SeatBinding,
    pub team: Option<&'a RunId>,
    pub allow_ended_coordinator: bool,
}

impl Storage {
    /// Verify the complete matching placement set under the ledger writer fence.
    ///
    /// The synchronous callback can verify live observation or prepare a scoped
    /// proof. It must not access storage or wait for another admission lock.
    ///
    /// # Errors
    /// Returns a storage, registration, or observation failure.
    pub async fn with_member_entry<T: Send>(
        &self,
        query: MemberEntryQuery<'_>,
        credential: (&str, &[u8; 32]),
        confirm: impl FnOnce(Vec<MemberPlacement>) -> Result<T, LedgerError> + Send,
    ) -> Result<T, LedgerError> {
        let mut transaction = self.begin_ledger_write().await?;
        let result = read_member_placements(&mut transaction, query, credential)
            .await
            .and_then(confirm);
        transaction.finish(result).await
    }
}

pub(super) async fn read_member_placements(
    transaction: &mut LedgerWriteTx,
    query: MemberEntryQuery<'_>,
    (origin, digest): (&str, &[u8; 32]),
) -> Result<Vec<MemberPlacement>, LedgerError> {
    crate::workers::require_worker(transaction, &query.binding.node_id, origin, digest).await?;
    let mut placements = Vec::new();
    visit_discovery_histories(transaction.connection(), query.team, |history| {
        let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
        for role in run.effective_roles() {
            if run.is_ended()
                && !(query.allow_ended_coordinator
                    && run.has_late_delivery_receipts()
                    && role.id == run.start_facts().definition.coordinator)
            {
                continue;
            }
            if let Some(member) = run.occupant(&role.id)
                && run.seat_binding(member) == Some(query.binding)
            {
                let event_id = placement_event_id(history, member)
                    .ok_or(LedgerError::InvalidEvent)?
                    .to_owned();
                placements.push(MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: run.id().clone(),
                        member: member.clone(),
                        role: role.id.clone(),
                    },
                    event_id,
                    ended: run.is_ended(),
                });
            }
        }
        Ok(())
    })
    .await?;
    placements
        .sort_by(|a, b| (&a.seat.run.0, &a.seat.member.0).cmp(&(&b.seat.run.0, &b.seat.member.0)));
    Ok(placements)
}

// Occupancy is resolved by the validated Run replay. For an effective
// occupant, walk back to the last Event that installed their binding.
fn placement_event_id<'a>(history: &'a [LedgerEvent], member: &MemberId) -> Option<&'a str> {
    history.iter().rev().find_map(|row| {
        let placed = match &row.entry.event.transition {
            RunTransition::ChangeSeat(
                SeatingChange::Add { member, .. } | SeatingChange::Reseat { member, .. },
            ) => member,
            RunTransition::ChangeSeat(SeatingChange::Transfer { successor, .. }) => successor,
            _ => return None,
        };
        (placed == member).then_some(row.entry.event_id.as_str())
    })
}
