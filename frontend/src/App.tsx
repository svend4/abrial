import { useEffect, useState } from 'react';
import { BrowserRouter as Router, Routes, Route } from 'react-router-dom';
import './App.css';
import { AuthProvider, useAuth } from './context/AuthContext';
import { LoginForm } from './components/LoginForm';
import { ProvenanceViewer } from './components/ProvenanceViewer';
import { FactEditor } from './components/FactEditor';
import KnowledgeGraph from './components/KnowledgeGraph';
import SemanticSearch from './components/SemanticSearch';
import FactList from './components/FactList';
import { AdvancedSearch, ImportExport, AnalyticsDashboard } from './components/Phase4Components';
import './components/Phase4Components.css';

function AppContent() {
  const { user, logout, isAuthenticated } = useAuth();
  const [healthStatus, setHealthStatus] = useState<string>('Loading...');

  useEffect(() => {
    // Check API health
    fetch('/api/v2/health')
      .then(r => r.json())
      .then(data => setHealthStatus(data.status))
      .catch(() => setHealthStatus('Offline'));
  }, []);

  if (!isAuthenticated) {
    return <LoginForm />;
  }

  return (
    <Router>
      <div className="app">
        <header className="app-header">
          <h1>🚀 Abrial - Semantic Knowledge Engine (Phase 3 + 4)</h1>
          <div className="header-right">
            <div className="status">
              <span className={`indicator ${healthStatus === 'healthy' ? 'green' : 'red'}`} />
              API: {healthStatus}
            </div>
            <div className="user-info">
              👤 {user?.email} ({user?.roles?.join(', ')})
            </div>
            <button onClick={logout} className="logout-btn">
              🔓 Logout
            </button>
          </div>
        </header>

        <nav className="app-nav">
          <a href="/">Dashboard</a>
          <a href="/graph">Graph</a>
          <a href="/search">Search</a>
          <a href="/facts">Facts</a>
          <a href="/editor">Editor</a>
          <a href="/provenance">Provenance</a>
          <a href="/advanced-search">Advanced Search</a>
          <a href="/import-export">Import/Export</a>
          <a href="/analytics">Analytics</a>
        </nav>

        <main className="app-main">
          <Routes>
            <Route path="/" element={<Dashboard />} />
            <Route path="/graph" element={<KnowledgeGraph kbId="" />} />
            <Route path="/search" element={<SemanticSearch />} />
            <Route path="/facts" element={<FactList />} />
            <Route path="/editor" element={<FactEditorPage />} />
            <Route path="/provenance" element={<ProvenancePage />} />
            <Route path="/advanced-search" element={<AdvancedSearchPage />} />
            <Route path="/import-export" element={<ImportExportPage />} />
            <Route path="/analytics" element={<AnalyticsPage />} />
          </Routes>
        </main>
      </div>
    </Router>
  );
}

function FactEditorPage() {
  const [selectedFact, setSelectedFact] = useState<string | undefined>();
  const [message, setMessage] = useState('');

  return (
    <div className="page">
      <h2>✏️ Fact Editor</h2>
      <FactEditor
        factId={selectedFact}
        onSave={() => {
          setMessage(`✅ Fact ${selectedFact ? 'updated' : 'created'} successfully!`);
          setSelectedFact(undefined);
          setTimeout(() => setMessage(''), 3000);
        }}
        onCancel={() => setSelectedFact(undefined)}
      />
      {message && <div className="success-message">{message}</div>}
    </div>
  );
}

function ProvenancePage() {
  const [factId, setFactId] = useState('fact-001');

  return (
    <div className="page">
      <h2>📋 Provenance Viewer</h2>
      <div className="fact-selector">
        <label htmlFor="fact-id">Fact ID:</label>
        <input
          id="fact-id"
          type="text"
          value={factId}
          onChange={(e) => setFactId(e.target.value)}
          placeholder="e.g., fact-001"
        />
      </div>
      <ProvenanceViewer factId={factId} />
    </div>
  );
}

function App() {
  return (
    <AuthProvider>
      <AppContent />
    </AuthProvider>
  );
}

function AdvancedSearchPage() {
  return (
    <div className="page">
      <AdvancedSearch />
    </div>
  );
}

function ImportExportPage() {
  return (
    <div className="page">
      <ImportExport />
    </div>
  );
}

function AnalyticsPage() {
  return (
    <div className="page">
      <AnalyticsDashboard />
    </div>
  );
}

function Dashboard() {
  return (
    <div className="dashboard">
      <h2>Welcome to Abrial</h2>
      <p>Transparent Semantic Knowledge Engine</p>
      <div className="features">
        <div className="feature">
          <h3>📊 Graph Visualization</h3>
          <p>Interactive knowledge graph with D3.js</p>
        </div>
        <div className="feature">
          <h3>🔍 Semantic Search</h3>
          <p>Find facts by meaning, not keywords</p>
        </div>
        <div className="feature">
          <h3>📋 Fact Management</h3>
          <p>CRUD operations for semantic facts</p>
        </div>
        <div className="feature">
          <h3>🔗 P2P Sync</h3>
          <p>Distributed collaboration like Google Docs</p>
        </div>
        <div className="feature">
          <h3>⚡ Phase 4 Features</h3>
          <p>Advanced search, relationships, comments, import/export, analytics</p>
        </div>
      </div>
    </div>
  );
}

export default App;
