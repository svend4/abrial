-- Compare the original schema with a reference built from the embedded migration.
-- Unrelated tables are outside the comparison; all baseline objects must match.
WITH baseline AS (
    SELECT c.oid, c.relname, c.relkind
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1 AND c.relname IN ('facts','knowledge_bases','relationships',
        'provenance_chains','crdt_state','audit_logs','permissions')
), signature(item) AS (
    SELECT concat('table ', relname, ' ', relkind) FROM baseline
    UNION ALL
    SELECT concat('column ', b.relname, '.', a.attname, ' ', format_type(a.atttypid, a.atttypmod),
                  ' ', a.attnotnull, ' ', coalesce(pg_get_expr(d.adbin, d.adrelid), ''))
        FROM baseline b JOIN pg_attribute a ON a.attrelid = b.oid
        LEFT JOIN pg_attrdef d ON d.adrelid = b.oid AND d.adnum = a.attnum
        WHERE a.attnum > 0 AND NOT a.attisdropped
    UNION ALL
    SELECT concat('constraint ', b.relname, '.', c.conname, ' ', pg_get_constraintdef(c.oid))
        FROM baseline b JOIN pg_constraint c ON c.conrelid = b.oid
    UNION ALL
    SELECT concat('index ', b.relname, '.', c.relname, ' ',
           replace(pg_get_indexdef(i.indexrelid), format('%I.', $1::text), ''))
        FROM baseline b JOIN pg_index i ON i.indrelid = b.oid
        JOIN pg_class c ON c.oid = i.indexrelid WHERE i.indisvalid
    UNION ALL
    SELECT concat('trigger ', b.relname, '.', t.tgname, ' ', t.tgenabled, ' ',
           replace(pg_get_triggerdef(t.oid), format('%I.', $1::text), ''))
        FROM baseline b JOIN pg_trigger t ON t.tgrelid = b.oid WHERE NOT t.tgisinternal
    UNION ALL
    SELECT concat('function ', p.proname, ' ', p.prosrc)
        FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = $1 AND p.proname = 'update_updated_at_column' AND p.pronargs = 0
)
SELECT item FROM signature ORDER BY item
