const Database = require('better-sqlite3');
const path = require('path');

const dbPath = path.join(__dirname, 'backend', 'abrial.db');
const db = new Database(dbPath);

// Get all tables
const tables = db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all();
console.log('\n📊 DATABASE TABLES:');
tables.forEach(t => {
  const schema = db.prepare(`PRAGMA table_info(${t.name})`).all();
  console.log(`\n  ${t.name}:`);
  schema.forEach(col => console.log(`    - ${col.name} (${col.type})`));
});

db.close();
