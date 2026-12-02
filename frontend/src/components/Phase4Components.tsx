import { useState, useEffect } from 'react';
import { useAuth } from '../context/AuthContext';

interface Fact {
  id: string;
  entity_id: string;
  property: string;
  value: any;
  confidence: number;
  created_at: string;
  updated_at: string;
}

interface SearchResult {
  id: string;
  entity_id: string;
  property: string;
  value: any;
  confidence: number;
  created_at: string;
  updated_at: string;
}

interface SearchHistoryItem {
  id: string;
  query: string;
  timestamp: string;
}

// ============ ADVANCED SEARCH COMPONENT ============

export function AdvancedSearch() {
  const { token } = useAuth();
  const [query, setQuery] = useState('');
  const [filters, setFilters] = useState({
    entity: '',
    property: '',
    minConfidence: 0,
    maxConfidence: 1,
    limit: 50
  });
  const [results, setResults] = useState<SearchResult[]>([]);
  const [loading, setLoading] = useState(false);
  const [searchHistory, setSearchHistory] = useState<SearchHistoryItem[]>([]);

  useEffect(() => {
    if (token) loadSearchHistory();
  }, [token]);

  async function loadSearchHistory() {
    try {
      const res = await fetch('/api/v1/search/history', {
        headers: { 'Authorization': `Bearer ${token}` }
      });
      const data = await res.json();
      setSearchHistory(data.searches || []);
    } catch (err: unknown) {
      console.error('Error loading search history:', err);
    }
  }

  async function handleSearch(e: React.FormEvent) {
    e.preventDefault();
    setLoading(true);
    try {
      const res = await fetch('/api/v1/search/advanced', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${token}`
        },
        body: JSON.stringify({ query, filters })
      });
      const data = await res.json();
      setResults(data.results || []);
    } catch (err: unknown) {
      const errMsg = err instanceof Error ? err.message : 'Unknown error';
      alert('Search failed: ' + errMsg);
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="advanced-search">
      <h2>🔍 Advanced Search</h2>
      <form onSubmit={handleSearch}>
        <input
          type="text"
          placeholder="Search facts..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          className="search-input"
        />

        <div className="filter-row">
          <input
            type="text"
            placeholder="Filter by entity..."
            value={filters.entity}
            onChange={(e) => setFilters({...filters, entity: e.target.value})}
            className="filter-input"
          />
          <input
            type="text"
            placeholder="Filter by property..."
            value={filters.property}
            onChange={(e) => setFilters({...filters, property: e.target.value})}
            className="filter-input"
          />
        </div>

        <div className="filter-row">
          <label>
            Confidence: {filters.minConfidence.toFixed(1)} - {filters.maxConfidence.toFixed(1)}
            <input
              type="range"
              min="0"
              max="1"
              step="0.1"
              value={filters.minConfidence}
              onChange={(e) => setFilters({...filters, minConfidence: parseFloat(e.target.value)})}
              className="slider"
            />
            <input
              type="range"
              min="0"
              max="1"
              step="0.1"
              value={filters.maxConfidence}
              onChange={(e) => setFilters({...filters, maxConfidence: parseFloat(e.target.value)})}
              className="slider"
            />
          </label>
        </div>

        <button type="submit" disabled={loading} className="search-button">
          {loading ? '⏳ Searching...' : '🔍 Search'}
        </button>
      </form>

      {results.length > 0 && (
        <div className="results">
          <h3>Results ({results.length})</h3>
          {results.map(fact => (
            <div key={fact.id} className="result-item">
              <strong>{fact.entity_id}</strong> → {fact.property}
              <span className="confidence-badge">{(fact.confidence * 100).toFixed(0)}%</span>
              <p>{JSON.stringify(fact.value)}</p>
            </div>
          ))}
        </div>
      )}

      {searchHistory.length > 0 && (
        <div className="search-history">
          <h3>Recent Searches</h3>
          {searchHistory.slice(0, 5).map(search => (
            <div key={search.id} className="history-item">
              <span>{search.query}</span>
              <small>{new Date(search.timestamp).toLocaleDateString()}</small>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// ============ RELATIONSHIPS COMPONENT ============

interface Relationship {
  relationship_id: string;
  fact_id: string;
  type: string;
  strength: number;
  direction: string;
  fact: Fact | null;
}

export function RelationshipViewer({ factId }: { factId: string }) {
  const [related, setRelated] = useState<Relationship[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    loadRelated();
  }, [factId]);

  async function loadRelated() {
    try {
      const res = await fetch(`/api/v1/facts/${factId}/related`);
      const data = await res.json();
      setRelated(data.related || []);
    } catch (err: unknown) {
      console.error('Error loading relationships:', err);
    } finally {
      setLoading(false);
    }
  }

  if (loading) return <div>Loading relationships...</div>;

  return (
    <div className="relationships">
      <h3>🔗 Related Facts ({related.length})</h3>
      {related.length === 0 ? (
        <p>No relationships yet</p>
      ) : (
        <div className="relationship-list">
          {related.map(rel => (
            <div key={rel.relationship_id} className="relationship-item">
              <div className="rel-type" style={{opacity: rel.strength}}>
                {rel.type.toUpperCase()} {rel.direction === 'incoming' ? '←' : '→'}
              </div>
              <div className="rel-fact">
                <strong>{rel.fact?.entity_id}</strong>: {rel.fact?.property}
                <span className="rel-strength">Strength: {(rel.strength * 100).toFixed(0)}%</span>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// ============ COMMENTS COMPONENT ============

interface Comment {
  id: string;
  fact_id: string;
  user_id: string;
  text: string;
  created_at: string;
  updated_at: string;
}

export function CommentsPanel({ factId }: { factId: string }) {
  const { token } = useAuth();
  const [comments, setComments] = useState<Comment[]>([]);
  const [newComment, setNewComment] = useState('');
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    loadComments();
  }, [factId]);

  async function loadComments() {
    try {
      const res = await fetch(`/api/v1/facts/${factId}/comments`);
      const data = await res.json();
      setComments(data.comments || []);
    } catch (err: unknown) {
      console.error('Error loading comments:', err);
    } finally {
      setLoading(false);
    }
  }

  async function handleAddComment(e: React.FormEvent) {
    e.preventDefault();
    try {
      const res = await fetch('/api/v1/comments', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${token}`
        },
        body: JSON.stringify({ fact_id: factId, text: newComment })
      });
      if (res.ok) {
        setNewComment('');
        await loadComments();
      }
    } catch (err: unknown) {
      const errMsg = err instanceof Error ? err.message : 'Unknown error';
      alert('Error adding comment: ' + errMsg);
    }
  }

  if (loading) return <div>Loading comments...</div>;

  return (
    <div className="comments-panel">
      <h3>💬 Comments ({comments.length})</h3>

      <form onSubmit={handleAddComment} className="comment-form">
        <textarea
          placeholder="Add a comment..."
          value={newComment}
          onChange={(e) => setNewComment(e.target.value)}
          rows={3}
          className="comment-input"
        />
        <button type="submit" disabled={!newComment.trim()} className="comment-button">
          Post Comment
        </button>
      </form>

      <div className="comments-list">
        {comments.length === 0 ? (
          <p>No comments yet</p>
        ) : (
          comments.map(comment => (
            <div key={comment.id} className="comment-item">
              <div className="comment-header">
                <strong>{comment.user_id}</strong>
                <small>{new Date(comment.created_at).toLocaleString()}</small>
              </div>
              <p>{comment.text}</p>
            </div>
          ))
        )}
      </div>
    </div>
  );
}

// ============ EDIT SUGGESTIONS COMPONENT ============

interface EditSuggestion {
  id: string;
  fact_id: string;
  user_id: string;
  suggested_changes: Record<string, any>;
  rationale: string;
  status: 'pending' | 'approved' | 'rejected';
  created_at: string;
}

export function EditSuggestions({ factId }: { factId: string }) {
  const { token, hasRole } = useAuth();
  const [suggestions, setSuggestions] = useState<EditSuggestion[]>([]);
  const [showForm, setShowForm] = useState(false);
  const [changes, setChanges] = useState({ entity_id: '', property: '', value: '', confidence: 0.8 });
  const [rationale, setRationale] = useState('');

  useEffect(() => {
    loadSuggestions();
  }, [factId]);

  async function loadSuggestions() {
    try {
      const res = await fetch(`/api/v1/suggestions?fact_id=${factId}`);
      const data = await res.json();
      setSuggestions(data.suggestions || []);
    } catch (err: unknown) {
      console.error('Error loading suggestions:', err);
    }
  }

  async function handleProposeSuggestion(e: React.FormEvent) {
    e.preventDefault();
    try {
      const res = await fetch('/api/v1/suggestions', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${token}`
        },
        body: JSON.stringify({
          fact_id: factId,
          suggested_changes: changes,
          rationale
        })
      });
      if (res.ok) {
        setShowForm(false);
        setChanges({ entity_id: '', property: '', value: '', confidence: 0.8 });
        setRationale('');
        await loadSuggestions();
      }
    } catch (err: unknown) {
      const errMsg = err instanceof Error ? err.message : 'Unknown error';
      alert('Error proposing edit: ' + errMsg);
    }
  }

  async function handleReviewSuggestion(suggestionId: string, approved: boolean) {
    try {
      const res = await fetch(`/api/v1/suggestions/${suggestionId}`, {
        method: 'PUT',
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${token}`
        },
        body: JSON.stringify({ approved })
      });
      if (res.ok) {
        await loadSuggestions();
      }
    } catch (err: unknown) {
      const errMsg = err instanceof Error ? err.message : 'Unknown error';
      alert('Error reviewing suggestion: ' + errMsg);
    }
  }

  return (
    <div className="suggestions">
      <h3>✏️ Edit Suggestions</h3>

      {!showForm && (
        <button onClick={() => setShowForm(true)} className="propose-button">
          Propose Edit
        </button>
      )}

      {showForm && (
        <form onSubmit={handleProposeSuggestion} className="suggestion-form">
          <input
            type="text"
            placeholder="New entity ID (optional)"
            value={changes.entity_id}
            onChange={(e) => setChanges({...changes, entity_id: e.target.value})}
          />
          <input
            type="text"
            placeholder="New property (optional)"
            value={changes.property}
            onChange={(e) => setChanges({...changes, property: e.target.value})}
          />
          <input
            type="text"
            placeholder="New value (optional)"
            value={changes.value}
            onChange={(e) => setChanges({...changes, value: e.target.value})}
          />
          <textarea
            placeholder="Rationale for the change..."
            value={rationale}
            onChange={(e) => setRationale(e.target.value)}
            rows={3}
          />
          <div className="form-buttons">
            <button type="submit" className="submit-button">Submit Suggestion</button>
            <button type="button" onClick={() => setShowForm(false)} className="cancel-button">
              Cancel
            </button>
          </div>
        </form>
      )}

      <div className="suggestions-list">
        {suggestions.length === 0 ? (
          <p>No edit suggestions</p>
        ) : (
          suggestions.map(suggestion => (
            <div key={suggestion.id} className={`suggestion-item ${suggestion.status}`}>
              <div className="suggestion-header">
                <strong>{suggestion.user_id}</strong>
                <span className={`status-badge ${suggestion.status}`}>{suggestion.status}</span>
              </div>
              <p><strong>Proposed changes:</strong></p>
              <pre>{JSON.stringify(suggestion.suggested_changes, null, 2)}</pre>
              {suggestion.rationale && <p><strong>Rationale:</strong> {suggestion.rationale}</p>}

              {hasRole('admin') && suggestion.status === 'pending' && (
                <div className="review-buttons">
                  <button onClick={() => handleReviewSuggestion(suggestion.id, true)} className="approve-btn">
                    ✓ Approve
                  </button>
                  <button onClick={() => handleReviewSuggestion(suggestion.id, false)} className="reject-btn">
                    ✗ Reject
                  </button>
                </div>
              )}
            </div>
          ))
        )}
      </div>
    </div>
  );
}

// ============ IMPORT/EXPORT COMPONENT ============

export function ImportExport() {
  const { token, hasRole } = useAuth();
  const [loading, setLoading] = useState(false);
  const [importData, setImportData] = useState('');
  const [importFormat, setImportFormat] = useState('json');

  async function handleExport(format: 'json' | 'csv') {
    setLoading(true);
    try {
      const endpoint = format === 'json' ? '/api/v1/export/json' : '/api/v1/export/csv';
      const res = await fetch(endpoint);
      const data = await res.text();

      const filename = format === 'json' ? 'facts.json' : 'facts.csv';
      const blob = new Blob([data], { type: format === 'json' ? 'application/json' : 'text/csv' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = filename;
      a.click();
    } catch (err: unknown) {
      const errMsg = err instanceof Error ? err.message : 'Unknown error';
      alert('Export failed: ' + errMsg);
    } finally {
      setLoading(false);
    }
  }

  async function handleImport() {
    if (!hasRole('editor')) {
      alert('Editor access required to import');
      return;
    }

    setLoading(true);
    try {
      const data = importFormat === 'json' ? JSON.parse(importData) : importData;

      const res = await fetch('/api/v1/import', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${token}`
        },
        body: JSON.stringify({ data })
      });

      const result = await res.json();
      if (result.success) {
        alert(`Successfully imported ${result.imported} facts`);
        setImportData('');
      } else {
        alert('Import failed: ' + result.error);
      }
    } catch (err: unknown) {
      const errMsg = err instanceof Error ? err.message : 'Unknown error';
      alert('Import error: ' + errMsg);
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="import-export">
      <h2>📤 Import/Export</h2>

      <div className="export-section">
        <h3>Export Facts</h3>
        <button onClick={() => handleExport('json')} disabled={loading} className="export-button">
          📥 Export as JSON
        </button>
        <button onClick={() => handleExport('csv')} disabled={loading} className="export-button">
          📊 Export as CSV
        </button>
      </div>

      {hasRole('editor') && (
        <div className="import-section">
          <h3>Import Facts</h3>
          <select value={importFormat} onChange={(e) => setImportFormat(e.target.value)} className="format-select">
            <option value="json">JSON Format</option>
            <option value="csv">CSV Format</option>
          </select>
          <textarea
            placeholder="Paste your JSON or CSV data here..."
            value={importData}
            onChange={(e) => setImportData(e.target.value)}
            rows={6}
            className="import-textarea"
          />
          <button onClick={handleImport} disabled={loading || !importData.trim()} className="import-button">
            {loading ? '⏳ Importing...' : '📤 Import'}
          </button>
        </div>
      )}
    </div>
  );
}

// ============ ANALYTICS DASHBOARD ============

interface AnalyticsStats {
  total_facts: number;
  total_relationships: number;
  total_comments: number;
  avg_confidence: number;
  entities_count: number;
  properties_count: number;
  top_entities: Array<{ entity_id: string; count: number }>;
  confidence_distribution: Array<{ level: string; count: number }>;
}

export function AnalyticsDashboard() {
  const [stats, setStats] = useState<AnalyticsStats | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    loadAnalytics();
  }, []);

  async function loadAnalytics() {
    try {
      const res = await fetch('/api/v1/analytics');
      const data = await res.json();
      setStats(data);
    } catch (err: unknown) {
      console.error('Error loading analytics:', err);
    } finally {
      setLoading(false);
    }
  }

  if (loading) return <div>Loading analytics...</div>;
  if (!stats) return <div>No analytics available</div>;

  return (
    <div className="analytics-dashboard">
      <h2>📊 Analytics Dashboard</h2>

      <div className="stats-grid">
        <div className="stat-card">
          <h4>Total Facts</h4>
          <p className="stat-value">{stats.total_facts}</p>
        </div>
        <div className="stat-card">
          <h4>Relationships</h4>
          <p className="stat-value">{stats.total_relationships}</p>
        </div>
        <div className="stat-card">
          <h4>Comments</h4>
          <p className="stat-value">{stats.total_comments}</p>
        </div>
        <div className="stat-card">
          <h4>Avg Confidence</h4>
          <p className="stat-value">{(stats.avg_confidence * 100).toFixed(1)}%</p>
        </div>
        <div className="stat-card">
          <h4>Entities</h4>
          <p className="stat-value">{stats.entities_count}</p>
        </div>
        <div className="stat-card">
          <h4>Properties</h4>
          <p className="stat-value">{stats.properties_count}</p>
        </div>
      </div>

      {stats.top_entities && (
        <div className="top-entities">
          <h3>🏆 Top Entities</h3>
          <ol>
            {stats.top_entities.map((entity, idx) => (
              <li key={idx}>{entity.entity_id} ({entity.count} facts)</li>
            ))}
          </ol>
        </div>
      )}

      {stats.confidence_distribution && (
        <div className="confidence-dist">
          <h3>📈 Confidence Distribution</h3>
          {stats.confidence_distribution.map((dist, idx) => (
            <div key={idx} className="dist-item">
              <span>{dist.level}</span>
              <div className="bar" style={{width: `${(dist.count / stats.total_facts) * 100}%`}}>
                {dist.count}
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
