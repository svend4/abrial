/**
 * Mock API Server for Abrial Frontend Development
 * Run with: node mock-server.js
 */

const http = require('http');
const url = require('url');

const PORT = 8000;

// Mock Database
const mockData = {
  knowledge_bases: [
    { id: '550e8400-e29b-41d4-a716-446655440000', name: 'Default KB', description: 'Default knowledge base', is_public: true, created_at: new Date().toISOString(), updated_at: new Date().toISOString() }
  ],
  facts: [
    {
      id: '1',
      kb_id: '550e8400-e29b-41d4-a716-446655440000',
      entity_id: 'AI',
      property: 'requires_explainability',
      value: true,
      confidence: 0.95,
      provenance: 'Expert assessment',
      created_at: new Date().toISOString(),
      updated_at: new Date().toISOString()
    },
    {
      id: '2',
      kb_id: '550e8400-e29b-41d4-a716-446655440000',
      entity_id: 'Semantic_Knowledge',
      property: 'improves_transparency',
      value: true,
      confidence: 0.87,
      provenance: 'Research findings',
      created_at: new Date().toISOString(),
      updated_at: new Date().toISOString()
    },
    {
      id: '3',
      kb_id: '550e8400-e29b-41d4-a716-446655440000',
      entity_id: 'Transparency',
      property: 'enables_trust',
      value: true,
      confidence: 0.92,
      provenance: 'Industry standards',
      created_at: new Date().toISOString(),
      updated_at: new Date().toISOString()
    }
  ]
};

function handleRequest(req, res) {
  // CORS Headers
  res.setHeader('Access-Control-Allow-Origin', '*');
  res.setHeader('Access-Control-Allow-Methods', 'GET, POST, PUT, DELETE, OPTIONS');
  res.setHeader('Access-Control-Allow-Headers', 'Content-Type');
  res.setHeader('Content-Type', 'application/json');

  // Handle CORS preflight
  if (req.method === 'OPTIONS') {
    res.writeHead(200);
    res.end();
    return;
  }

  const parsedUrl = url.parse(req.url, true);
  const pathname = parsedUrl.pathname;
  const query = parsedUrl.query;

  // Health Check
  if (pathname === '/api/v1/health') {
    return res.end(JSON.stringify({
      status: 'healthy',
      version: '0.1.0',
      timestamp: new Date().toISOString(),
      backend: 'Mock Node.js Server'
    }));
  }

  // Facts endpoints
  if (pathname === '/api/v1/facts' && req.method === 'GET') {
    const kb_id = query.kb_id;
    const facts = kb_id
      ? mockData.facts.filter(f => f.kb_id === kb_id)
      : mockData.facts;

    return res.end(JSON.stringify({
      facts: facts,
      count: facts.length
    }));
  }

  if (pathname === '/api/v1/facts' && req.method === 'POST') {
    let body = '';
    req.on('data', chunk => body += chunk);
    req.on('end', () => {
      const newFact = JSON.parse(body);
      newFact.id = Math.random().toString(36).substr(2, 9);
      newFact.created_at = new Date().toISOString();
      newFact.updated_at = new Date().toISOString();
      mockData.facts.push(newFact);
      res.writeHead(201);
      res.end(JSON.stringify(newFact));
    });
    return;
  }

  if (pathname.startsWith('/api/v1/facts/') && req.method === 'GET') {
    const id = pathname.split('/')[4];
    const fact = mockData.facts.find(f => f.id === id);
    if (fact) {
      return res.end(JSON.stringify(fact));
    } else {
      res.writeHead(404);
      return res.end(JSON.stringify({ error: 'Not found' }));
    }
  }

  // Knowledge Bases endpoints
  if (pathname === '/api/v1/kb' && req.method === 'GET') {
    return res.end(JSON.stringify({
      knowledge_bases: mockData.knowledge_bases,
      count: mockData.knowledge_bases.length
    }));
  }

  if (pathname.startsWith('/api/v1/kb/') && req.method === 'GET') {
    const id = pathname.split('/')[4];
    const kb = mockData.knowledge_bases.find(k => k.id === id);
    if (kb) {
      return res.end(JSON.stringify(kb));
    } else {
      res.writeHead(404);
      return res.end(JSON.stringify({ error: 'Not found' }));
    }
  }

  // 404
  res.writeHead(404);
  res.end(JSON.stringify({ error: 'Not found' }));
}

const server = http.createServer(handleRequest);

server.listen(PORT, () => {
  console.log(`\n${'═'.repeat(60)}`);
  console.log(`✅ Mock API Server running on http://localhost:${PORT}`);
  console.log(`${'═'.repeat(60)}\n`);
  console.log('📚 Available Endpoints:');
  console.log('  GET  /api/v1/health          - Health check');
  console.log('  GET  /api/v1/facts           - List all facts');
  console.log('  POST /api/v1/facts           - Create fact');
  console.log('  GET  /api/v1/facts/:id       - Get fact');
  console.log('  GET  /api/v1/kb              - List knowledge bases');
  console.log('  GET  /api/v1/kb/:id          - Get knowledge base\n');
});
