//! Cross-Team continuation claims under the shared placement and Delivery writer.

use super::{
    rebind::{MemberRebind, append_rebind, finish_observed},
    *,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

macro_rules! query {
    ($tx:expr, |$db:ident| $query:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($db) => $query,
            LedgerConnection::Postgres($db) => $query,
        }
    };
}

/// A Worker-authenticated use of a foreground continuation.
pub struct ContinuationUse<'a> {
    pub anchor: &'a SeatBinding,
    pub destination: &'a SeatBinding,
    pub generation: &'a str,
    pub order: i64,
    pub prompt: &'a str,
    pub revision: &'a str,
    pub scope_revision: &'a str,
    pub expires_at_ms: i64,
    pub anchor_launch: &'a str,
    pub anchor_transcript: &'a str,
    pub destination_launch: &'a str,
    pub destination_transcript: &'a str,
}

impl ContinuationUse<'_> {
    fn digest(&self) -> Result<String, LedgerError> {
        if self.generation.is_empty()
            || self.order <= 0
            || self.prompt.is_empty()
            || self.revision.is_empty()
            || [
                self.anchor_launch,
                self.anchor_transcript,
                self.destination_launch,
                self.destination_transcript,
            ]
            .iter()
            .any(|id| id.is_empty())
            || (self.anchor == self.destination
                && (self.anchor_launch, self.anchor_transcript)
                    != (self.destination_launch, self.destination_transcript))
            || self.anchor.node_id != self.destination.node_id
            || [self.anchor, self.destination].into_iter().any(|binding| {
                binding.node_id.is_empty()
                    || binding.pane_id.is_empty()
                    || binding.session_id.is_empty()
            })
        {
            return Err(LedgerError::InvalidCommand);
        }
        digest(&(
            &self.anchor.node_id,
            &self.anchor.pane_id,
            &self.anchor.session_id,
            &self.destination.pane_id,
            &self.destination.session_id,
            self.generation,
            self.order,
            self.prompt,
            self.revision,
            self.expires_at_ms,
            self.anchor_launch,
            self.anchor_transcript,
            self.destination_launch,
            self.destination_transcript,
        ))
    }

    fn check_fresh(&self) -> Result<(), LedgerError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
            .ok_or(LedgerError::TargetSessionIneligible)?;
        if now >= self.expires_at_ms {
            return Err(LedgerError::TargetSessionIneligible);
        }
        Ok(())
    }

    fn recorded_intent(&self) -> Result<String, LedgerError> {
        digest(&(self.digest()?, self.scope_revision))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow, Serialize)]
struct Lineage {
    lineage_id: String,
    head_pane: String,
    head_session: String,
    generation: String,
    use_order: i64,
    placements: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Placement {
    team: String,
    member: String,
    event: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct PlannedPlacement {
    source: Placement,
    target_occupants: Vec<Placement>,
}

/// Immutable scope prepared against the Ledger before comparing observations.
#[derive(Debug, PartialEq, Eq)]
pub struct ContinuationPlan {
    intent: String,
    source: SeatBinding,
    lineage: Option<Lineage>,
    placements: Vec<PlannedPlacement>,
    target_baseline: Option<Lineage>,
}

impl ContinuationPlan {
    pub fn source(&self) -> &SeatBinding {
        &self.source
    }

    pub fn has_scope(&self) -> bool {
        self.lineage.is_some() || !self.placements.is_empty()
    }

    /// Pin the exact placement set and the source pane observation.
    pub fn scope_revision(&self, source_observation: Option<&str>) -> Result<String, LedgerError> {
        digest(&(
            &self.intent,
            &self.source.pane_id,
            &self.source.session_id,
            &self.lineage,
            &self.placements,
            &self.target_baseline,
            source_observation,
        ))
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContinuationOutcome {
    pub teams: Vec<ContinuationTeamOutcome>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContinuationTeamOutcome {
    pub team: String,
    pub member: String,
    pub moved: bool,
    pub continued: Vec<(String, String)>,
}

impl Storage {
    /// Pin the exact source placement Events for one classified use.
    ///
    /// # Errors
    /// Rejects retired order, invalid scope, and failed Worker authentication.
    pub async fn plan_continuation(
        &self,
        credential: (&str, &[u8; 32]),
        use_event: &ContinuationUse<'_>,
    ) -> Result<ContinuationPlan, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let result = plan(&mut read.0, credential, use_event).await;
        read.finish(result).await
    }

    /// Look up one exact use result without applying it to current placements.
    ///
    /// # Errors
    /// Rejects invalid credentials, mismatching intent, or unreadable records.
    pub async fn recorded_continuation(
        &self,
        credential: (&str, &[u8; 32]),
        use_event: &ContinuationUse<'_>,
    ) -> Result<Option<ContinuationOutcome>, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let result = async {
            authenticate(&mut read.0, credential, use_event).await?;
            recorded(&mut read.0, use_event, &use_event.recorded_intent()?).await
        }
        .await;
        read.finish(result).await
    }

    /// Compare the plan and commit eligible placements, successor Deliveries,
    /// and the prompt's immutable outcomes together.
    ///
    /// # Errors
    /// Rejects stale scope or failed confirmation. A lost commit response can
    /// be reconciled with `recorded_continuation`.
    pub async fn commit_continuation<G: Send + 'static>(
        &self,
        credential: (&str, &[u8; 32]),
        use_event: &ContinuationUse<'_>,
        expected: &ContinuationPlan,
        occurred_at: i64,
        confirm: impl AsyncFnOnce() -> (G, Result<Option<String>, LedgerError>),
    ) -> Result<ContinuationOutcome, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            authenticate(&mut tx.0, credential, use_event).await?;
            let intent = use_event.recorded_intent()?;
            if let Some(result) = recorded(&mut tx.0, use_event, &intent).await? {
                return Ok((Ok((result, true)), None));
            }
            use_event.check_fresh()?;
            let current = plan(&mut tx.0, credential, use_event).await?;
            if &current != expected || !current.has_scope() {
                return Err(LedgerError::SeatBindingChanged);
            }
            let outcome = apply(
                &mut tx,
                use_event,
                &current,
                use_event.revision,
                occurred_at,
            )
            .await?;
            let (guard, checked) = confirm().await;
            let result = async {
                let window = checked?;
                use_event.check_fresh()?;
                // Without an observed window there is no evidence that this
                // continuation left the original delivery window.
                if let Some(window) = window.as_deref() {
                    for team in outcome.teams.iter().filter(|team| team.moved) {
                        super::messages::direct::record_moved_message_notices(
                            &mut tx,
                            &RunId(team.team.clone()),
                            Some(&MemberId(team.member.clone())),
                            Some(window),
                        )
                        .await?;
                    }
                    use_event.check_fresh()?;
                }
                Ok((outcome, false))
            }
            .await;
            Ok((result, Some(guard)))
        }
        .await;
        let (result, guard) = result.unwrap_or_else(|error| (Err(error), None));
        let commit = result.is_ok();
        let complete = tx.0.complete(commit);
        let completion = match guard {
            Some(guard) => finish_observed(guard, complete)
                .await
                .unwrap_or(Err(LedgerError::Write)),
            None => complete.await,
        };
        prepared_completion(result, completion).0
    }
}

async fn authenticate(
    tx: &mut LedgerTransaction,
    (origin, digest): (&str, &[u8; 32]),
    use_event: &ContinuationUse<'_>,
) -> Result<(), LedgerError> {
    crate::workers::require_worker_on_connection(
        tx.connection(),
        &use_event.anchor.node_id,
        origin,
        digest,
    )
    .await
}

async fn recorded(
    tx: &mut LedgerTransaction,
    use_event: &ContinuationUse<'_>,
    intent: &str,
) -> Result<Option<ContinuationOutcome>, LedgerError> {
    let row = query!(tx, |db| {
        sqlx::query_as::<_, (String, String)>(
            "SELECT intent, outcome FROM azami_continuation_uses
             WHERE node_id = $1 AND prompt_id = $2",
        )
        .bind(&use_event.anchor.node_id)
        .bind(use_event.prompt)
        .fetch_optional(db)
        .await
    })
    .map_err(|_| LedgerError::Read)?;
    row.map(|(stored, outcome)| {
        if stored != intent {
            return Err(LedgerError::CommandConflict);
        }
        serde_json::from_str(&outcome).map_err(|_| LedgerError::InvalidEvent)
    })
    .transpose()
}

#[derive(FromRow)]
struct StoredBranch {
    launch: String,
    transcript: String,
    #[sqlx(flatten)]
    lineage: Lineage,
}

async fn lineage_at(
    tx: &mut LedgerTransaction,
    binding: &SeatBinding,
    launch: &str,
    transcript: &str,
) -> Result<Option<Lineage>, LedgerError> {
    let branch = query!(tx, |db| {
        sqlx::query_as::<_, StoredBranch>(
            "SELECT b.launch, b.transcript, l.lineage_id, l.head_pane, l.head_session, l.generation,
                    l.use_order, l.placements
             FROM azami_continuation_branches b
             JOIN azami_continuation_lineages l USING (node_id, lineage_id)
             WHERE b.node_id = $1 AND b.pane_id = $2 AND b.session_id = $3",
        )
        .bind(&binding.node_id)
        .bind(&binding.pane_id)
        .bind(&binding.session_id)
        .fetch_optional(db)
        .await
    })
    .map_err(|_| LedgerError::Read)?;
    branch
        .map(|branch| {
            if branch.launch != launch || branch.transcript != transcript {
                return Err(LedgerError::TargetSessionIneligible);
            }
            Ok(branch.lineage)
        })
        .transpose()
}

async fn plan(
    tx: &mut LedgerTransaction,
    credential: (&str, &[u8; 32]),
    use_event: &ContinuationUse<'_>,
) -> Result<ContinuationPlan, LedgerError> {
    let intent = use_event.digest()?;
    authenticate(tx, credential, use_event).await?;
    let lineage = lineage_at(
        tx,
        use_event.anchor,
        use_event.anchor_launch,
        use_event.anchor_transcript,
    )
    .await?;
    if lineage.as_ref().is_some_and(|lineage| {
        lineage.generation == use_event.generation && lineage.use_order >= use_event.order
    }) {
        return Err(LedgerError::TargetSessionIneligible);
    }
    let target_baseline = if use_event.anchor == use_event.destination {
        None
    } else {
        lineage_at(
            tx,
            use_event.destination,
            use_event.destination_launch,
            use_event.destination_transcript,
        )
        .await?
        .filter(|occupied| lineage.as_ref() != Some(occupied))
    };
    if target_baseline.as_ref().is_some_and(|occupied| {
        occupied.placements.is_some()
            || (occupied.generation == use_event.generation
                && occupied.use_order >= use_event.order)
    }) {
        return Err(LedgerError::TargetSessionIneligible);
    }
    let source = lineage.as_ref().map_or_else(
        || use_event.anchor.clone(),
        |lineage| SeatBinding {
            window_id: None,
            node_id: use_event.anchor.node_id.clone(),
            pane_id: lineage.head_pane.clone(),
            session_id: lineage.head_session.clone(),
        },
    );
    if source == *use_event.destination && lineage.is_some() {
        return Ok(ContinuationPlan {
            intent,
            source,
            lineage,
            placements: Vec::new(),
            target_baseline,
        });
    }
    let carried = lineage
        .as_ref()
        .and_then(|lineage| lineage.placements.as_deref())
        .map(serde_json::from_str::<Vec<Placement>>)
        .transpose()
        .map_err(|_| LedgerError::InvalidEvent)?;
    let mut placements = Vec::new();
    enrolled_seats::visit_binding_histories(tx.connection(), &source, true, |rows| {
        let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
        for role in run.effective_roles() {
            if let Some(member) = run.occupant(&role.id)
                && run.seat_binding(member) == Some(&source)
            {
                let event = member_entry::placement_event_id(rows, member)
                    .ok_or(LedgerError::InvalidEvent)?;
                let placement = Placement {
                    team: run.id().0.clone(),
                    member: member.0.clone(),
                    event: event.into(),
                };
                if carried
                    .as_ref()
                    .is_none_or(|scope| scope.contains(&placement))
                {
                    let target_occupants = run
                        .effective_roles()
                        .filter_map(|role| {
                            let occupant = run.occupant(&role.id)?;
                            let binding = run.seat_binding(occupant)?;
                            (occupant != member
                                && binding.node_id == use_event.destination.node_id
                                && (binding.pane_id == use_event.destination.pane_id
                                    || binding.session_id == use_event.destination.session_id))
                                .then_some(occupant)
                        })
                        .map(|occupant| {
                            Ok(Placement {
                                team: run.id().0.clone(),
                                member: occupant.0.clone(),
                                event: member_entry::placement_event_id(rows, occupant)
                                    .ok_or(LedgerError::InvalidEvent)?
                                    .into(),
                            })
                        })
                        .collect::<Result<Vec<_>, LedgerError>>()?;
                    placements.push(PlannedPlacement {
                        source: placement,
                        target_occupants,
                    });
                }
            }
        }
        Ok(())
    })
    .await?;
    Ok(ContinuationPlan {
        intent,
        source,
        lineage,
        placements,
        target_baseline,
    })
}

async fn apply(
    tx: &mut LedgerWriteTx,
    use_event: &ContinuationUse<'_>,
    plan: &ContinuationPlan,
    revision: &str,
    occurred_at: i64,
) -> Result<ContinuationOutcome, LedgerError> {
    let mut result = ContinuationOutcome { teams: Vec::new() };
    let mut carried = Vec::new();
    let destination = use_event.destination;
    let moving = &plan.source != destination;
    if moving && !plan.placements.is_empty() {
        require_active(
            tx,
            GatedEventKind::MemberRebound.name(),
            CONTINUATION_REBIND_VERSION,
        )
        .await?;
        for planned in &plan.placements {
            let placement = &planned.source;
            let team = RunId(placement.team.clone());
            let member = MemberId(placement.member.clone());
            let rows = read_run_events_through(tx.connection(), &team, i64::MAX).await?;
            let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
            let mut run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
            let mut outcome = ContinuationTeamOutcome {
                team: placement.team.clone(),
                member: placement.member.clone(),
                moved: planned.target_occupants.is_empty(),
                continued: Vec::new(),
            };
            if outcome.moved {
                let command = format!(
                    "continuation-{}",
                    digest(&(&plan.intent, &team.0, &member.0))?
                );
                let event = format!("member-rebind:{command}");
                let entry = NewLedgerEvent {
                    event_id: event.clone(),
                    occurred_at,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: Some(destination.node_id.clone()),
                    command_id: Some(command.clone()),
                    causation_id: Some(placement.event.clone()),
                    event: RunEvent {
                        run: team.clone(),
                        transition: RunTransition::MemberRebound {
                            member: member.clone(),
                            previous_placement: placement.event.clone(),
                            coordinator_placement: run
                                .occupant(&run.start_facts().definition.coordinator)
                                .and_then(|coordinator| {
                                    member_entry::placement_event_id(&rows, coordinator)
                                })
                                .unwrap_or_default()
                                .into(),
                            destination: destination.clone(),
                            binding_revision: revision.into(),
                        },
                    },
                };
                outcome.continued = append_rebind(
                    tx,
                    &MemberRebind {
                        run: &team,
                        member: &member,
                        previous_placement: &placement.event,
                        destination,
                        binding_revision: revision,
                        command_id: &command,
                        occurred_at,
                    },
                    entry,
                    &SeatingActor::EnrolledWorker {
                        node_id: destination.node_id.clone(),
                    },
                    &mut run,
                    &rows,
                    (rebind::RebindDelivery::Native, true),
                )
                .await?
                .into_iter()
                .map(|(task, delivery)| (task.0, delivery.0))
                .collect();
                carried.push(Placement {
                    event,
                    team: placement.team.clone(),
                    member: placement.member.clone(),
                });
            }
            let notice = format!("continuation-notice-{}", digest(&(&plan.intent, &team.0))?);
            message_notices::register_continuation(
                tx,
                &notice,
                &run,
                (&member, outcome.moved),
                occurred_at,
            )
            .await?;
            result.teams.push(outcome);
        }
    }
    if plan.lineage.is_some() || !plan.placements.is_empty() {
        let lineage = if let Some(lineage) = &plan.lineage {
            lineage.lineage_id.clone()
        } else {
            digest(&(
                &destination.node_id,
                &plan.source.pane_id,
                &plan.source.session_id,
                use_event.anchor_launch,
                use_event.anchor_transcript,
            ))?
        };
        let scope = if moving {
            Some(serde_json::to_string(&carried).map_err(|_| LedgerError::Write)?)
        } else {
            plan.lineage
                .as_ref()
                .and_then(|lineage| lineage.placements.clone())
        };
        query!(&mut tx.0, |db| {
            sqlx::query(
                "INSERT INTO azami_continuation_lineages
                 (node_id, lineage_id, head_pane, head_session, generation, use_order, placements)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)
                 ON CONFLICT (node_id, lineage_id) DO UPDATE
                 SET head_pane = excluded.head_pane, head_session = excluded.head_session,
                     generation = excluded.generation, use_order = excluded.use_order,
                     placements = excluded.placements",
            )
            .bind(&destination.node_id)
            .bind(&lineage)
            .bind(&destination.pane_id)
            .bind(&destination.session_id)
            .bind(use_event.generation)
            .bind(use_event.order)
            .bind(scope)
            .execute(db)
            .await
            .map(|result| result.rows_affected())
        })
        .map_err(|_| LedgerError::Write)?;
        for (branch, launch, transcript) in [
            (
                use_event.anchor,
                use_event.anchor_launch,
                use_event.anchor_transcript,
            ),
            (
                destination,
                use_event.destination_launch,
                use_event.destination_transcript,
            ),
        ] {
            query!(&mut tx.0, |db| {
                sqlx::query(
                    "INSERT INTO azami_continuation_branches (node_id, pane_id, session_id, launch, transcript, lineage_id)
                     VALUES ($1, $2, $3, $4, $5, $6)
                     ON CONFLICT (node_id, pane_id, session_id) DO UPDATE SET lineage_id = excluded.lineage_id",
                )
                .bind(&branch.node_id)
                .bind(&branch.pane_id)
                .bind(&branch.session_id)
                .bind(launch)
                .bind(transcript)
                .bind(&lineage)
                .execute(db).await
                .map(|result| result.rows_affected())
            })
            .map_err(|_| LedgerError::Write)?;
        }
    }
    if moving
        && !plan.placements.is_empty()
        && let Some(baseline) = &plan.target_baseline
    {
        query!(&mut tx.0, |db| {
            sqlx::query(
                "DELETE FROM azami_continuation_lineages
                 WHERE node_id = $1 AND lineage_id = $2 AND NOT EXISTS (
                     SELECT 1 FROM azami_continuation_branches
                     WHERE node_id = $1 AND lineage_id = $2
                 )",
            )
            .bind(&destination.node_id)
            .bind(&baseline.lineage_id)
            .execute(db)
            .await
            .map(|result| result.rows_affected())
        })
        .map_err(|_| LedgerError::Write)?;
    }
    let outcome = serde_json::to_string(&result).map_err(|_| LedgerError::Write)?;
    query!(&mut tx.0, |db| {
        sqlx::query(
            "INSERT INTO azami_continuation_uses (node_id, prompt_id, intent, outcome)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(&destination.node_id)
        .bind(use_event.prompt)
        .bind(use_event.recorded_intent()?)
        .bind(outcome)
        .execute(db)
        .await
        .map(|result| result.rows_affected())
    })
    .map_err(|_| LedgerError::Write)?;
    Ok(result)
}

fn digest(value: &impl Serialize) -> Result<String, LedgerError> {
    let encoded = serde_json::to_vec(value).map_err(|_| LedgerError::InvalidCommand)?;
    Ok(hex::encode(Sha256::digest(encoded)))
}
