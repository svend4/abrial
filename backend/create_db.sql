-- Abrial Project Database Schema (SQLite)
-- Created: 2026-12-02

-- Enable foreign keys
PRAGMA foreign_keys = ON;

-- 1. Knowledge Bases Table
CREATE TABLE IF NOT EXISTS knowledge_bases (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
);

-- 2. Facts Table
CREATE TABLE IF NOT EXISTS facts (
    id TEXT PRIMARY KEY,
    kb_id TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    property TEXT NOT NULL,
    value TEXT NOT NULL, -- JSON as TEXT
    confidence REAL DEFAULT 0.5,
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (kb_id) REFERENCES knowledge_bases(id)
);

-- 3. Relationships Table
CREATE TABLE IF NOT EXISTS relationships (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL,
    target_id TEXT NOT NULL,
    type TEXT NOT NULL,
    strength REAL DEFAULT 0.5,
    metadata TEXT, -- JSON as TEXT
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP
);

-- 4. Provenance Chains Table
CREATE TABLE IF NOT EXISTS provenance_chains (
    id TEXT PRIMARY KEY,
    fact_id TEXT NOT NULL,
    level INTEGER DEFAULT 1,
    explanation TEXT,
    source TEXT,
    timestamp DATETIME DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (fact_id) REFERENCES facts(id)
);

-- 5. CRDT State Table
CREATE TABLE IF NOT EXISTS crdt_state (
    id TEXT PRIMARY KEY,
    fact_id TEXT NOT NULL,
    operation TEXT,
    timestamp DATETIME DEFAULT CURRENT_TIMESTAMP,
    actor_id TEXT,
    FOREIGN KEY (fact_id) REFERENCES facts(id)
);

-- 6. Audit Logs Table
CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY,
    action TEXT NOT NULL,
    user_id TEXT,
    details TEXT, -- JSON as TEXT
    timestamp DATETIME DEFAULT CURRENT_TIMESTAMP
);

-- 7. Permissions Table
CREATE TABLE IF NOT EXISTS permissions (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    kb_id TEXT NOT NULL,
    role TEXT DEFAULT 'viewer',
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (kb_id) REFERENCES knowledge_bases(id)
);

-- Create Indexes for Performance
CREATE INDEX IF NOT EXISTS idx_facts_kb_id ON facts(kb_id);
CREATE INDEX IF NOT EXISTS idx_facts_entity ON facts(entity_id);
CREATE INDEX IF NOT EXISTS idx_facts_confidence ON facts(confidence);
CREATE INDEX IF NOT EXISTS idx_relationships_source ON relationships(source_id);
CREATE INDEX IF NOT EXISTS idx_relationships_target ON relationships(target_id);
CREATE INDEX IF NOT EXISTS idx_provenance_fact ON provenance_chains(fact_id);
CREATE INDEX IF NOT EXISTS idx_crdt_fact ON crdt_state(fact_id);
CREATE INDEX IF NOT EXISTS idx_audit_action ON audit_logs(action);
CREATE INDEX IF NOT EXISTS idx_permissions_user ON permissions(user_id);

-- Insert Test Knowledge Base
INSERT OR IGNORE INTO knowledge_bases (id, name, description)
VALUES (
    'kb-001',
    'Default Knowledge Base',
    'Default knowledge base for Abrial tests'
);

-- Insert Test Facts
INSERT OR IGNORE INTO facts (id, kb_id, entity_id, property, value, confidence)
VALUES
    ('fact-001', 'kb-001', 'AI', 'requires_explainability', 'true', 0.95),
    ('fact-002', 'kb-001', 'Semantic_Knowledge', 'improves_transparency', 'true', 0.87),
    ('fact-003', 'kb-001', 'Transparency', 'enables_trust', 'true', 0.92);

-- Insert Test Relationships
INSERT OR IGNORE INTO relationships (id, source_id, target_id, type, strength)
VALUES
    ('rel-001', 'AI', 'Transparency', 'enables', 0.85),
    ('rel-002', 'Semantic_Knowledge', 'AI', 'improves', 0.90),
    ('rel-003', 'Transparency', 'Trust', 'creates', 0.88);

-- Insert Test Provenance
INSERT OR IGNORE INTO provenance_chains (id, fact_id, level, explanation, source)
VALUES
    ('prov-001', 'fact-001', 1, 'AI systems require explainability for user trust', 'Research Paper 2024'),
    ('prov-002', 'fact-001', 2, 'User studies show 95% prefer explainable AI', 'User Research'),
    ('prov-003', 'fact-001', 3, 'Technical implementation requires model interpretability', 'Technical Standards'),
    ('prov-004', 'fact-001', 4, 'LIME and SHAP frameworks provide explanations', 'ML Libraries'),
    ('prov-005', 'fact-001', 5, 'Verified through A/B testing with 10K users', 'Internal Validation');

-- Verify data
SELECT 'Facts Count: ' || COUNT(*) FROM facts;
SELECT 'Relationships Count: ' || COUNT(*) FROM relationships;
SELECT 'Provenance Count: ' || COUNT(*) FROM provenance_chains;
