\set ON_ERROR_STOP on
BEGIN;
CREATE TABLE azami_messages (
    sequence BIGINT PRIMARY KEY NOT NULL,
    command_id TEXT UNIQUE NOT NULL,
    source_team TEXT NOT NULL,
    source_member TEXT NOT NULL,
    recipient_team TEXT NOT NULL,
    recipient_member TEXT NOT NULL,
    accepted_ms BIGINT NOT NULL,
    expires_ms BIGINT NOT NULL,
    body_swept INTEGER NOT NULL DEFAULT 0 CHECK (body_swept IN (0, 1)),
    schema_version BIGINT NOT NULL CHECK (schema_version = 1),
    intent TEXT NOT NULL,
    announcement INTEGER NOT NULL DEFAULT 0,
    source_operator TEXT
);
CREATE TABLE azami_message_bodies (
    sequence BIGINT PRIMARY KEY NOT NULL,
    body BYTEA NOT NULL
);

INSERT INTO azami_messages
(sequence, command_id, source_team, source_member, recipient_team, recipient_member,
 accepted_ms, expires_ms, schema_version, intent)
SELECT i, 'message-write-' || CASE WHEN i = 1 THEN 'aabbccdd' WHEN i IN (2, 3) THEN '11223344'
 ELSE lpad(to_hex(i), 8, '0') END || lpad(to_hex(i), 56, '0'),
 'fixture-from', 'sender', 'fixture-to', 'recipient', 0, CASE WHEN i IN (1, 2) THEN 50 ELSE 200 END, 1, 'fixture'
FROM generate_series(1, 30003) AS row(i);
INSERT INTO azami_message_bodies VALUES (1, convert_to('fixture', 'UTF8'));
ANALYZE azami_messages;
ANALYZE azami_message_bodies;

PREPARE full_read(bigint,text,text,text) AS SELECT m.sequence, m.command_id, m.source_team, m.source_member, m.source_operator,
    m.recipient_team, m.recipient_member, m.accepted_ms, m.expires_ms, b.body
    FROM azami_messages m LEFT JOIN azami_message_bodies b
      ON b.sequence = m.sequence AND m.expires_ms > $1 WHERE m.command_id = $2 AND
    ((m.recipient_team = $3 AND m.recipient_member = $4)
    OR (m.source_team = $3 AND m.source_member = $4));
PREPARE short_read(bigint,text,text,text,text) AS WITH matches AS (SELECT command_id FROM azami_messages WHERE command_id >= $2 AND command_id < $3
         AND length(command_id) = 78 AND substring(command_id from 15) !~ '[^0-9a-f]' ORDER BY command_id LIMIT 2)
          SELECT m.sequence, m.command_id, m.source_team, m.source_member, m.source_operator,
    m.recipient_team, m.recipient_member, m.accepted_ms, m.expires_ms, b.body
    FROM azami_messages m LEFT JOIN azami_message_bodies b
      ON b.sequence = m.sequence AND m.expires_ms > $1 WHERE m.command_id = (SELECT MIN(command_id) FROM matches HAVING COUNT(*) = 1)
            AND ((m.recipient_team = $4 AND m.recipient_member = $5)
              OR (m.source_team = $4 AND m.source_member = $5));
\echo full
EXPLAIN (ANALYZE, TIMING OFF, SUMMARY OFF, COSTS OFF) EXECUTE full_read(100, 'message-write-aabbccdd00000000000000000000000000000000000000000000000000000001', 'fixture-to', 'recipient');
\pset null NULL
EXECUTE full_read(100, 'message-write-aabbccdd00000000000000000000000000000000000000000000000000000001', 'fixture-to', 'recipient');
\echo short
EXPLAIN (ANALYZE, TIMING OFF, SUMMARY OFF, COSTS OFF) EXECUTE short_read(100, 'message-write-aabbccdd', 'message-write-aabbccddg', 'fixture-to', 'recipient');
\pset null NULL
EXECUTE short_read(100, 'message-write-aabbccdd', 'message-write-aabbccddg', 'fixture-to', 'recipient');
\echo ambiguous
EXPLAIN (ANALYZE, TIMING OFF, SUMMARY OFF, COSTS OFF) EXECUTE short_read(100, 'message-write-11223344', 'message-write-11223344g', 'fixture-to', 'recipient');
\pset null NULL
EXECUTE short_read(100, 'message-write-11223344', 'message-write-11223344g', 'fixture-to', 'recipient');
SELECT current_setting('server_version') AS server_version,
       datcollate AS collation, current_setting('plan_cache_mode') AS plan_cache
FROM pg_database WHERE datname = current_database();
CREATE FUNCTION pg_temp.probe(full_id boolean) RETURNS double precision
LANGUAGE plpgsql AS $$
DECLARE plan json;
BEGIN
    IF full_id THEN
        EXECUTE $plan$EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) EXECUTE full_read(100, 'message-write-aabbccdd00000000000000000000000000000000000000000000000000000001', 'fixture-to', 'recipient')$plan$ INTO plan;
    ELSE
        EXECUTE $plan$EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) EXECUTE short_read(100, 'message-write-aabbccdd', 'message-write-aabbccddg', 'fixture-to', 'recipient')$plan$ INTO plan;
    END IF;
    RETURN (plan->0->>'Execution Time')::double precision;
END
$$;
COPY (SELECT pg_temp.probe(true), pg_temp.probe(false) FROM generate_series(1, 5)) TO STDOUT WITH CSV HEADER;
CREATE TEMP TABLE timings (phase text, pair integer, side text, ms double precision);
DO $$
BEGIN
    FOR i IN 1..20 LOOP
        INSERT INTO timings VALUES ('aa', i, 'left', pg_temp.probe(true)),
                                  ('aa', i, 'right', pg_temp.probe(true));
    END LOOP;
    FOR i IN 1..30 LOOP
        IF i % 2 = 1 THEN
            INSERT INTO timings VALUES ('ab', i, 'full', pg_temp.probe(true)),
                                      ('ab', i, 'short', pg_temp.probe(false));
        ELSE
            INSERT INTO timings VALUES ('ab', i, 'short', pg_temp.probe(false)),
                                      ('ab', i, 'full', pg_temp.probe(true));
        END IF;
    END LOOP;
END
$$;
COPY timings TO STDOUT WITH CSV HEADER;
\echo warm_full
EXPLAIN (ANALYZE, TIMING OFF, SUMMARY OFF, COSTS OFF) EXECUTE full_read(100, 'message-write-aabbccdd00000000000000000000000000000000000000000000000000000001', 'fixture-to', 'recipient');
\echo warm_short
EXPLAIN (ANALYZE, TIMING OFF, SUMMARY OFF, COSTS OFF) EXECUTE short_read(100, 'message-write-aabbccdd', 'message-write-aabbccddg', 'fixture-to', 'recipient');
\echo warm_ambiguous
EXPLAIN (ANALYZE, TIMING OFF, SUMMARY OFF, COSTS OFF) EXECUTE short_read(100, 'message-write-11223344', 'message-write-11223344g', 'fixture-to', 'recipient');
ROLLBACK;
