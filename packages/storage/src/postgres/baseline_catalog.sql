-- The connection has already pinned the Ledger schema.
WITH ledger_relations AS (
    SELECT c.*
    FROM pg_catalog.pg_class c
    WHERE c.relnamespace = (SELECT oid FROM pg_catalog.pg_namespace WHERE nspname = current_schema())
      AND c.relname <> '_sqlx_migrations'
      AND NOT EXISTS (
          SELECT 1 FROM pg_catalog.pg_index i
          JOIN pg_catalog.pg_class owner ON owner.oid = i.indrelid
          WHERE i.indexrelid = c.oid AND owner.relname = '_sqlx_migrations'
            AND owner.relnamespace = c.relnamespace
      )
), entries AS (
    SELECT jsonb_build_array('relation', relname, relkind, relpersistence) AS entry
    FROM ledger_relations
    UNION ALL
    -- A dump and restore compacts physical attribute numbers after DROP COLUMN.
    -- Compare the order of retained columns instead.
    SELECT jsonb_build_array('column', c.relname,
        row_number() OVER (PARTITION BY c.oid ORDER BY a.attnum), a.attname,
        format_type(a.atttypid, a.atttypmod), a.attnotnull, a.attidentity, a.attgenerated,
        pg_get_expr(d.adbin, d.adrelid))
    FROM ledger_relations c
    JOIN pg_catalog.pg_attribute a ON a.attrelid = c.oid
    LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum
    WHERE c.relkind IN ('r', 'p') AND a.attnum > 0 AND NOT a.attisdropped
    UNION ALL
    SELECT jsonb_build_array('constraint', c.relname, k.conname,
        pg_get_constraintdef(k.oid), k.convalidated)
    FROM ledger_relations c
    JOIN pg_catalog.pg_constraint k ON k.conrelid = c.oid
    UNION ALL
    SELECT jsonb_build_array('index', c.relname, idx.relname, am.amname,
        i.indisunique, i.indisprimary, i.indisvalid, i.indisready, i.indnullsnotdistinct,
        i.indnkeyatts, pg_get_expr(i.indpred, i.indrelid),
        ARRAY(SELECT pg_get_indexdef(i.indexrelid, n, false)
              FROM generate_series(1, i.indnatts::integer) n))
    FROM ledger_relations c
    JOIN pg_catalog.pg_index i ON i.indrelid = c.oid
    JOIN ledger_relations idx ON idx.oid = i.indexrelid
    JOIN pg_catalog.pg_am am ON am.oid = idx.relam
    UNION ALL
    SELECT jsonb_build_array('sequence', c.relname, s.seqstart, s.seqincrement,
        s.seqmin, s.seqmax, s.seqcache, s.seqcycle,
        ARRAY(SELECT jsonb_build_array(owner.relname, d.refobjsubid)
              FROM pg_catalog.pg_depend d JOIN ledger_relations owner ON owner.oid = d.refobjid
              WHERE d.classid = 'pg_catalog.pg_class'::regclass AND d.objid = c.oid
                AND d.refclassid = 'pg_catalog.pg_class'::regclass AND d.deptype IN ('a', 'i')))
    FROM ledger_relations c
    JOIN pg_catalog.pg_sequence s ON s.seqrelid = c.oid
    UNION ALL
    SELECT jsonb_build_array('trigger', c.relname, t.tgname, t.tgenabled, t.tgtype,
        replace(pg_get_triggerdef(t.oid), format('%I.', current_schema()), ''), p.proname,
        p.pronamespace = c.relnamespace, p.prosrc, p.prosecdef, p.proconfig)
    FROM ledger_relations c
    JOIN pg_catalog.pg_trigger t ON t.tgrelid = c.oid AND NOT t.tgisinternal
    JOIN pg_catalog.pg_proc p ON p.oid = t.tgfoid
)
SELECT entry::text FROM entries ORDER BY entry::text COLLATE "C"
