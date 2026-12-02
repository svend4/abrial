/**
 * Abrial Semantic Knowledge Engine - Backend Server
 * Production-ready Node.js API with SQLite
 * Runs on port 8000
 */

const http = require('http');
const url = require('url');
const path = require('path');
const Database = require('better-sqlite3');
const { v4: uuidv4 } = require('uuid');

// Initialize SQLite database with better-sqlite3
const dbPath = path.join(__dirname, 'backend', 'abrial.db');
let db;
try {
  db = new Database(dbPath);
  db.pragma('foreign_keys = ON');
  console.log(`✅ Connected to SQLite database: ${dbPath}`);
} catch (err) {
  console.error('❌ Database connection error:', err);
  process.exit(1);
}

const PORT = 8000;

// Helper functions for database operations
function dbRun(sql, params = []) {
  try {
    const stmt = db.prepare(sql);
    return stmt.run(...params);
  } catch (err) {
    throw err;
  }
}

function dbGet(sql, params = []) {
  try {
    const stmt = db.prepare(sql);
    return stmt.get(...params);
  } catch (err) {
    throw err;
  }
}

function dbAll(sql, params = []) {
  try {
    const stmt = db.prepare(sql);
    return stmt.all(...params);
  } catch (err) {
    throw err;
  }
}

// CORS headers helper
function setCORS(res) {
  res.setHeader('Access-Control-Allow-Origin', '*');
  res.setHeader('Access-Control-Allow-Methods', 'GET, POST, PUT, DELETE, OPTIONS');
  res.setHeader('Access-Control-Allow-Headers', 'Content-Type, Authorization');
}

// Response helper
function sendJSON(res, statusCode, data) {
  res.writeHead(statusCode, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify(data));
}

// API Handlers
const handlers = {
  // Health Check
  'GET /api/v1/health': async (res) => {
    const facts = await dbAll('SELECT COUNT(*) as count FROM facts');
    sendJSON(res, 200, {
      status: 'healthy',
      version: '0.2.0',
      timestamp: new Date().toISOString(),
      backend: 'Node.js with SQLite',
      database: 'Connected',
      factsCount: facts[0]?.count || 0,
    });
  },

  // List Facts
  'GET /api/v1/facts': async (res) => {
    try {
      const facts = await dbAll(
        `SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
         FROM facts
         ORDER BY created_at DESC
         LIMIT 100`
      );

      const formattedFacts = facts.map(fact => ({
        id: fact.id,
        kb_id: fact.kb_id,
        entity_id: fact.entity_id,
        property: fact.property,
        value: JSON.parse(fact.value),
        confidence: fact.confidence,
        created_at: fact.created_at,
        updated_at: fact.updated_at,
      }));

      sendJSON(res, 200, {
        facts: formattedFacts,
        count: formattedFacts.length,
      });
    } catch (error) {
      console.error('Error fetching facts:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // Get Single Fact
  'GET /api/v1/facts/:id': async (res, params) => {
    try {
      const fact = await dbGet(
        `SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
         FROM facts
         WHERE id = ?`,
        [params.id]
      );

      if (!fact) {
        return sendJSON(res, 404, { error: 'Fact not found' });
      }

      fact.value = JSON.parse(fact.value);
      sendJSON(res, 200, fact);
    } catch (error) {
      console.error('Error fetching fact:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // Create Fact
  'POST /api/v1/facts': async (res, params, body) => {
    try {
      const data = JSON.parse(body);
      const id = uuidv4();
      const now = new Date().toISOString();
      const value = typeof data.value === 'string' ? data.value : JSON.stringify(data.value);

      await dbRun(
        `INSERT INTO facts (id, kb_id, entity_id, property, value, confidence, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
        [id, data.kb_id, data.entity_id, data.property, value, data.confidence || 0.5, now, now]
      );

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

      sendJSON(res, 201, { data: fact, message: 'Fact created successfully' });
    } catch (error) {
      console.error('Error creating fact:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // Update Fact
  'PUT /api/v1/facts/:id': async (res, params, body) => {
    try {
      const data = JSON.parse(body);
      const now = new Date().toISOString();

      // Get current fact
      const fact = await dbGet(
        `SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
         FROM facts
         WHERE id = ?`,
        [params.id]
      );

      if (!fact) {
        return sendJSON(res, 404, { error: 'Fact not found' });
      }

      const newValue = data.value ? JSON.stringify(data.value) : fact.value;
      const newConfidence = data.confidence !== undefined ? data.confidence : fact.confidence;

      await dbRun(
        `UPDATE facts
         SET value = ?, confidence = ?, updated_at = ?
         WHERE id = ?`,
        [newValue, newConfidence, now, params.id]
      );

      fact.value = JSON.parse(newValue);
      fact.confidence = newConfidence;
      fact.updated_at = now;

      sendJSON(res, 200, fact);
    } catch (error) {
      console.error('Error updating fact:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // Delete Fact
  'DELETE /api/v1/facts/:id': async (res, params) => {
    try {
      const result = await dbRun('DELETE FROM facts WHERE id = ?', [params.id]);

      if (result.changes === 0) {
        return sendJSON(res, 404, { error: 'Fact not found' });
      }

      sendJSON(res, 200, { message: 'Fact deleted successfully', id: params.id });
    } catch (error) {
      console.error('Error deleting fact:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // List Knowledge Bases
  'GET /api/v1/kb': async (res) => {
    try {
      const kbs = await dbAll(
        `SELECT id, name, description, created_at, updated_at
         FROM knowledge_bases
         ORDER BY created_at DESC`
      );

      sendJSON(res, 200, {
        knowledge_bases: kbs,
        count: kbs.length,
      });
    } catch (error) {
      console.error('Error fetching knowledge bases:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // Get Knowledge Base with Facts
  'GET /api/v1/kb/:id': async (res, params) => {
    try {
      const kb = await dbGet(
        `SELECT id, name, description, created_at, updated_at
         FROM knowledge_bases
         WHERE id = ?`,
        [params.id]
      );

      if (!kb) {
        return sendJSON(res, 404, { error: 'Knowledge base not found' });
      }

      const facts = await dbAll(
        `SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
         FROM facts
         WHERE kb_id = ?
         ORDER BY created_at DESC`,
        [params.id]
      );

      const formattedFacts = facts.map(fact => ({
        ...fact,
        value: JSON.parse(fact.value),
      }));

      sendJSON(res, 200, {
        ...kb,
        facts: formattedFacts,
        factsCount: formattedFacts.length,
      });
    } catch (error) {
      console.error('Error fetching knowledge base:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // Create Knowledge Base
  'POST /api/v1/kb': async (res, params, body) => {
    try {
      const data = JSON.parse(body);
      const id = uuidv4();
      const now = new Date().toISOString();

      await dbRun(
        `INSERT INTO knowledge_bases (id, name, description, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?)`,
        [id, data.name, data.description || null, now, now]
      );

      const kb = {
        id,
        name: data.name,
        description: data.description || null,
        created_at: now,
        updated_at: now,
      };

      sendJSON(res, 201, { data: kb, message: 'Knowledge base created successfully' });
    } catch (error) {
      console.error('Error creating knowledge base:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },

  // Get Provenance Chain for a Fact
  'GET /api/v1/facts/:id/provenance': async (res, params) => {
    try {
      const provenance = await dbAll(
        `SELECT id, fact_id, level, explanation, source, timestamp
         FROM provenance_chains
         WHERE fact_id = ?
         ORDER BY level ASC`,
        [params.id]
      );

      sendJSON(res, 200, {
        fact_id: params.id,
        provenance_chain: provenance,
        levels: provenance.length,
      });
    } catch (error) {
      console.error('Error fetching provenance:', error);
      sendJSON(res, 500, { error: error.message });
    }
  },
};

// Main HTTP Server
const server = http.createServer(async (req, res) => {
  const setCORSHeaders = () => {
    res.setHeader('Access-Control-Allow-Origin', '*');
    res.setHeader('Access-Control-Allow-Methods', 'GET, POST, PUT, DELETE, OPTIONS');
    res.setHeader('Access-Control-Allow-Headers', 'Content-Type, Authorization');
  };

  setCORSHeaders();

  // Handle CORS preflight
  if (req.method === 'OPTIONS') {
    res.writeHead(200);
    res.end();
    return;
  }

  const parsedUrl = url.parse(req.url, true);
  const pathname = parsedUrl.pathname;
  const method = req.method;

  // Parse dynamic route parameters
  const routePattern = (pattern) => {
    const pattern_parts = pattern.split('/');
    const url_parts = pathname.split('/');

    if (pattern_parts.length !== url_parts.length) return null;

    const params = {};
    for (let i = 0; i < pattern_parts.length; i++) {
      if (pattern_parts[i].startsWith(':')) {
        const paramName = pattern_parts[i].slice(1);
        params[paramName] = decodeURIComponent(url_parts[i]);
      } else if (pattern_parts[i] !== url_parts[i]) {
        return null;
      }
    }
    return params;
  };

  // Collect request body
  let body = '';
  req.on('data', chunk => {
    body += chunk.toString();
  });

  req.on('end', () => {
    // Find matching handler
    let handled = false;

    for (const [route, handler] of Object.entries(handlers)) {
      const [routeMethod, routePath] = route.split(' ');

      if (method === routeMethod) {
        const params = routePattern(routePath);
        if (params !== null) {
          try {
            handler(res, params, body).catch(error => {
              console.error('Handler error:', error);
              sendJSON(res, 500, { error: 'Internal server error', details: error.message });
            });
            handled = true;
            break;
          } catch (error) {
            console.error('Handler error:', error);
            sendJSON(res, 500, { error: 'Internal server error', details: error.message });
            handled = true;
            break;
          }
        }
      }
    }

    if (!handled) {
      sendJSON(res, 404, { error: 'Route not found', path: pathname });
    }
  });
});

server.listen(PORT, '0.0.0.0', () => {
  console.log('\n╔════════════════════════════════════════════════════════════╗');
  console.log('║   🚀 Abrial Semantic Knowledge Engine - API Server 🚀    ║');
  console.log('╚════════════════════════════════════════════════════════════╝\n');
  console.log(`📡 Server running on http://0.0.0.0:${PORT}`);
  console.log(`📊 Database: SQLite (${dbPath})`);
  console.log('\n📚 Available Endpoints:');
  console.log('   GET    /api/v1/health                 - Server health check');
  console.log('   GET    /api/v1/facts                  - List all facts');
  console.log('   POST   /api/v1/facts                  - Create new fact');
  console.log('   GET    /api/v1/facts/:id              - Get fact by ID');
  console.log('   PUT    /api/v1/facts/:id              - Update fact');
  console.log('   DELETE /api/v1/facts/:id              - Delete fact');
  console.log('   GET    /api/v1/facts/:id/provenance   - Get provenance chain');
  console.log('   GET    /api/v1/kb                     - List knowledge bases');
  console.log('   POST   /api/v1/kb                     - Create knowledge base');
  console.log('   GET    /api/v1/kb/:id                 - Get KB with facts\n');
  console.log('✅ Ready to handle requests!\n');
});

// Graceful shutdown
process.on('SIGTERM', () => {
  console.log('⏹️  Shutting down...');
  db.close();
  process.exit(0);
});
