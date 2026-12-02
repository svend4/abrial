-- New bases grant their creator an explicit permission. Existing grants are retained.
-- An existing private base without grants stays accessible only through a DBA grant.
CREATE FUNCTION abrial_can_write(base_id uuid, principal text) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT 1 FROM permissions
                   WHERE kb_id = base_id AND user_id = principal
                     AND permission_level IN ('write', 'admin'))
$$;

CREATE FUNCTION abrial_can_read(base_id uuid, principal text) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT 1 FROM knowledge_bases WHERE id = base_id AND is_public)
        OR EXISTS (SELECT 1 FROM permissions
                   WHERE kb_id = base_id AND user_id = principal
                     AND permission_level IN ('read', 'write', 'admin'))
$$;

-- Retain historical NUMERIC precision; explicit FLOAT8 projections are used by Rust.
ALTER TABLE provenance_chains ADD COLUMN kb_id uuid;
UPDATE provenance_chains h SET kb_id = f.kb_id FROM facts f WHERE f.id = h.fact_id;
ALTER TABLE provenance_chains ALTER COLUMN kb_id SET NOT NULL;
ALTER TABLE provenance_chains DROP CONSTRAINT provenance_chains_fact_id_fkey;
ALTER TABLE provenance_chains ALTER COLUMN source TYPE text;
ALTER TABLE provenance_chains ADD COLUMN event_order bigint;
CREATE SEQUENCE abrial_history_order OWNED BY provenance_chains.event_order;
-- Existing entries may have been inserted out of chronological order.
WITH ordered AS (
    SELECT id, row_number() OVER (ORDER BY created_at, id) AS position FROM provenance_chains
)
UPDATE provenance_chains h SET event_order = o.position FROM ordered o WHERE h.id = o.id;
SELECT setval('abrial_history_order', COALESCE(max(event_order), 1), count(*) > 0) FROM provenance_chains;
ALTER TABLE provenance_chains ALTER COLUMN event_order SET DEFAULT nextval('abrial_history_order');
ALTER TABLE provenance_chains ALTER COLUMN event_order SET NOT NULL;
ALTER TABLE provenance_chains ADD COLUMN action text NOT NULL DEFAULT 'legacy';
CREATE INDEX idx_history_fact_order ON provenance_chains(fact_id, event_order DESC);
CREATE INDEX idx_facts_kb_page ON facts(kb_id, created_at DESC, id DESC);

CREATE FUNCTION abrial_record_fact_event(
    operation text, before_row jsonb, after_row jsonb, principal text
) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    snapshot jsonb := COALESCE(after_row, before_row);
    fact_key uuid := (snapshot->>'id')::uuid;
    base_key uuid := (snapshot->>'kb_id')::uuid;
    event_time timestamptz := clock_timestamp();
    prior_hash text;
    event_hash text;
BEGIN
    SELECT hash INTO prior_hash FROM provenance_chains
    WHERE fact_id = fact_key ORDER BY event_order DESC LIMIT 1;
    event_hash := encode(digest(convert_to(jsonb_build_array(
        prior_hash, operation, principal, event_time, before_row, after_row
    )::text, 'UTF8'), 'sha256'), 'hex');

    INSERT INTO audit_logs(table_name, record_id, action, old_values, new_values, performed_by, created_at)
    VALUES ('facts', fact_key, operation, before_row, after_row, principal, event_time);
    INSERT INTO provenance_chains(kb_id, fact_id, level, action, source, confidence, hash,
                                  previous_hash, created_at, created_by)
    VALUES (base_key, fact_key, 5, operation, snapshot->>'provenance',
            (snapshot->>'confidence')::numeric, event_hash, prior_hash, event_time, principal);
END;
$$;

-- Record the state observed at upgrade without attributing earlier changes to a user.
SELECT abrial_record_fact_event('import', NULL, to_jsonb(f), NULL) FROM facts f;

CREATE FUNCTION abrial_log_fact() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    actor text := NULLIF(current_setting('abrial.actor', true), '');
BEGIN
    IF TG_OP = 'INSERT' THEN
        PERFORM abrial_record_fact_event('create', NULL, to_jsonb(NEW), actor);
    ELSIF TG_OP = 'UPDATE' THEN
        PERFORM abrial_record_fact_event('update', to_jsonb(OLD), to_jsonb(NEW), actor);
    ELSE
        PERFORM abrial_record_fact_event('delete', to_jsonb(OLD), NULL, actor);
    END IF;
    RETURN NULL;
END;
$$;
CREATE TRIGGER abrial_fact_audit AFTER INSERT OR UPDATE OR DELETE ON facts
    FOR EACH ROW EXECUTE FUNCTION abrial_log_fact();

CREATE FUNCTION abrial_log_new_base() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO audit_logs(table_name, record_id, action, new_values, performed_by)
    VALUES ('knowledge_bases', NEW.id, 'create', to_jsonb(NEW),
            NULLIF(current_setting('abrial.actor', true), ''));
    RETURN NULL;
END;
$$;
CREATE TRIGGER abrial_base_audit AFTER INSERT ON knowledge_bases
    FOR EACH ROW EXECUTE FUNCTION abrial_log_new_base();

CREATE FUNCTION abrial_retain_history() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'This history is append-only' USING ERRCODE = '55000';
END;
$$;
CREATE TRIGGER abrial_retain_provenance BEFORE UPDATE OR DELETE OR TRUNCATE ON provenance_chains
    FOR EACH STATEMENT EXECUTE FUNCTION abrial_retain_history();
CREATE TRIGGER abrial_retain_audit BEFORE UPDATE OR DELETE OR TRUNCATE ON audit_logs
    FOR EACH STATEMENT EXECUTE FUNCTION abrial_retain_history();
