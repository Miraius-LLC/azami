//! Resolve short Task references against retained Task Event identities.
use super::*;

impl Storage {
    /// Check the reference and its recipient seat in a read-only snapshot.
    ///
    /// # Errors
    /// Returns a storage failure. The caller can still use full commands.
    pub async fn task_delivery_reference(
        &self,
        team: &RunId,
        task: &TaskId,
        member: &MemberId,
        destination: &SeatBinding,
    ) -> Result<Option<azami_formation::ShortReference>, LedgerError> {
        let Some(reference) = azami_formation::ShortReference::from_task_id(&task.0) else {
            return Ok(None);
        };
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let matches = member_entry::task_reference_candidates(&mut tx.0, reference).await?;
            if !matches!(matches.as_slice(), [(id, run)] if id == &task.0 && run == &team.0) {
                return Ok(None);
            }
            recipient_has_unique_team(&mut tx.0, destination, team, member)
                .await
                .map(|unique| unique.then_some(reference))
        }
        .await;
        tx.finish(result).await
    }
}
