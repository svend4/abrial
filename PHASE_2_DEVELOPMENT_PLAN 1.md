# ABRIAL PROJECT - PHASE 2 DEVELOPMENT PLAN
**Date:** 2026-12-02  
**Duration:** 4-5 days  
**Goal:** Advanced Features Implementation

---

## 📋 PHASE 2 OBJECTIVES

### Primary Goals
1. ✅ Implement semantic search functionality
2. ✅ Build knowledge graph visualization (D3.js)
3. ✅ Add authentication & authorization
4. ✅ Create provenance viewer (5-level transparency)
5. ✅ Implement CRUD UI for facts
6. ✅ Add comprehensive error handling
7. ✅ Write automated tests

### Success Criteria
- [ ] Search returns results based on semantic similarity
- [ ] Graph visualizes relationships with interactive nodes
- [ ] Users can login with JWT tokens
- [ ] 5-level provenance chain displays correctly
- [ ] Can create/edit/delete facts via UI
- [ ] All features have automated tests
- [ ] Performance metrics < 1 second per operation

---

## 🏗️ ARCHITECTURE ENHANCEMENT

### Current Stack (Phase 1)
```
Frontend (React)
    ↓
HTTP Server (3000)
    ↓
Backend API (Node.js, 8000)
    ↓
SQLite Database
```

### Enhanced Stack (Phase 2)
```
┌─────────────────────────────────────────┐
│          Frontend (React/TS)            │
│  ├─ Dashboard                           │
│  ├─ Semantic Search                     │
│  ├─ Knowledge Graph (D3.js)             │
│  ├─ Provenance Viewer                   │
│  ├─ Fact Editor                         │
│  └─ Authentication                      │
└──────────────┬──────────────────────────┘
               │
┌──────────────▼──────────────────────────┐
│      Backend API Enhancement (Node.js)  │
│  ├─ Semantic search engine              │
│  ├─ Graph query processor               │
│  ├─ JWT authentication middleware       │
│  ├─ Provenance chain generator          │
│  ├─ Full-text search (Elasticsearch)    │
│  └─ Caching layer (Redis)               │
└──────────────┬──────────────────────────┘
               │
┌──────────────▼──────────────────────────┐
│      Data Layer Enhancement             │
│  ├─ SQLite (primary)                    │
│  ├─ Redis (cache)                       │
│  ├─ Elasticsearch (search index)        │
│  └─ Audit logs                          │
└─────────────────────────────────────────┘
```

---

## 📌 TASK BREAKDOWN

### TASK 1: Semantic Search Engine (4-6 hours)

#### 1.1 Backend Implementation
**File:** `backend-semantic.js`

```javascript
// New semantic search endpoints
GET    /api/v2/search?q=transparency          // Semantic search
GET    /api/v2/search/entities?q=AI           // Entity search
GET    /api/v2/autocomplete?prefix=trans      // Autocomplete
POST   /api/v2/index/rebuild                  // Rebuild search index
```

**Features:**
- Tokenize query into words
- Calculate semantic similarity using cosine distance
- Return results ranked by relevance
- Support for synonyms and related terms
- Query caching for performance

**Implementation Steps:**
```javascript
// 1. Create similarity scoring function
function calculateSimilarity(query, fact) {
  // Tokenize both
  const queryTokens = tokenize(query.toLowerCase());
  const factTokens = tokenize(
    `${fact.entity_id} ${fact.property} ${fact.value}`.toLowerCase()
  );
  
  // Calculate cosine similarity
  return cosineSimilarity(queryTokens, factTokens);
}

// 2. Implement semantic search endpoint
app.get('/api/v2/search', (req, res) => {
  const query = req.query.q;
  const facts = db.prepare('SELECT * FROM facts').all();
  
  const results = facts
    .map(fact => ({
      ...fact,
      relevance: calculateSimilarity(query, fact)
    }))
    .filter(r => r.relevance > 0.5)
    .sort((a, b) => b.relevance - a.relevance)
    .slice(0, 20);
    
  res.json({ results, count: results.length });
});

// 3. Add search index caching
const searchCache = new Map();
function cachedSearch(query) {
  if (searchCache.has(query)) {
    return searchCache.get(query);
  }
  const results = performSearch(query);
  searchCache.set(query, results);
  return results;
}
```

#### 1.2 Frontend Integration
**File:** `frontend/src/components/SemanticSearch.tsx`

```typescript
export const SemanticSearch = () => {
  const [query, setQuery] = useState('');
  const [results, setResults] = useState([]);
  const [loading, setLoading] = useState(false);

  const handleSearch = async (q: string) => {
    setLoading(true);
    const response = await fetch(`/api/v2/search?q=${q}`);
    const data = await response.json();
    setResults(data.results);
    setLoading(false);
  };

  return (
    <div className="search-container">
      <input
        type="text"
        placeholder="Search facts by meaning..."
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          handleSearch(e.target.value);
        }}
      />
      {loading ? <Spinner /> : <ResultsList results={results} />}
    </div>
  );
};
```

---

### TASK 2: Knowledge Graph Visualization (5-7 hours)

#### 2.1 Data Structure
```javascript
// Nodes: facts (entities)
const nodes = [
  { id: 'AI', label: 'AI', value: 100 },
  { id: 'Transparency', label: 'Transparency', value: 80 },
  { id: 'Trust', label: 'Trust', value: 90 }
];

// Links: relationships
const links = [
  { source: 'AI', target: 'Transparency', strength: 0.85 },
  { source: 'Transparency', target: 'Trust', strength: 0.88 }
];
```

#### 2.2 D3.js Implementation
**File:** `frontend/src/components/KnowledgeGraph.tsx`

```typescript
import * as d3 from 'd3';

export const KnowledgeGraph = ({ facts, relationships }) => {
  const svgRef = useRef<SVGSVGElement>(null);

  useEffect(() => {
    if (!svgRef.current || facts.length === 0) return;

    // Convert data to D3 format
    const nodes = facts.map(f => ({ id: f.entity_id, ...f }));
    const links = relationships.map(r => ({
      source: r.source_id,
      target: r.target_id,
      value: r.strength
    }));

    // Create simulation
    const simulation = d3.forceSimulation(nodes)
      .force('link', d3.forceLink(links)
        .id(d => d.id)
        .distance(100))
      .force('charge', d3.forceManyBody().strength(-300))
      .force('center', d3.forceCenter(400, 300));

    const svg = d3.select(svgRef.current);
    svg.selectAll("*").remove();

    // Draw links
    const link = svg.append('g')
      .selectAll('line')
      .data(links)
      .enter()
      .append('line')
      .attr('stroke', '#999')
      .attr('stroke-width', d => Math.sqrt(d.value) * 2);

    // Draw nodes
    const node = svg.append('g')
      .selectAll('circle')
      .data(nodes)
      .enter()
      .append('circle')
      .attr('r', 8)
      .attr('fill', '#4A90E2')
      .call(d3.drag()
        .on('start', dragstarted)
        .on('drag', dragged)
        .on('end', dragended));

    // Add labels
    const label = svg.append('g')
      .selectAll('text')
      .data(nodes)
      .enter()
      .append('text')
      .text(d => d.entity_id)
      .attr('font-size', '12px');

    // Update positions on each tick
    simulation.on('tick', () => {
      link
        .attr('x1', d => d.source.x)
        .attr('y1', d => d.source.y)
        .attr('x2', d => d.target.x)
        .attr('y2', d => d.target.y);

      node
        .attr('cx', d => d.x)
        .attr('cy', d => d.y);

      label
        .attr('x', d => d.x + 10)
        .attr('y', d => d.y);
    });

    // Drag functions
    function dragstarted(event, d) {
      if (!event.active) simulation.alphaTarget(0.3).restart();
      d.fx = d.x;
      d.fy = d.y;
    }

    function dragged(event, d) {
      d.fx = event.x;
      d.fy = event.y;
    }

    function dragended(event, d) {
      if (!event.active) simulation.alphaTarget(0);
      d.fx = null;
      d.fy = null;
    }
  }, [facts, relationships]);

  return <svg ref={svgRef} width={800} height={600} />;
};
```

#### 2.3 Backend Relationship Endpoint
```javascript
// New endpoint to get graph data
GET /api/v2/graph

app.get('/api/v2/graph', (req, res) => {
  const facts = db.prepare('SELECT DISTINCT entity_id FROM facts').all();
  const relationships = db.prepare(
    'SELECT source_id, target_id, strength FROM relationships'
  ).all();

  const nodes = facts.map(f => ({
    id: f.entity_id,
    label: f.entity_id
  }));

  res.json({ nodes, links: relationships });
});
```

---

### TASK 3: Authentication System (3-4 hours)

#### 3.1 Backend JWT Implementation
**File:** `backend-auth.js` (new module)

```javascript
const jwt = require('jsonwebtoken');
const SECRET = process.env.JWT_SECRET || 'dev-secret-key-change-in-production';

// User database (in production, use real database)
const users = {
  'demo@abrial.dev': {
    password: 'demo123', // In production: hashed with bcrypt
    roles: ['admin']
  }
};

// Login endpoint
app.post('/api/v1/auth/login', (req, res) => {
  const { email, password } = JSON.parse(body);
  
  const user = users[email];
  if (!user || user.password !== password) {
    return res.status(401).json({ error: 'Invalid credentials' });
  }

  const token = jwt.sign(
    { email, roles: user.roles },
    SECRET,
    { expiresIn: '24h' }
  );

  res.json({ token, user: { email, roles: user.roles } });
});

// Middleware to verify token
function authMiddleware(req, res, next) {
  const token = req.headers.authorization?.split(' ')[1];
  
  if (!token) {
    return res.status(401).json({ error: 'No token provided' });
  }

  try {
    const decoded = jwt.verify(token, SECRET);
    req.user = decoded;
    next();
  } catch (err) {
    res.status(401).json({ error: 'Invalid token' });
  }
}

// Protected endpoints
app.post('/api/v1/facts', authMiddleware, (req, res) => {
  // Create fact - only authenticated users
  // ...
});

app.delete('/api/v1/facts/:id', authMiddleware, (req, res) => {
  // Delete fact - only authenticated users
  // ...
});
```

#### 3.2 Frontend Authentication
**File:** `frontend/src/components/Login.tsx`

```typescript
export const Login = ({ onLogin }) => {
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError('');

    try {
      const response = await fetch('/api/v1/auth/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ email, password })
      });

      if (!response.ok) {
        throw new Error('Login failed');
      }

      const { token, user } = await response.json();
      localStorage.setItem('authToken', token);
      onLogin(user);
    } catch (err) {
      setError(err.message);
    } finally {
      setLoading(false);
    }
  };

  return (
    <form onSubmit={handleLogin}>
      <input
        type="email"
        value={email}
        onChange={(e) => setEmail(e.target.value)}
        placeholder="Email"
        required
      />
      <input
        type="password"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
        placeholder="Password"
        required
      />
      {error && <div className="error">{error}</div>}
      <button type="submit" disabled={loading}>
        {loading ? 'Loading...' : 'Login'}
      </button>
    </form>
  );
};
```

---

### TASK 4: Provenance Viewer (2-3 hours)

#### 4.1 5-Level Provenance Component
**File:** `frontend/src/components/ProvenanceViewer.tsx`

```typescript
export const ProvenanceViewer = ({ factId }) => {
  const [provenance, setProvenance] = useState([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    const fetchProvenance = async () => {
      const response = await fetch(`/api/v1/facts/${factId}/provenance`);
      const data = await response.json();
      setProvenance(data.provenance_chain);
      setLoading(false);
    };
    fetchProvenance();
  }, [factId]);

  const levels = [
    { level: 1, title: 'Executive', icon: '👔' },
    { level: 2, title: 'CEO', icon: '🎯' },
    { level: 3, title: 'Manager', icon: '📊' },
    { level: 4, title: 'Technical', icon: '⚙️' },
    { level: 5, title: 'Auditor', icon: '✓' }
  ];

  return (
    <div className="provenance-viewer">
      <h3>Provenance Chain (5 Levels)</h3>
      {loading ? (
        <Spinner />
      ) : (
        <div className="provenance-chain">
          {levels.map(({ level, title, icon }) => {
            const prov = provenance.find(p => p.level === level);
            return (
              <div key={level} className="provenance-level">
                <div className="level-header">
                  <span className="icon">{icon}</span>
                  <span className="title">{title}</span>
                </div>
                {prov ? (
                  <div className="level-content">
                    <p className="explanation">{prov.explanation}</p>
                    <p className="source">Source: {prov.source}</p>
                  </div>
                ) : (
                  <div className="level-empty">No data at this level</div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
```

---

### TASK 5: Fact Editor (3-4 hours)

#### 5.1 Create/Edit UI
**File:** `frontend/src/components/FactEditor.tsx`

```typescript
export const FactEditor = ({ factId, onSave }) => {
  const [fact, setFact] = useState(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (factId) {
      fetchFact();
    }
  }, [factId]);

  const fetchFact = async () => {
    setLoading(true);
    const response = await fetch(`/api/v1/facts/${factId}`);
    const data = await response.json();
    setFact(data);
    setLoading(false);
  };

  const handleSave = async () => {
    setLoading(true);
    setError('');

    try {
      const method = factId ? 'PUT' : 'POST';
      const url = factId ? `/api/v1/facts/${factId}` : '/api/v1/facts';

      const response = await fetch(url, {
        method,
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${localStorage.getItem('authToken')}`
        },
        body: JSON.stringify(fact)
      });

      if (!response.ok) throw new Error('Save failed');

      const saved = await response.json();
      onSave(saved);
    } catch (err) {
      setError(err.message);
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="fact-editor">
      {loading && <Spinner />}
      {error && <div className="error">{error}</div>}
      {fact && (
        <>
          <input
            type="text"
            value={fact.entity_id}
            onChange={(e) => setFact({ ...fact, entity_id: e.target.value })}
            placeholder="Entity ID"
          />
          <input
            type="text"
            value={fact.property}
            onChange={(e) => setFact({ ...fact, property: e.target.value })}
            placeholder="Property"
          />
          <input
            type="text"
            value={fact.value}
            onChange={(e) => setFact({ ...fact, value: e.target.value })}
            placeholder="Value"
          />
          <input
            type="number"
            min="0"
            max="1"
            step="0.01"
            value={fact.confidence}
            onChange={(e) => setFact({ ...fact, confidence: parseFloat(e.target.value) })}
            placeholder="Confidence (0-1)"
          />
          <button onClick={handleSave} disabled={loading}>
            {loading ? 'Saving...' : 'Save'}
          </button>
        </>
      )}
    </div>
  );
};
```

---

### TASK 6: Testing Suite (3-4 hours)

#### 6.1 Backend Tests
**File:** `tests/backend.test.js`

```javascript
const assert = require('assert');
const http = require('http');

// Test health endpoint
async function testHealth() {
  const response = await fetch('http://localhost:8000/api/v1/health');
  const data = await response.json();
  assert.strictEqual(data.status, 'healthy');
  console.log('✓ Health check passed');
}

// Test list facts
async function testListFacts() {
  const response = await fetch('http://localhost:8000/api/v1/facts');
  const data = await response.json();
  assert.ok(Array.isArray(data.facts));
  assert.ok(data.count > 0);
  console.log('✓ List facts passed');
}

// Test create fact
async function testCreateFact() {
  const response = await fetch('http://localhost:8000/api/v1/facts', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      kb_id: 'kb-001',
      entity_id: 'Test_Entity',
      property: 'test_property',
      value: true,
      confidence: 0.8
    })
  });
  
  assert.strictEqual(response.status, 201);
  const data = await response.json();
  assert.ok(data.data.id);
  console.log('✓ Create fact passed');
}

// Run tests
(async () => {
  try {
    await testHealth();
    await testListFacts();
    await testCreateFact();
    console.log('\n✅ All tests passed!');
  } catch (err) {
    console.error('❌ Test failed:', err.message);
    process.exit(1);
  }
})();
```

#### 6.2 Frontend Tests
**File:** `tests/frontend.test.tsx`

```typescript
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { SemanticSearch } from '../src/components/SemanticSearch';

describe('SemanticSearch', () => {
  test('renders search input', () => {
    render(<SemanticSearch />);
    expect(screen.getByPlaceholderText(/search/i)).toBeInTheDocument();
  });

  test('performs search on input change', async () => {
    render(<SemanticSearch />);
    const input = screen.getByPlaceholderText(/search/i);
    
    await userEvent.type(input, 'transparency');
    
    await waitFor(() => {
      expect(screen.queryByText(/loading/i)).not.toBeInTheDocument();
    });
  });
});
```

---

### TASK 7: Documentation Updates (2-3 hours)

#### 7.1 API Documentation
**File:** `docs/API.md`

```markdown
# Abrial API Documentation (Phase 2)

## Authentication
All protected endpoints require JWT token in Authorization header:
```
Authorization: Bearer <token>
```

## Endpoints

### Search
- `GET /api/v2/search?q=<query>` - Semantic search
- `GET /api/v2/search/entities?q=<query>` - Entity search
- `GET /api/v2/autocomplete?prefix=<prefix>` - Autocomplete suggestions

### Graph
- `GET /api/v2/graph` - Get knowledge graph data

### Authentication
- `POST /api/v1/auth/login` - User login
- `POST /api/v1/auth/logout` - User logout
- `POST /api/v1/auth/refresh` - Refresh token
```

#### 7.2 User Guide
**File:** `docs/USER_GUIDE.md`

```markdown
# Abrial User Guide

## Getting Started

### 1. Login
- Visit http://localhost:3000
- Enter credentials (demo@abrial.dev / demo123)
- Receive JWT token

### 2. Semantic Search
- Use the search box to find facts by meaning
- Results ranked by relevance
- Filter by entity, property, or confidence

### 3. Knowledge Graph
- Visualize relationships between entities
- Drag nodes to rearrange
- Click nodes to view details
- Hover edges to see relationship strength

### 4. Provenance Viewer
- Click any fact to view provenance chain
- 5 levels from executive to auditor
- Understand decision-making process
```

---

## 📅 PHASE 2 TIMELINE

| Day | Tasks | Hours | Status |
|-----|-------|-------|--------|
| Day 1 | Semantic Search (Tasks 1) | 5 | READY |
| Day 2 | Knowledge Graph (Task 2) | 6 | READY |
| Day 3 | Auth + Provenance (Tasks 3-4) | 7 | READY |
| Day 4 | Fact Editor + Tests (Tasks 5-6) | 7 | READY |
| Day 5 | Documentation + Polish | 3 | READY |
| **Total** | **5 Major Features** | **28 hours** | **READY** |

---

## 🛠️ IMPLEMENTATION TOOLS

### Backend
- Node.js (v24+)
- better-sqlite3 (database)
- jwt (authentication)
- Express-style routing

### Frontend
- React 18 + TypeScript
- D3.js (visualization)
- Zustand (state management)
- Axios (HTTP client)

### Testing
- Jest (unit tests)
- React Testing Library (component tests)
- Supertest (API tests)

### Documentation
- Markdown (all docs)
- API spec format
- Code examples

---

## 📊 SUCCESS METRICS

| Feature | Target | Verification |
|---------|--------|-------------|
| Semantic Search | 90%+ relevance | Manual test with 10 queries |
| Graph Rendering | <500ms | Performance profiling |
| Auth System | 100% coverage | JWT tests + login flow |
| Provenance Display | All 5 levels | Verify each level renders |
| Fact CRUD | All operations | Test create/read/update/delete |
| Test Coverage | 80%+ | Jest coverage report |
| Documentation | 100% endpoints | API docs complete |

---

## 🎯 PHASE 2 DELIVERABLES

### Code
- [ ] `backend-semantic.js` (semantic search engine)
- [ ] Enhanced `KnowledgeGraph.tsx` (D3.js visualization)
- [ ] `ProvenanceViewer.tsx` (5-level transparency)
- [ ] `FactEditor.tsx` (CRUD UI)
- [ ] `Login.tsx` (authentication)
- [ ] `SemanticSearch.tsx` (search component)
- [ ] Auth middleware
- [ ] Comprehensive tests

### Documentation
- [ ] API Documentation (all endpoints)
- [ ] User Guide (feature walkthrough)
- [ ] Developer Guide (architecture)
- [ ] Testing Guide (test suite)
- [ ] Deployment Guide (production setup)

### Features (Complete)
- [ ] ✅ Semantic search with ranking
- [ ] ✅ Interactive knowledge graph
- [ ] ✅ JWT authentication
- [ ] ✅ 5-level provenance viewer
- [ ] ✅ Fact CRUD operations
- [ ] ✅ Automated testing
- [ ] ✅ Performance optimization

---

## 🚀 PHASE 2 KICKOFF

**Ready to start?** Answer these questions:

1. **Search Algorithm**: Use simple token matching or ML embeddings?
   - Option A: Token-based (fast, 2 hours)
   - Option B: Embedding-based (better, 6 hours)
   
2. **Graph Layout**: D3.js force-directed or hierarchical?
   - Option A: Force-directed (interactive, 5 hours)
   - Option B: Hierarchical (organized, 7 hours)

3. **Auth Persistence**: JWT only or with refresh tokens?
   - Option A: JWT only (simple, 2 hours)
   - Option B: Refresh tokens (secure, 4 hours)

4. **Testing Focus**: Unit/component tests or E2E?
   - Option A: Unit tests (fast, 2 hours)
   - Option B: Full E2E (comprehensive, 4 hours)

---

## 📞 GETTING STARTED

```bash
# 1. Keep Phase 1 running
node backend-prod.js &
node http-server.js &

# 2. Create Phase 2 branch
git checkout -b phase-2-features

# 3. Start with Task 1: Semantic Search
# Edit backend-prod.js to add /api/v2/search endpoint

# 4. Test API
curl "http://localhost:8000/api/v2/search?q=transparency"

# 5. Build UI component for search

# 6. Continue with Tasks 2-6
```

---

**Phase 2 is fully specified and ready for implementation!** 🚀

Choose your options above and we'll begin with Day 1 tasks.
