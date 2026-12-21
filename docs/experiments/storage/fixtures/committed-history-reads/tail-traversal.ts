// Apply to a disposable source copy of the matching revision before building.
import { readFileSync, writeFileSync } from "node:fs";

const variant = process.argv[2];
if (variant !== "contiguous" && variant !== "chunked") {
  throw new Error("Select contiguous or chunked history");
}
const chunked = variant === "chunked";
const cache = "packages/storage/src/ledger/writer_history.rs";

if (chunked) {
  const original = readFileSync(cache, "utf8");
  const pipe = `        self.slices()
            .filter(move |rows| rows.last().is_some_and(|row| row.sequence > sequence))
            .flat_map(move |rows| &rows[rows.partition_point(|row| row.sequence <= sequence)..])`;
  const probed = `        self.slices()
            .filter(move |rows| {
                let _ = AFTER_PROBE.try_with(|probe| {
                    let (examined, nonempty, searched) = probe.get();
                    probe.set((examined + 1, nonempty + usize::from(!rows.is_empty()), searched));
                });
                rows.last().is_some_and(|row| row.sequence > sequence)
            })
            .flat_map(move |rows| {
                let _ = AFTER_PROBE.try_with(|probe| {
                    let (examined, nonempty, searched) = probe.get();
                    probe.set((examined, nonempty, searched + 1));
                });
                &rows[rows.partition_point(|row| row.sequence <= sequence)..]
            })`;
  if (original.split(pipe).length !== 2) throw new Error("Expected one HistoryEvents::after");
  writeFileSync(cache, original.replace(pipe, probed) + `
#[cfg(test)]
tokio::task_local! {
    static AFTER_PROBE: std::cell::Cell<(usize, usize, usize)>;
}

#[cfg(test)]
impl HistoryEvents<'_> {
    pub(in crate::ledger) fn tail_probe(self, sequence: i64) -> (usize, usize, (usize, usize, usize), usize) {
        AFTER_PROBE.sync_scope(std::cell::Cell::new((0, 0, 0)), || {
            let count = self.after(sequence).count();
            (self.chunks.len(), self.tail.len(), AFTER_PROBE.with(std::cell::Cell::get), count)
        })
    }
}
`);
}

const probe = chunked ? `rows.tail_probe(cursor)` : `{
                    // The contiguous implementation in run_reads.rs partitions both slices.
                    let [prefix, suffix] = rows;
                    let count = rows.into_iter()
                        .flat_map(|rows| &rows[rows.partition_point(|row| row.sequence <= cursor)..])
                        .count();
                    (1, suffix.len(), (2, usize::from(!prefix.is_empty()) + usize::from(!suffix.is_empty()), 2), count)
                }`;
const file = "packages/storage/src/ledger/messages/tests/writer_trial.rs";
const source = readFileSync(file, "utf8").trimEnd();
if (source.lastIndexOf("async fn shared_history_overlap(") < 0 || !source.endsWith("}")) {
  throw new Error("Expected the overlap trial as the last function");
}
writeFileSync(file, source.slice(0, -1) + `
    let mut cursor = events[events.len() - 2].sequence;
    let mut extra = 0;
    for milestone in [0, 32, 1_024, 4_096] {
        for ordinal in extra..milestone {
            let id = format!("tail-progress-{ordinal}");
            let result = storage.append_prepared_member_report(
                &report(&id), "Tail traversal fixture", admission(&member, &team),
            ).await.unwrap();
            assert_eq!(result.sequences.len(), 1);
            cursor = result.sequences[0] - 1;
        }
        extra = milestone;
        for phase in ["suffix", "warm"] {
            if phase == "warm" {
                let mut writer = storage.begin_ledger_write().await.unwrap();
                writer.0.current_writer_history(&team).await.unwrap();
                writer.finish(Ok(())).await.unwrap();
            }
            let (sample, statements, decoded) = counted_rows(storage.with_member_wait_history(
                &team,
                scope,
                |_, rows| ${probe},
            )).await;
            let (chunks, suffix, (examined, nonempty, searched), returned) = sample.unwrap();
            assert_eq!(returned, 1);
            assert_eq!(statements, 1);
            assert_eq!(decoded, usize::from(phase == "suffix"));
            println!(
                "tail_chunks extra={extra} phase={phase} total={} cached_chunks={chunks} suffix_events={suffix} examined_slices={examined} examined_nonempty={nonempty} partition_searches={searched} returned={returned} history_sql={statements} decoded={decoded}",
                total + 2 + extra,
            );
        }
    }
}
`);
