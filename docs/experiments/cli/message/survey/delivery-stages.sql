-- Output stage durations for synthetic Messages only. Keep route and body private.
WITH sampled AS (
  SELECT substring(convert_from(b.body, 'UTF8')
         FROM '^Synthetic delivery latency Message ([0-9]+)[.]$')::integer AS sample,
         m.accepted_ms, d.outcome_ms, d.started_ms
  FROM azami_messages m
  JOIN azami_message_bodies b ON b.sequence = m.sequence
  JOIN azami_direct_deliveries d ON d.message_sequence = m.sequence AND d.kind = 'message'
)
SELECT sample, outcome_ms - accepted_ms, started_ms - accepted_ms,
       started_ms - outcome_ms
FROM sampled WHERE sample IS NOT NULL ORDER BY sample;
