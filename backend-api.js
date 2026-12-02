/**
 * Abrial API Server - Phase 3 + Phase 4
 * Unified API endpoint for all features
 */

const http = require('http');
const url = require('url');
const path = require('path');
const auth = require('./backend-auth');
const phase4 = require('./backend-phase4');

const PORT = 8000;

/**
 * Parse request body
 */
function readBody(req) {
  return new Promise((resolve, reject) => {
    let body = '';
    req.on('data', chunk => body += chunk.toString());
    req.on('end', () => {
      try {
        resolve(body ? JSON.parse(body) : {});
      } catch (e) {
        reject(e);
      }
    });
    req.on('error', reject);
  });
}

/**
 * Request handler
 */
const server = http.createServer(async (req, res) => {
  const parsedUrl = url.parse(req.url, true);
  const pathname = parsedUrl.pathname;
  const query = parsedUrl.query;

  // CORS headers
  res.setHeader('Access-Control-Allow-Origin', '*');
  res.setHeader('Access-Control-Allow-Methods', 'GET, POST, PUT, DELETE, OPTIONS');
  res.setHeader('Access-Control-Allow-Headers', 'Content-Type, Authorization');
  res.setHeader('Content-Type', 'application/json');

  if (req.method === 'OPTIONS') {
    res.writeHead(200);
    res.end();
    return;
  }

  try {
    // ============ PHASE 3: AUTHENTICATION ============

    // Login
    if (pathname === '/api/v1/auth/login' && req.method === 'POST') {
      const body = await readBody(req);
      try {
        const { email, password } = body;
        if (!email || !password) {
          res.writeHead(400);
          res.end(JSON.stringify({ error: 'Email and password required' }));
          return;
        }

        const users = {
          'admin@abrial.dev': {
            id: 'user-001',
            email: 'admin@abrial.dev',
            password: 'admin123',
            roles: ['admin', 'editor', 'viewer']
          },
          'editor@abrial.dev': {
            id: 'user-002',
            email: 'editor@abrial.dev',
            password: 'editor123',
            roles: ['editor', 'viewer']
          },
          'viewer@abrial.dev': {
            id: 'user-003',
            email: 'viewer@abrial.dev',
            password: 'viewer123',
            roles: ['viewer']
          }
        };

        const user = users[email];
        if (!user || user.password !== password) {
          res.writeHead(401);
          res.end(JSON.stringify({ error: 'Invalid credentials' }));
          return;
        }

        const crypto = require('crypto');
        const SECRET = process.env.JWT_SECRET || 'phase-3-dev-secret-change-in-production-2026';

        function base64url(buf) {
          return buf.toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=/g, '');
        }

        const header = Buffer.from(JSON.stringify({ alg: 'HS256', typ: 'JWT' }));
        const payload = Buffer.from(JSON.stringify({
          id: user.id,
          email: user.email,
          roles: user.roles,
          exp: Math.floor(Date.now() / 1000) + 86400
        }));

        const headerEncoded = base64url(header);
        const payloadEncoded = base64url(payload);
        const signatureInput = `${headerEncoded}.${payloadEncoded}`;
        const signature = crypto.createHmac('sha256', SECRET).update(signatureInput).digest();
        const signatureEncoded = base64url(signature);
        const token = `${signatureInput}.${signatureEncoded}`;

        res.writeHead(200);
        res.end(JSON.stringify({
          token,
          user: { id: user.id, email: user.email, roles: user.roles },
          expiresAt: Math.floor(Date.now() / 1000) + 86400
        }));
      } catch (err) {
        res.writeHead(400);
        res.end(JSON.stringify({ error: 'Invalid request' }));
      }
      return;
    }

    // Logout
    if (pathname === '/api/v1/auth/logout' && req.method === 'POST') {
      res.writeHead(200);
      res.end(JSON.stringify({ message: 'Logged out' }));
      return;
    }

    // Refresh token
    if (pathname === '/api/v1/auth/refresh' && req.method === 'POST') {
      const body = await readBody(req);
      res.writeHead(200);
      res.end(JSON.stringify({ message: 'Token refreshed' }));
      return;
    }

    // ============ PHASE 4: ADVANCED SEARCH ============

    // Advanced search with filters
    if (pathname === '/api/v1/search/advanced' && req.method === 'POST') {
      const authHeader = req.headers.authorization || '';
      const token = authHeader.startsWith('Bearer ') ? authHeader.substring(7) : authHeader;

      const SECRET = process.env.JWT_SECRET || 'phase-3-dev-secret-change-in-production-2026';
      let verified = { user: null };
      try {
        const parts = token.split('.');
        if (parts.length === 3) {
          const crypto = require('crypto');
          const signatureInput = `${parts[0]}.${parts[1]}`;
          const signature = crypto.createHmac('sha256', SECRET).update(signatureInput).digest();
          const base64url = s => s.toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=/g, '');
          if (parts[2] === base64url(signature)) {
            const payload = JSON.parse(Buffer.from(parts[1] + '==', 'base64').toString());
            verified = { user: payload };
          }
        }
      } catch (e) {
        // Token verification failed
      }

      if (!verified.user) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const body = await readBody(req);
      const results = phase4.advancedSearch(body.query, body.filters);

      // Save to search history
      phase4.saveSearchHistory(verified.user.id, body.query, body.filters, results.length);

      res.writeHead(200);
      res.end(JSON.stringify({
        query: body.query,
        filters: body.filters,
        results,
        count: results.length
      }));
      return;
    }

    // Get search history
    if (pathname === '/api/v1/search/history' && req.method === 'GET') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (tokenCheck.error) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const limit = query.limit || 20;
      const history = phase4.getSearchHistory(tokenCheck.user.id, limit);

      res.writeHead(200);
      res.end(JSON.stringify({ searches: history }));
      return;
    }

    // ============ PHASE 4: RELATIONSHIPS ============

    // Create relationship
    if (pathname === '/api/v1/relationships' && req.method === 'POST') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (tokenCheck.error) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const body = await readBody(req);
      const relId = phase4.createRelationship(
        body.source_id,
        body.target_id,
        body.type,
        body.strength || 0.8
      );

      res.writeHead(201);
      res.end(JSON.stringify({ id: relId, message: 'Relationship created' }));
      return;
    }

    // Get related facts
    if (pathname.startsWith('/api/v1/facts/') && pathname.endsWith('/related') && req.method === 'GET') {
      const factId = pathname.split('/')[4];
      const related = phase4.getRelatedFacts(factId);

      res.writeHead(200);
      res.end(JSON.stringify({ fact_id: factId, related }));
      return;
    }

    // Delete relationship
    if (pathname.startsWith('/api/v1/relationships/') && req.method === 'DELETE') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (tokenCheck.error) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const relId = pathname.split('/')[4];
      phase4.deleteRelationship(relId);

      res.writeHead(200);
      res.end(JSON.stringify({ message: 'Relationship deleted' }));
      return;
    }

    // ============ PHASE 4: COMMENTS ============

    // Add comment
    if (pathname === '/api/v1/comments' && req.method === 'POST') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (tokenCheck.error) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const body = await readBody(req);
      const commentId = phase4.addComment(body.fact_id, tokenCheck.user.id, body.text);

      res.writeHead(201);
      res.end(JSON.stringify({ id: commentId, message: 'Comment added' }));
      return;
    }

    // Get comments
    if (pathname.startsWith('/api/v1/facts/') && pathname.endsWith('/comments') && req.method === 'GET') {
      const factId = pathname.split('/')[4];
      const comments = phase4.getComments(factId);

      res.writeHead(200);
      res.end(JSON.stringify({ fact_id: factId, comments }));
      return;
    }

    // Update comment
    if (pathname.startsWith('/api/v1/comments/') && req.method === 'PUT') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (tokenCheck.error) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const commentId = pathname.split('/')[4];
      const body = await readBody(req);
      phase4.updateComment(commentId, body.text);

      res.writeHead(200);
      res.end(JSON.stringify({ message: 'Comment updated' }));
      return;
    }

    // Delete comment
    if (pathname.startsWith('/api/v1/comments/') && req.method === 'DELETE') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (tokenCheck.error) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const commentId = pathname.split('/')[4];
      phase4.deleteComment(commentId);

      res.writeHead(200);
      res.end(JSON.stringify({ message: 'Comment deleted' }));
      return;
    }

    // ============ PHASE 4: EDIT SUGGESTIONS ============

    // Propose edit
    if (pathname === '/api/v1/suggestions' && req.method === 'POST') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (tokenCheck.error) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Forbidden' }));
        return;
      }

      const body = await readBody(req);
      const suggestionId = phase4.proposeFactEdit(
        body.fact_id,
        tokenCheck.user.id,
        body.suggested_changes,
        body.rationale
      );

      res.writeHead(201);
      res.end(JSON.stringify({ id: suggestionId, message: 'Suggestion created' }));
      return;
    }

    // Get suggestions
    if (pathname === '/api/v1/suggestions' && req.method === 'GET') {
      const factId = query.fact_id;
      const status = query.status;
      const suggestions = phase4.getEditSuggestions(factId, status);

      res.writeHead(200);
      res.end(JSON.stringify({ suggestions }));
      return;
    }

    // Review suggestion
    if (pathname.startsWith('/api/v1/suggestions/') && req.method === 'PUT') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (!tokenCheck.user || !tokenCheck.user.roles.includes('admin')) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Admin access required' }));
        return;
      }

      const suggestionId = pathname.split('/')[4];
      const body = await readBody(req);
      phase4.reviewSuggestion(suggestionId, body.approved, tokenCheck.user.id);

      res.writeHead(200);
      res.end(JSON.stringify({ message: 'Suggestion reviewed' }));
      return;
    }

    // Get edit history
    if (pathname.startsWith('/api/v1/facts/') && pathname.endsWith('/history') && req.method === 'GET') {
      const factId = pathname.split('/')[4];
      const history = phase4.getEditHistory(factId);

      res.writeHead(200);
      res.end(JSON.stringify({ fact_id: factId, history }));
      return;
    }

    // ============ PHASE 4: IMPORT/EXPORT ============

    // Export facts (JSON)
    if (pathname === '/api/v1/export/json' && req.method === 'GET') {
      const minConfidence = query.minConfidence ? parseFloat(query.minConfidence) : undefined;
      const maxConfidence = query.maxConfidence ? parseFloat(query.maxConfidence) : undefined;

      const data = phase4.exportFactsJSON({
        minConfidence,
        maxConfidence,
        limit: 10000
      });

      res.setHeader('Content-Disposition', 'attachment; filename="facts.json"');
      res.writeHead(200);
      res.end(JSON.stringify(data, null, 2));
      return;
    }

    // Export facts (CSV)
    if (pathname === '/api/v1/export/csv' && req.method === 'GET') {
      const minConfidence = query.minConfidence ? parseFloat(query.minConfidence) : undefined;
      const maxConfidence = query.maxConfidence ? parseFloat(query.maxConfidence) : undefined;

      const csv = phase4.exportFactsCSV({
        minConfidence,
        maxConfidence,
        limit: 10000
      });

      res.setHeader('Content-Type', 'text/csv');
      res.setHeader('Content-Disposition', 'attachment; filename="facts.csv"');
      res.writeHead(200);
      res.end(csv);
      return;
    }

    // Import facts
    if (pathname === '/api/v1/import' && req.method === 'POST') {
      const authHeader = req.headers.authorization;
      const tokenCheck = auth.verifyToken(authHeader);
      if (!tokenCheck.user || !tokenCheck.user.roles.includes('editor')) {
        res.writeHead(403);
        res.end(JSON.stringify({ error: 'Editor access required' }));
        return;
      }

      const body = await readBody(req);
      const result = phase4.importFactsJSON(body.data, tokenCheck.user.id);

      res.writeHead(result.success ? 200 : 400);
      res.end(JSON.stringify(result));
      return;
    }

    // ============ PHASE 4: ANALYTICS ============

    // Get analytics
    if (pathname === '/api/v1/analytics' && req.method === 'GET') {
      const stats = phase4.getAnalytics();

      res.writeHead(200);
      res.end(JSON.stringify(stats));
      return;
    }

    // ============ HEALTH CHECK ============

    if (pathname === '/api/v2/health' && req.method === 'GET') {
      res.writeHead(200);
      res.end(JSON.stringify({
        status: 'healthy',
        version: '0.6.0',
        timestamp: new Date().toISOString(),
        backend: 'Node.js + better-sqlite3 + Phase 3 & 4 Features'
      }));
      return;
    }

    // 404
    res.writeHead(404);
    res.end(JSON.stringify({ error: 'Route not found' }));

  } catch (error) {
    console.error('Error:', error);
    res.writeHead(500);
    res.end(JSON.stringify({ error: 'Internal server error', message: error.message }));
  }
});

server.listen(PORT, () => {
  console.log(`\n╔════════════════════════════════════════════════════════════╗`);
  console.log(`║   🚀 Abrial API Server (Phase 3 + 4) 🚀                   ║`);
  console.log(`╚════════════════════════════════════════════════════════════╝`);
  console.log(`\n✅ Ready for requests on port ${PORT}`);
  console.log(`\n📋 Phase 4 Features Available:`);
  console.log(`   ✓ Advanced Search & Filtering`);
  console.log(`   ✓ Fact Relationships`);
  console.log(`   ✓ Comments & Collaboration`);
  console.log(`   ✓ Edit Suggestions & History`);
  console.log(`   ✓ Import/Export (JSON, CSV)`);
  console.log(`   ✓ Analytics Dashboard\n`);
});
