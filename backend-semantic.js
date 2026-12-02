/**
 * Abrial Semantic Search Module
 * Implements semantic search, ranking, and graph queries
 */

const http = require('http');
const url = require('url');
const path = require('path');
const Database = require('better-sqlite3');
const { v4: uuidv4 } = require('uuid');
const auth = require('./backend-auth');

const dbPath = path.join(__dirname, 'backend', 'abrial.db');
const db = new Database(dbPath);
db.pragma('foreign_keys = ON');

const PORT = 8000;

// ============ SEMANTIC SEARCH ENGINE ============

/**
 * Tokenize text into words
 */
function tokenize(text) {
  return text.toLowerCase()
    .split(/\W+/)
    .filter(token => token.length > 0);
}

/**
 * Calculate cosine similarity between two token sets
 */
function cosineSimilarity(tokens1, tokens2) {
  if (tokens1.length === 0 || tokens2.length === 0) return 0;

  const set1 = new Set(tokens1);
  const set2 = new Set(tokens2);

  const intersection = [...set1].filter(t => set2.has(t)).length;
  const union = set1.size + set2.size - intersection;

  return union === 0 ? 0 : intersection / union;
}

/**
 * Calculate relevance score for a fact
 */
function calculateRelevance(query, fact) {
  const queryTokens = tokenize(query);
  const factText = `${fact.entity_id} ${fact.property} ${JSON.stringify(fact.value)}`;
  const factTokens = tokenize(factText);

  const similarity = cosineSimilarity(queryTokens, factTokens);

  // Boost score based on confidence
  const confidence = fact.confidence || 0.5;
  const confidenceBoost = 1 + (confidence - 0.5);

  return similarity * confidenceBoost;
}

/**
 * Semantic search implementation
 */
function semanticSearch(query, limit = 20) {
  if (!query || query.trim().length === 0) {
    return [];
  }

  const facts = db.prepare(`
    SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
    FROM facts
  `).all();

  const results = facts
    .map(fact => ({
      ...fact,
      value: JSON.parse(fact.value),
      relevance: calculateRelevance(query, fact)
    }))
    .filter(r => r.relevance > 0.1)
    .sort((a, b) => b.relevance - a.relevance)
    .slice(0, limit);

  return results;
}

/**
 * Entity search - find facts by entity name
 */
function entitySearch(query, limit = 20) {
  if (!query || query.trim().length === 0) {
    return [];
  }

  const pattern = `%${query.toLowerCase()}%`;
  const facts = db.prepare(`
    SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
    FROM facts
    WHERE LOWER(entity_id) LIKE ?
    LIMIT ?
  `).all(pattern, limit);

  return facts.map(f => ({
    ...f,
    value: JSON.parse(f.value)
  }));
}

/**
 * Autocomplete - suggest entities based on prefix
 */
function autocomplete(prefix, limit = 10) {
  if (!prefix || prefix.trim().length === 0) {
    return [];
  }

  const pattern = `${prefix.toLowerCase()}%`;
  const entities = db.prepare(`
    SELECT DISTINCT entity_id
    FROM facts
    WHERE LOWER(entity_id) LIKE ?
    ORDER BY entity_id
    LIMIT ?
  `).all(pattern, limit);

  return entities.map(e => e.entity_id);
}

/**
 * Get knowledge graph data
 */
function getGraph() {
  const facts = db.prepare(`
    SELECT DISTINCT entity_id FROM facts
  `).all();

  const relationships = db.prepare(`
    SELECT source_id, target_id, strength, type FROM relationships
  `).all();

  const nodes = facts.map(f => ({
    id: f.entity_id,
    label: f.entity_id,
    type: 'entity'
  }));

  const links = relationships.map(r => ({
    source: r.source_id,
    target: r.target_id,
    value: r.strength,
    type: r.type
  }));

  return { nodes, links };
}

/**
 * Find related facts to a given fact
 */
function findRelated(entityId, limit = 10) {
  // Get relationships
  const related = db.prepare(`
    SELECT DISTINCT f.id, f.kb_id, f.entity_id, f.property, f.value, f.confidence, f.created_at, f.updated_at
    FROM facts f
    JOIN relationships r ON (
      (r.source_id = ? AND r.target_id = f.entity_id) OR
      (r.target_id = ? AND r.source_id = f.entity_id)
    )
    LIMIT ?
  `).all(entityId, entityId, limit);

  return related.map(f => ({
    ...f,
    value: JSON.parse(f.value)
  }));
}

// ============ HTTP SERVER ============

function sendJSON(res, status, data) {
  res.writeHead(status, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify(data));
}

function setCORS(res) {
  res.setHeader('Access-Control-Allow-Origin', '*');
  res.setHeader('Access-Control-Allow-Methods', 'GET, POST, PUT, DELETE, OPTIONS');
  res.setHeader('Access-Control-Allow-Headers', 'Content-Type, Authorization');
}

function readBody(req, callback) {
  let body = '';
  req.on('data', chunk => { body += chunk.toString(); });
  req.on('end', () => { callback(body); });
}

const server = http.createServer((req, res) => {
  setCORS(res);

  if (req.method === 'OPTIONS') {
    res.writeHead(200);
    res.end();
    return;
  }

  const parsedUrl = url.parse(req.url, true);
  const pathname = parsedUrl.pathname;
  const query = parsedUrl.query;
  const method = req.method;

  try {
    // Semantic search endpoint
    if (method === 'GET' && pathname === '/api/v2/search') {
      const q = query.q || '';
      const limit = parseInt(query.limit) || 20;
      const results = semanticSearch(q, limit);

      return sendJSON(res, 200, {
        query: q,
        results,
        count: results.length,
        type: 'semantic'
      });
    }

    // Entity search endpoint
    if (method === 'GET' && pathname === '/api/v2/search/entities') {
      const q = query.q || '';
      const limit = parseInt(query.limit) || 20;
      const results = entitySearch(q, limit);

      return sendJSON(res, 200, {
        query: q,
        results,
        count: results.length,
        type: 'entity'
      });
    }

    // Autocomplete endpoint
    if (method === 'GET' && pathname === '/api/v2/autocomplete') {
      const prefix = query.prefix || '';
      const limit = parseInt(query.limit) || 10;
      const suggestions = autocomplete(prefix, limit);

      return sendJSON(res, 200, {
        prefix,
        suggestions,
        count: suggestions.length
      });
    }

    // Graph endpoint
    if (method === 'GET' && pathname === '/api/v2/graph') {
      const graph = getGraph();
      return sendJSON(res, 200, graph);
    }

    // Related facts endpoint
    if (method === 'GET' && pathname.startsWith('/api/v2/facts/')) {
      const entityId = pathname.split('/').pop();
      const related = findRelated(entityId);

      return sendJSON(res, 200, {
        entity: entityId,
        related,
        count: related.length
      });
    }

    // ============ AUTH ENDPOINTS (PHASE 3) ============

    // Login endpoint
    if (method === 'POST' && pathname === '/api/v1/auth/login') {
      return readBody(req, body => auth.handleLogin(res, body));
    }

    // Logout endpoint
    if (method === 'POST' && pathname === '/api/v1/auth/logout') {
      return auth.handleLogout(res);
    }

    // Refresh token endpoint
    if (method === 'POST' && pathname === '/api/v1/auth/refresh') {
      return readBody(req, body => {
        try {
          const { token } = JSON.parse(body);
          return auth.handleRefresh(res, token);
        } catch (err) {
          return auth.sendJSON(res, 400, { error: 'Invalid request' });
        }
      });
    }

    // ============ PROTECTED ENDPOINTS (PHASE 3) ============

    // Create fact (requires editor role)
    if (method === 'POST' && pathname === '/api/v1/facts') {
      const user = auth.verifyToken(req);
      if (!user || !auth.checkRole('editor')(user)) {
        return auth.sendJSON(res, 403, { error: 'Forbidden: editor access required' });
      }

      return readBody(req, body => {
        try {
          const fact = JSON.parse(body);
          const id = `fact-${uuidv4().substring(0, 8)}`;
          const now = new Date().toISOString();

          const stmt = db.prepare(`
            INSERT INTO facts (id, kb_id, entity_id, property, value, confidence, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
          `);

          stmt.run(
            id,
            fact.kb_id || 'kb-001',
            fact.entity_id,
            fact.property,
            JSON.stringify(fact.value),
            fact.confidence || 0.8,
            now,
            now
          );

          return auth.sendJSON(res, 201, { id, ...fact, created_at: now, updated_at: now });
        } catch (err) {
          return auth.sendJSON(res, 400, { error: err.message });
        }
      });
    }

    // Update fact (requires editor role)
    if (method === 'PUT' && pathname.startsWith('/api/v1/facts/')) {
      const user = auth.verifyToken(req);
      if (!user || !auth.checkRole('editor')(user)) {
        return auth.sendJSON(res, 403, { error: 'Forbidden: editor access required' });
      }

      const factId = pathname.split('/').pop();
      return readBody(req, body => {
        try {
          const fact = JSON.parse(body);
          const now = new Date().toISOString();

          const stmt = db.prepare(`
            UPDATE facts
            SET entity_id = ?, property = ?, value = ?, confidence = ?, updated_at = ?
            WHERE id = ?
          `);

          stmt.run(
            fact.entity_id,
            fact.property,
            JSON.stringify(fact.value),
            fact.confidence || 0.8,
            now,
            factId
          );

          return auth.sendJSON(res, 200, { id: factId, ...fact, updated_at: now });
        } catch (err) {
          return auth.sendJSON(res, 400, { error: err.message });
        }
      });
    }

    // Delete fact (requires admin role)
    if (method === 'DELETE' && pathname.startsWith('/api/v1/facts/')) {
      const user = auth.verifyToken(req);
      if (!user || !auth.checkRole('admin')(user)) {
        return auth.sendJSON(res, 403, { error: 'Forbidden: admin access required' });
      }

      const factId = pathname.split('/').pop();
      try {
        const stmt = db.prepare('DELETE FROM facts WHERE id = ?');
        stmt.run(factId);
        return auth.sendJSON(res, 200, { message: 'Fact deleted' });
      } catch (err) {
        return auth.sendJSON(res, 400, { error: err.message });
      }
    }

    // Get fact with provenance (public endpoint)
    if (method === 'GET' && pathname.startsWith('/api/v1/facts/') && !pathname.includes('/provenance')) {
      const factId = pathname.split('/').pop();
      try {
        const fact = db.prepare('SELECT * FROM facts WHERE id = ?').get(factId);
        if (!fact) {
          return auth.sendJSON(res, 404, { error: 'Fact not found' });
        }

        const provenance = db.prepare(`
          SELECT level, explanation, source, timestamp FROM provenance_chains WHERE fact_id = ?
        `).all(factId);

        return auth.sendJSON(res, 200, {
          ...fact,
          value: JSON.parse(fact.value),
          provenance_chain: provenance
        });
      } catch (err) {
        return auth.sendJSON(res, 400, { error: err.message });
      }
    }

    // List all facts (public endpoint, pagination support)
    if (method === 'GET' && pathname === '/api/v1/facts') {
      const limit = parseInt(query.limit) || 20;
      const offset = parseInt(query.offset) || 0;

      try {
        const facts = db.prepare(`
          SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
          FROM facts
          ORDER BY created_at DESC
          LIMIT ? OFFSET ?
        `).all(limit, offset);

        const total = db.prepare('SELECT COUNT(*) as count FROM facts').get();

        return auth.sendJSON(res, 200, {
          facts: facts.map(f => ({ ...f, value: JSON.parse(f.value) })),
          total: total.count,
          limit,
          offset
        });
      } catch (err) {
        return auth.sendJSON(res, 400, { error: err.message });
      }
    }

    // Health check
    if (method === 'GET' && pathname === '/api/v2/health') {
      return sendJSON(res, 200, {
        status: 'healthy',
        version: '0.5.0',
        timestamp: new Date().toISOString(),
        backend: 'Node.js + better-sqlite3 + Semantic Search + Auth (Phase 3)'
      });
    }

    // 404
    sendJSON(res, 404, { error: 'Route not found', path: pathname });
  } catch (error) {
    console.error('Error:', error);
    sendJSON(res, 500, { error: 'Internal error', message: error.message });
  }
});

server.listen(PORT, '0.0.0.0', () => {
  console.log('\n╔════════════════════════════════════════════════════════════╗');
  console.log('║   🔍 Abrial Semantic Search Server (Phase 3) 🔍           ║');
  console.log('╚════════════════════════════════════════════════════════════╝\n');
  console.log(`📡 Server: http://0.0.0.0:${PORT}`);
  console.log(`📊 Database: SQLite (better-sqlite3)`);
  console.log(`🔎 Features: Semantic Search, Entity Search, Autocomplete, Graph, Auth\n`);
  console.log('🔐 V1 Auth Endpoints:');
  console.log('   POST   /api/v1/auth/login                    - User login');
  console.log('   POST   /api/v1/auth/logout                   - User logout');
  console.log('   POST   /api/v1/auth/refresh                  - Refresh token\n');
  console.log('📝 V1 Fact Endpoints (Protected):');
  console.log('   GET    /api/v1/facts                         - List facts (paginated)');
  console.log('   GET    /api/v1/facts/:id                     - Get fact + provenance');
  console.log('   POST   /api/v1/facts                         - Create fact (editor+)');
  console.log('   PUT    /api/v1/facts/:id                     - Update fact (editor+)');
  console.log('   DELETE /api/v1/facts/:id                     - Delete fact (admin+)\n');
  console.log('📚 V2 Endpoints:');
  console.log('   GET    /api/v2/search?q=<query>              - Semantic search');
  console.log('   GET    /api/v2/search/entities?q=<query>     - Entity search');
  console.log('   GET    /api/v2/autocomplete?prefix=<prefix>  - Autocomplete');
  console.log('   GET    /api/v2/graph                         - Knowledge graph');
  console.log('   GET    /api/v2/facts/:entity                 - Related facts');
  console.log('   GET    /api/v2/health                        - Health check\n');
  console.log('👤 Test Users (password = email prefix + "123"):');
  console.log('   admin@abrial.dev (admin, editor, viewer)');
  console.log('   editor@abrial.dev (editor, viewer)');
  console.log('   viewer@abrial.dev (viewer)\n');
  console.log('✅ Ready for requests!\n');
});

process.on('SIGINT', () => {
  console.log('\n⏹️  Shutting down...');
  db.close();
  process.exit(0);
});

module.exports = {
  semanticSearch,
  entitySearch,
  autocomplete,
  getGraph,
  findRelated
};
