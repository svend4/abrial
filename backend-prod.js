/**
 * Abrial Semantic Knowledge Engine - Production Backend
 * Node.js API Server with better-sqlite3
 * Port: 8000
 */

const http = require('http');
const url = require('url');
const path = require('path');
const Database = require('better-sqlite3');
const { v4: uuidv4 } = require('uuid');

// SQLite Database
const dbPath = path.join(__dirname, 'backend', 'abrial.db');
let db;
try {
  db = new Database(dbPath);
  db.pragma('foreign_keys = ON');
  console.log(`✅ Connected to database: ${dbPath}`);
} catch (err) {
  console.error('❌ Database error:', err.message);
  process.exit(1);
}

const PORT = 8000;

// Response helper
function sendJSON(res, status, data) {
  res.writeHead(status, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify(data));
}

// CORS headers
function setCORS(res) {
  res.setHeader('Access-Control-Allow-Origin', '*');
  res.setHeader('Access-Control-Allow-Methods', 'GET, POST, PUT, DELETE, OPTIONS');
  res.setHeader('Access-Control-Allow-Headers', 'Content-Type');
}

// API Routes Handler
function handleRequest(method, pathname, params, body, res) {
  try {
    // Health check
    if (method === 'GET' && pathname === '/api/v1/health') {
      const result = db.prepare('SELECT COUNT(*) as cnt FROM facts').get();
      return sendJSON(res, 200, {
        status: 'healthy',
        version: '0.3.0',
        timestamp: new Date().toISOString(),
        backend: 'Node.js + better-sqlite3',
        facts_in_db: result?.cnt || 0,
      });
    }

    // GET /api/v1/facts - List all facts
    if (method === 'GET' && pathname === '/api/v1/facts') {
      const facts = db.prepare(`
        SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
        FROM facts
        ORDER BY created_at DESC
      `).all();

      const formatted = facts.map(f => ({
        ...f,
        value: JSON.parse(f.value),
      }));

      return sendJSON(res, 200, {
        facts: formatted,
        count: formatted.length,
      });
    }

    // POST /api/v1/facts - Create fact
    if (method === 'POST' && pathname === '/api/v1/facts') {
      const data = JSON.parse(body);
      const id = uuidv4();
      const now = new Date().toISOString();
      const value = typeof data.value === 'string' ? data.value : JSON.stringify(data.value);

      db.prepare(`
        INSERT INTO facts (id, kb_id, entity_id, property, value, confidence, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
      `).run(id, data.kb_id, data.entity_id, data.property, value, data.confidence || 0.5, now, now);

      const fact = {
        id,
        kb_id: data.kb_id,
        entity_id: data.entity_id,
        property: data.property,
        value: JSON.parse(value),
        confidence: data.confidence || 0.5,
        created_at: now,
        updated_at: now,
      };

      return sendJSON(res, 201, { data: fact, message: 'Fact created' });
    }

    // GET /api/v1/facts/:id - Get single fact
    if (method === 'GET' && params.factId) {
      const fact = db.prepare(`
        SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
        FROM facts WHERE id = ?
      `).get(params.factId);

      if (!fact) return sendJSON(res, 404, { error: 'Fact not found' });

      fact.value = JSON.parse(fact.value);
      return sendJSON(res, 200, fact);
    }

    // PUT /api/v1/facts/:id - Update fact
    if (method === 'PUT' && params.factId) {
      const data = JSON.parse(body);
      const now = new Date().toISOString();

      const fact = db.prepare(`
        SELECT id, value, confidence FROM facts WHERE id = ?
      `).get(params.factId);

      if (!fact) return sendJSON(res, 404, { error: 'Fact not found' });

      const newValue = data.value ? JSON.stringify(data.value) : fact.value;
      const newConf = data.confidence !== undefined ? data.confidence : fact.confidence;

      db.prepare(`
        UPDATE facts
        SET value = ?, confidence = ?, updated_at = ?
        WHERE id = ?
      `).run(newValue, newConf, now, params.factId);

      const updated = db.prepare(`
        SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
        FROM facts WHERE id = ?
      `).get(params.factId);

      updated.value = JSON.parse(updated.value);
      return sendJSON(res, 200, updated);
    }

    // DELETE /api/v1/facts/:id - Delete fact
    if (method === 'DELETE' && params.factId) {
      const result = db.prepare('DELETE FROM facts WHERE id = ?').run(params.factId);

      if (result.changes === 0) {
        return sendJSON(res, 404, { error: 'Fact not found' });
      }

      return sendJSON(res, 200, { message: 'Fact deleted', id: params.factId });
    }

    // GET /api/v1/kb - List knowledge bases
    if (method === 'GET' && pathname === '/api/v1/kb') {
      const kbs = db.prepare(`
        SELECT id, name, description, created_at, updated_at
        FROM knowledge_bases
        ORDER BY created_at DESC
      `).all();

      return sendJSON(res, 200, {
        knowledge_bases: kbs,
        count: kbs.length,
      });
    }

    // POST /api/v1/kb - Create knowledge base
    if (method === 'POST' && pathname === '/api/v1/kb') {
      const data = JSON.parse(body);
      const id = uuidv4();
      const now = new Date().toISOString();

      db.prepare(`
        INSERT INTO knowledge_bases (id, name, description, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?)
      `).run(id, data.name, data.description || null, now, now);

      return sendJSON(res, 201, {
        data: { id, name: data.name, description: data.description, created_at: now, updated_at: now },
        message: 'KB created',
      });
    }

    // GET /api/v1/kb/:id - Get KB with facts
    if (method === 'GET' && params.kbId) {
      const kb = db.prepare(`
        SELECT id, name, description, created_at, updated_at
        FROM knowledge_bases WHERE id = ?
      `).get(params.kbId);

      if (!kb) return sendJSON(res, 404, { error: 'KB not found' });

      const facts = db.prepare(`
        SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
        FROM facts WHERE kb_id = ?
      `).all(params.kbId);

      const formatted = facts.map(f => ({
        ...f,
        value: JSON.parse(f.value),
      }));

      return sendJSON(res, 200, {
        ...kb,
        facts: formatted,
        factsCount: formatted.length,
      });
    }

    // GET /api/v1/facts/:id/provenance - Get provenance chain
    if (method === 'GET' && params.factId && pathname.includes('/provenance')) {
      const prov = db.prepare(`
        SELECT id, fact_id, level, explanation, source, timestamp
        FROM provenance_chains WHERE fact_id = ?
        ORDER BY level ASC
      `).all(params.factId);

      return sendJSON(res, 200, {
        fact_id: params.factId,
        provenance_chain: prov,
        levels: prov.length,
      });
    }

    // 404
    sendJSON(res, 404, { error: 'Route not found', path: pathname });
  } catch (error) {
    console.error('Request error:', error);
    sendJSON(res, 500, { error: 'Internal error', message: error.message });
  }
}

// Parse URL and extract parameters
function parseRoute(pathname) {
  const parts = pathname.split('/').filter(Boolean);

  if (parts.length >= 3 && parts[0] === 'api' && parts[1] === 'v1') {
    const params = {};

    // /api/v1/facts/:id
    if (parts[2] === 'facts' && parts[3]) {
      params.factId = parts[3];
    }

    // /api/v1/kb/:id
    if (parts[2] === 'kb' && parts[3]) {
      params.kbId = parts[3];
    }

    return params;
  }

  return {};
}

// HTTP Server
const server = http.createServer((req, res) => {
  setCORS(res);

  // Handle CORS preflight
  if (req.method === 'OPTIONS') {
    res.writeHead(200);
    res.end();
    return;
  }

  const parsedUrl = url.parse(req.url, true);
  const pathname = parsedUrl.pathname;
  const method = req.method;
  const params = parseRoute(pathname);

  let body = '';
  req.on('data', chunk => {
    body += chunk.toString();
  });

  req.on('end', () => {
    handleRequest(method, pathname, params, body, res);
  });
});

server.listen(PORT, '0.0.0.0', () => {
  console.log('\n╔════════════════════════════════════════════════════════════╗');
  console.log('║   🚀 Abrial API Server - Production Edition 🚀           ║');
  console.log('╚════════════════════════════════════════════════════════════╝\n');
  console.log(`📡 Server: http://0.0.0.0:${PORT}`);
  console.log(`📊 Database: SQLite (better-sqlite3)`);
  console.log(`📁 Data: ${dbPath}\n`);
  console.log('📚 Endpoints:');
  console.log('   GET    /api/v1/health');
  console.log('   GET    /api/v1/facts');
  console.log('   POST   /api/v1/facts');
  console.log('   GET    /api/v1/facts/:id');
  console.log('   PUT    /api/v1/facts/:id');
  console.log('   DELETE /api/v1/facts/:id');
  console.log('   GET    /api/v1/facts/:id/provenance');
  console.log('   GET    /api/v1/kb');
  console.log('   POST   /api/v1/kb');
  console.log('   GET    /api/v1/kb/:id\n');
  console.log('✅ Ready for requests!\n');
});

process.on('SIGINT', () => {
  console.log('\n⏹️  Shutting down...');
  db.close();
  process.exit(0);
});
