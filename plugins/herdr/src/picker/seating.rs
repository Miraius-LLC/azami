//! Confirmation sequence for the bundled Picker and its scoped seating operations.

/// The step at which the reviewed addition stopped.
pub enum ConfirmationError<E, C> {
    /// The previous submission could not be reconciled.
    Lookup(E),
    /// The reviewed targets no longer pass the supplied check.
    Targets(C),
    /// The reviewed plan could not be submitted.
    Apply(E),
}

/// Resolve a previous submission before looking at the current targets.
///
/// The executable owns the reviewed plan and supplies operations bound to its
/// original authority and Command ID.
///
/// # Errors
/// Returns the error from the first unsuccessful operation.
pub async fn confirm<E, C, T>(
    attempted: bool,
    recorded: impl AsyncFnOnce() -> Result<bool, E>,
    recheck: impl AsyncFnOnce() -> Result<(), C>,
    apply: impl AsyncFnOnce() -> Result<Option<T>, E>,
) -> Result<Option<T>, ConfirmationError<E, C>> {
    if attempted && recorded().await.map_err(ConfirmationError::Lookup)? {
        return Ok(None);
    }
    recheck().await.map_err(ConfirmationError::Targets)?;
    apply().await.map_err(ConfirmationError::Apply)
}
