# PHASE 3 MASTER DEVELOPMENT PLAN
**Date:** 2026-12-02  
**Duration:** 4-5 days  
**Goal:** Authentication, Provenance, CRUD UI, Testing

---

## 🎯 PHASE 3 OBJECTIVES

### Primary Goals
1. ✅ Implement JWT authentication system
2. ✅ Build 5-level provenance viewer component
3. ✅ Create fact editor (create/edit/delete)
4. ✅ Add comprehensive testing suite
5. ✅ Optimize performance & caching
6. ✅ Deploy to production-ready state

### Success Criteria
- [ ] Users can login with JWT tokens
- [ ] Protected routes require authentication
- [ ] Provenance chain displays all 5 levels
- [ ] Facts can be created/edited/deleted via UI
- [ ] 80%+ test coverage
- [ ] All endpoints tested
- [ ] Performance < 200ms per request
- [ ] Ready for deployment

---

## 📋 TASK BREAKDOWN

### TASK 1: Authentication System (4-5 hours)

#### 1.1 Backend Authentication Module
**File:** `backend-auth.js`

```javascript
const jwt = require('jsonwebtoken');
const SECRET = process.env.JWT_SECRET || 'dev-secret-change-in-production';

// User database (use real DB in production)
const users = {
  'admin@abrial.dev': {
    id: 'user-001',
    email: 'admin@abrial.dev',
    password: 'admin123', // Should be bcrypt hashed
    roles: ['admin', 'editor']
  },
  'viewer@abrial.dev': {
    id: 'user-002',
    email: 'viewer@abrial.dev',
    password: 'viewer123',
    roles: ['viewer']
  }
};

// Login endpoint
function handleLogin(res, body) {
  try {
    const { email, password } = JSON.parse(body);
    const user = users[email];

    if (!user || user.password !== password) {
      return sendJSON(res, 401, { error: 'Invalid credentials' });
    }

    const token = jwt.sign(
      { id: user.id, email: user.email, roles: user.roles },
      SECRET,
      { expiresIn: '24h' }
    );

    return sendJSON(res, 200, {
      token,
      user: { id: user.id, email: user.email, roles: user.roles }
    });
  } catch (err) {
    return sendJSON(res, 400, { error: 'Invalid request' });
  }
}

// Logout endpoint
function handleLogout(res) {
  // In stateless JWT, logout is client-side (clear token)
  return sendJSON(res, 200, { message: 'Logged out successfully' });
}

// Token refresh endpoint
function handleRefresh(res, token) {
  try {
    const decoded = jwt.verify(token, SECRET, { ignoreExpiration: true });
    
    if (!decoded) {
      return sendJSON(res, 401, { error: 'Invalid token' });
    }

    const newToken = jwt.sign(
      { id: decoded.id, email: decoded.email, roles: decoded.roles },
      SECRET,
      { expiresIn: '24h' }
    );

    return sendJSON(res, 200, { token: newToken });
  } catch (err) {
    return sendJSON(res, 401, { error: 'Invalid token' });
  }
}

// Auth middleware
function verifyToken(req) {
  const authHeader = req.headers.authorization;
  if (!authHeader) {
    return null;
  }

  const token = authHeader.split(' ')[1];
  try {
    const decoded = jwt.verify(token, SECRET);
    return decoded;
  } catch (err) {
    return null;
  }
}

// Role checker middleware
function checkRole(requiredRole) {
  return (user) => user && user.roles.includes(requiredRole);
}

module.exports = {
  handleLogin,
  handleLogout,
  handleRefresh,
  verifyToken,
  checkRole
};
```

#### 1.2 Protected API Endpoints

```javascript
// Update backend to include auth endpoints

// POST /api/v1/auth/login
app.post('/api/v1/auth/login', (req, res) => {
  handleLogin(res, body);
});

// POST /api/v1/auth/logout
app.post('/api/v1/auth/logout', (req, res) => {
  handleLogout(res);
});

// POST /api/v1/auth/refresh
app.post('/api/v1/auth/refresh', (req, res) => {
  const token = req.headers.authorization?.split(' ')[1];
  handleRefresh(res, token);
});

// Protected endpoints
app.post('/api/v1/facts', (req, res) => {
  const user = verifyToken(req);
  if (!user || !checkRole('editor')(user)) {
    return sendJSON(res, 403, { error: 'Forbidden' });
  }
  // Create fact...
});

app.put('/api/v1/facts/:id', (req, res) => {
  const user = verifyToken(req);
  if (!user || !checkRole('editor')(user)) {
    return sendJSON(res, 403, { error: 'Forbidden' });
  }
  // Update fact...
});

app.delete('/api/v1/facts/:id', (req, res) => {
  const user = verifyToken(req);
  if (!user || !checkRole('admin')(user)) {
    return sendJSON(res, 403, { error: 'Forbidden' });
  }
  // Delete fact...
});
```

#### 1.3 Frontend Auth Context

**File:** `frontend/src/context/AuthContext.tsx`

```typescript
import React, { createContext, useState, useCallback } from 'react';

interface User {
  id: string;
  email: string;
  roles: string[];
}

interface AuthContextType {
  user: User | null;
  token: string | null;
  login: (email: string, password: string) => Promise<void>;
  logout: () => void;
  isAuthenticated: boolean;
  hasRole: (role: string) => boolean;
}

export const AuthContext = createContext<AuthContextType | undefined>(undefined);

export const AuthProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [user, setUser] = useState<User | null>(null);
  const [token, setToken] = useState<string | null>(localStorage.getItem('token'));

  const login = useCallback(async (email: string, password: string) => {
    const response = await fetch('/api/v1/auth/login', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ email, password })
    });

    if (!response.ok) {
      throw new Error('Login failed');
    }

    const data = await response.json();
    setToken(data.token);
    setUser(data.user);
    localStorage.setItem('token', data.token);
  }, []);

  const logout = useCallback(() => {
    setToken(null);
    setUser(null);
    localStorage.removeItem('token');
  }, []);

  const hasRole = useCallback((role: string) => {
    return user?.roles.includes(role) ?? false;
  }, [user]);

  return (
    <AuthContext.Provider
      value={{
        user,
        token,
        login,
        logout,
        isAuthenticated: !!user && !!token,
        hasRole
      }}
    >
      {children}
    </AuthContext.Provider>
  );
};

export const useAuth = () => {
  const context = React.useContext(AuthContext);
  if (context === undefined) {
    throw new Error('useAuth must be used within AuthProvider');
  }
  return context;
};
```

---

### TASK 2: Provenance Viewer (3-4 hours)

**File:** `frontend/src/components/ProvenanceViewer.tsx`

```typescript
interface ProvenanceLevel {
  level: 1 | 2 | 3 | 4 | 5;
  title: string;
  icon: string;
  description: string;
}

const PROVENANCE_LEVELS: ProvenanceLevel[] = [
  {
    level: 1,
    title: 'Executive Summary',
    icon: '👔',
    description: 'High-level business impact and strategic importance'
  },
  {
    level: 2,
    title: 'CEO View',
    icon: '🎯',
    description: 'Organization-wide implications and priorities'
  },
  {
    level: 3,
    title: 'Manager Perspective',
    icon: '📊',
    description: 'Team-level impact and operational details'
  },
  {
    level: 4,
    title: 'Technical Details',
    icon: '⚙️',
    description: 'Implementation specifics and technical requirements'
  },
  {
    level: 5,
    title: 'Audit Trail',
    icon: '✓',
    description: 'Verification, validation, and compliance records'
  }
];

export const ProvenanceViewer = ({ factId }: { factId: string }) => {
  const [provenance, setProvenance] = useState([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    const fetchProvenance = async () => {
      try {
        const response = await fetch(`/api/v1/facts/${factId}/provenance`);
        const data = await response.json();
        setProvenance(data.provenance_chain || []);
      } catch (error) {
        console.error('Provenance fetch error:', error);
      } finally {
        setLoading(false);
      }
    };

    fetchProvenance();
  }, [factId]);

  return (
    <div className="provenance-viewer">
      <h3>📋 Provenance Chain (5 Levels of Transparency)</h3>

      {loading ? (
        <div className="provenance-loading">Loading...</div>
      ) : (
        <div className="provenance-chain">
          {PROVENANCE_LEVELS.map(({ level, title, icon, description }) => {
            const prov = provenance.find(p => p.level === level);

            return (
              <div key={level} className="provenance-level">
                <div className="level-header">
                  <span className="level-icon">{icon}</span>
                  <div className="level-info">
                    <h4 className="level-title">{title}</h4>
                    <p className="level-description">{description}</p>
                  </div>
                </div>

                {prov ? (
                  <div className="level-content">
                    <div className="explanation">
                      <p>{prov.explanation}</p>
                    </div>
                    <div className="source">
                      <strong>Source:</strong> {prov.source}
                    </div>
                    <div className="timestamp">
                      <strong>Recorded:</strong> {new Date(prov.timestamp).toLocaleString()}
                    </div>
                  </div>
                ) : (
                  <div className="level-empty">
                    <p>No data provided at this level</p>
                  </div>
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

### TASK 3: Fact Editor (3-4 hours)

**File:** `frontend/src/components/FactEditor.tsx`

```typescript
interface FactFormData {
  kb_id?: string;
  entity_id: string;
  property: string;
  value: any;
  confidence: number;
}

export const FactEditor = ({
  factId,
  onSave,
  onCancel
}: {
  factId?: string;
  onSave: (fact: any) => void;
  onCancel: () => void;
}) => {
  const { token, hasRole } = useAuth();
  const [formData, setFormData] = useState<FactFormData>({
    kb_id: 'kb-001',
    entity_id: '',
    property: '',
    value: true,
    confidence: 0.8
  });
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');

  // Load existing fact if editing
  useEffect(() => {
    if (factId) {
      fetchFact();
    }
  }, [factId]);

  const fetchFact = async () => {
    try {
      const response = await fetch(`/api/v1/facts/${factId}`);
      const fact = await response.json();
      setFormData({
        kb_id: fact.kb_id,
        entity_id: fact.entity_id,
        property: fact.property,
        value: fact.value,
        confidence: fact.confidence
      });
    } catch (err) {
      setError('Failed to load fact');
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError('');

    try {
      const method = factId ? 'PUT' : 'POST';
      const url = factId ? `/api/v1/facts/${factId}` : '/api/v1/facts';

      const response = await fetch(url, {
        method,
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${token}`
        },
        body: JSON.stringify(formData)
      });

      if (!response.ok) {
        throw new Error('Save failed');
      }

      const saved = await response.json();
      onSave(saved);
    } catch (err) {
      setError(err.message);
    } finally {
      setLoading(false);
    }
  };

  if (!hasRole('editor')) {
    return <div className="error">You don't have permission to edit facts</div>;
  }

  return (
    <div className="fact-editor">
      <h3>{factId ? 'Edit Fact' : 'Create New Fact'}</h3>

      {error && <div className="error">{error}</div>}

      <form onSubmit={handleSubmit}>
        <div className="form-group">
          <label>Entity ID *</label>
          <input
            type="text"
            value={formData.entity_id}
            onChange={(e) => setFormData({ ...formData, entity_id: e.target.value })}
            placeholder="e.g., AI, Transparency, Trust"
            required
          />
        </div>

        <div className="form-group">
          <label>Property *</label>
          <input
            type="text"
            value={formData.property}
            onChange={(e) => setFormData({ ...formData, property: e.target.value })}
            placeholder="e.g., requires_explainability"
            required
          />
        </div>

        <div className="form-group">
          <label>Value *</label>
          <input
            type="text"
            value={JSON.stringify(formData.value)}
            onChange={(e) => {
              try {
                setFormData({ ...formData, value: JSON.parse(e.target.value) });
              } catch {
                setFormData({ ...formData, value: e.target.value });
              }
            }}
            placeholder='true, false, "text", or JSON'
            required
          />
        </div>

        <div className="form-group">
          <label>Confidence (0-1) *</label>
          <input
            type="number"
            min="0"
            max="1"
            step="0.01"
            value={formData.confidence}
            onChange={(e) => setFormData({ ...formData, confidence: parseFloat(e.target.value) })}
            required
          />
          <div className="confidence-display">
            {(formData.confidence * 100).toFixed(0)}%
          </div>
        </div>

        <div className="form-actions">
          <button type="submit" disabled={loading}>
            {loading ? 'Saving...' : 'Save Fact'}
          </button>
          <button type="button" onClick={onCancel}>
            Cancel
          </button>
        </div>
      </form>
    </div>
  );
};
```

---

### TASK 4: Testing Suite (4-5 hours)

#### 4.1 Backend Tests

**File:** `tests/backend.test.js`

```javascript
const assert = require('assert');

describe('Abrial API Tests', () => {
  describe('Authentication', () => {
    test('Login with valid credentials', async () => {
      const response = await fetch('http://localhost:8000/api/v1/auth/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          email: 'admin@abrial.dev',
          password: 'admin123'
        })
      });

      assert.strictEqual(response.status, 200);
      const data = await response.json();
      assert.ok(data.token);
      assert.ok(data.user);
    });

    test('Login fails with invalid credentials', async () => {
      const response = await fetch('http://localhost:8000/api/v1/auth/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          email: 'admin@abrial.dev',
          password: 'wrong'
        })
      });

      assert.strictEqual(response.status, 401);
    });
  });

  describe('Facts API', () => {
    let token;

    beforeEach(async () => {
      const response = await fetch('http://localhost:8000/api/v1/auth/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          email: 'admin@abrial.dev',
          password: 'admin123'
        })
      });
      const data = await response.json();
      token = data.token;
    });

    test('Create fact with authentication', async () => {
      const response = await fetch('http://localhost:8000/api/v1/facts', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${token}`
        },
        body: JSON.stringify({
          kb_id: 'kb-001',
          entity_id: 'Test_Entity',
          property: 'test_property',
          value: true,
          confidence: 0.8
        })
      });

      assert.strictEqual(response.status, 201);
    });

    test('Create fact without authentication fails', async () => {
      const response = await fetch('http://localhost:8000/api/v1/facts', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          kb_id: 'kb-001',
          entity_id: 'Test',
          property: 'prop',
          value: true,
          confidence: 0.5
        })
      });

      assert.strictEqual(response.status, 403);
    });

    test('List facts (public endpoint)', async () => {
      const response = await fetch('http://localhost:8000/api/v1/facts');
      assert.strictEqual(response.status, 200);
      const data = await response.json();
      assert.ok(Array.isArray(data.facts));
    });
  });

  describe('Semantic Search', () => {
    test('Semantic search returns results', async () => {
      const response = await fetch('http://localhost:8000/api/v2/search?q=transparency');
      assert.strictEqual(response.status, 200);
      const data = await response.json();
      assert.ok(data.results);
      assert.ok(data.count >= 0);
    });

    test('Autocomplete returns suggestions', async () => {
      const response = await fetch('http://localhost:8000/api/v2/autocomplete?prefix=trans');
      assert.strictEqual(response.status, 200);
      const data = await response.json();
      assert.ok(Array.isArray(data.suggestions));
    });
  });
});
```

#### 4.2 Component Tests

**File:** `tests/components.test.tsx`

```typescript
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { AuthProvider, useAuth } from '../src/context/AuthContext';
import { FactEditor } from '../src/components/FactEditor';

describe('Authentication', () => {
  test('Login component works', async () => {
    const { getByLabelText, getByRole } = render(
      <AuthProvider>
        <LoginForm />
      </AuthProvider>
    );

    const emailInput = getByLabelText('Email');
    const passwordInput = getByLabelText('Password');
    const submitButton = getByRole('button', { name: 'Login' });

    await userEvent.type(emailInput, 'admin@abrial.dev');
    await userEvent.type(passwordInput, 'admin123');
    await userEvent.click(submitButton);

    await waitFor(() => {
      expect(screen.queryByText('Login')).not.toBeInTheDocument();
    });
  });
});

describe('FactEditor', () => {
  test('Creates new fact', async () => {
    const handleSave = jest.fn();
    const { getByLabelText, getByRole } = render(
      <AuthProvider>
        <FactEditor onSave={handleSave} onCancel={() => {}} />
      </AuthProvider>
    );

    await userEvent.type(getByLabelText('Entity ID'), 'Test');
    await userEvent.type(getByLabelText('Property'), 'prop');
    await userEvent.click(getByRole('button', { name: 'Save Fact' }));

    await waitFor(() => {
      expect(handleSave).toHaveBeenCalled();
    });
  });
});
```

---

### TASK 5: Performance Optimization (2-3 hours)

#### 5.1 Caching Layer

```javascript
// In-memory cache for search results
const cache = new Map();
const CACHE_TTL = 5 * 60 * 1000; // 5 minutes

function getCached(key) {
  const item = cache.get(key);
  if (!item) return null;
  if (Date.now() - item.timestamp > CACHE_TTL) {
    cache.delete(key);
    return null;
  }
  return item.value;
}

function setCached(key, value) {
  cache.set(key, { value, timestamp: Date.now() });
}

// Use in search endpoint
app.get('/api/v2/search', (req, res) => {
  const query = req.query.q || '';
  const cacheKey = `search:${query}`;
  
  const cached = getCached(cacheKey);
  if (cached) {
    return res.json(cached);
  }

  const results = semanticSearch(query);
  const response = { query, results, count: results.length };
  setCached(cacheKey, response);
  
  res.json(response);
});
```

#### 5.2 Database Query Optimization

```javascript
// Add indexes
db.exec(`
  CREATE INDEX IF NOT EXISTS idx_facts_kb_entity 
  ON facts(kb_id, entity_id);
  
  CREATE INDEX IF NOT EXISTS idx_facts_confidence 
  ON facts(confidence DESC);
  
  CREATE INDEX IF NOT EXISTS idx_relationships_source_target 
  ON relationships(source_id, target_id);
`);

// Pagination support
function listFactsPaginated(limit = 20, offset = 0) {
  return db.prepare(`
    SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
    FROM facts
    ORDER BY created_at DESC
    LIMIT ? OFFSET ?
  `).all(limit, offset);
}
```

---

## 📅 PHASE 3 TIMELINE

| Day | Tasks | Hours | Status |
|-----|-------|-------|--------|
| Day 1 | Auth System (Task 1) | 5 | READY |
| Day 2 | Provenance Viewer (Task 2) | 4 | READY |
| Day 3 | Fact Editor (Task 3) | 4 | READY |
| Day 4 | Testing Suite (Task 4) | 5 | READY |
| Day 5 | Performance & Polish | 3 | READY |
| **Total** | **5 Major Features** | **21 hours** | **READY** |

---

## 🎯 SUCCESS METRICS

| Feature | Target | Verification |
|---------|--------|-------------|
| Authentication | 100% coverage | All endpoints protected |
| Provenance | All 5 levels | Test fact with provenance |
| Fact CRUD | Full operations | Test create/edit/delete |
| Test Coverage | 80%+ | Jest report shows green |
| Performance | <200ms | Monitor response times |
| Security | No vulnerabilities | OWASP checklist |

---

## 🚀 PHASE 3 READY FOR LAUNCH!

All specification, design, and implementation details are ready. Ready to build!

**Next Step:** Begin Task 1 (Authentication System)
