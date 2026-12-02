const Database = require('better-sqlite3');
const path = require('path');

const dbPath = path.join(__dirname, 'backend', 'abrial.db');
const db = new Database(dbPath);
db.pragma('foreign_keys = ON');

console.log('📊 Initializing Phase 4 Database Schema...\n');

// 1. COMMENTS TABLE (for collaboration)
db.exec(`
  CREATE TABLE IF NOT EXISTS comments (
    id TEXT PRIMARY KEY,
    fact_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    text TEXT NOT NULL,
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY(fact_id) REFERENCES facts(id) ON DELETE CASCADE
  )
`);
console.log('✅ Created comments table');

// 2. EDIT SUGGESTIONS TABLE (proposed edits)
db.exec(`
  CREATE TABLE IF NOT EXISTS edit_suggestions (
    id TEXT PRIMARY KEY,
    fact_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    suggested_changes TEXT NOT NULL,
    rationale TEXT,
    status TEXT DEFAULT 'pending',
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    reviewed_at DATETIME,
    reviewed_by TEXT,
    FOREIGN KEY(fact_id) REFERENCES facts(id) ON DELETE CASCADE
  )
`);
console.log('✅ Created edit_suggestions table');

// 3. EDIT HISTORY TABLE (versioning)
db.exec(`
  CREATE TABLE IF NOT EXISTS edit_history (
    id TEXT PRIMARY KEY,
    fact_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    old_value TEXT,
    new_value TEXT,
    change_type TEXT,
    timestamp DATETIME DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY(fact_id) REFERENCES facts(id) ON DELETE CASCADE
  )
`);
console.log('✅ Created edit_history table');

// 4. SEARCH HISTORY TABLE
db.exec(`
  CREATE TABLE IF NOT EXISTS search_history (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    query TEXT NOT NULL,
    filters TEXT,
    result_count INTEGER,
    timestamp DATETIME DEFAULT CURRENT_TIMESTAMP
  )
`);
console.log('✅ Created search_history table');

// 5. IMPORT/EXPORT JOBS TABLE
db.exec(`
  CREATE TABLE IF NOT EXISTS import_export_jobs (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    status TEXT DEFAULT 'pending',
    file_format TEXT,
    file_path TEXT,
    record_count INTEGER,
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
    completed_at DATETIME,
    error_message TEXT
  )
`);
console.log('✅ Created import_export_jobs table');

// 6. ANALYTICS TABLE (pre-computed stats)
db.exec(`
  CREATE TABLE IF NOT EXISTS analytics_snapshots (
    id TEXT PRIMARY KEY,
    metric_name TEXT NOT NULL,
    metric_value TEXT,
    timestamp DATETIME DEFAULT CURRENT_TIMESTAMP
  )
`);
console.log('✅ Created analytics_snapshots table');

// 7. RELATIONSHIP TYPES TABLE (for versioning)
db.exec(`
  CREATE TABLE IF NOT EXISTS relationship_types (
    id TEXT PRIMARY KEY,
    name TEXT UNIQUE NOT NULL,
    description TEXT,
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP
  )
`);
console.log('✅ Created relationship_types table');

// Insert default relationship types
const relationshipTypes = [
  { id: 'rel-1', name: 'depends_on', description: 'This fact depends on another fact' },
  { id: 'rel-2', name: 'related_to', description: 'This fact is related to another fact' },
  { id: 'rel-3', name: 'contradicts', description: 'This fact contradicts another fact' },
  { id: 'rel-4', name: 'implies', description: 'This fact implies another fact' },
  { id: 'rel-5', name: 'supports', description: 'This fact supports another fact' },
  { id: 'rel-6', name: 'refutes', description: 'This fact refutes another fact' }
];

const insertRelType = db.prepare(`
  INSERT OR IGNORE INTO relationship_types (id, name, description) VALUES (?, ?, ?)
`);

relationshipTypes.forEach(rt => {
  insertRelType.run(rt.id, rt.name, rt.description);
});
console.log('✅ Inserted relationship types');

console.log('\n🎉 Phase 4 Database Schema Initialized Successfully!\n');

db.close();
