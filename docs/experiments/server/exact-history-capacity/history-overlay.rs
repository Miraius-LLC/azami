// Included temporarily at the end of packages/storage/src/ledger/writer_history.rs.
impl WriterHistories {
    pub(super) fn memory_probe_slots(&self) -> (usize, usize, usize) {
        self.0
            .lock()
            .unwrap()
            .iter()
            .flat_map(|history| &history.chunks)
            .fold((0, 0, 0), |(events, slack, chunks), rows| {
                (
                    events + rows.len(),
                    slack + (rows.capacity() - rows.len()) * std::mem::size_of::<LedgerEvent>(),
                    chunks + 1,
                )
            })
    }
}
