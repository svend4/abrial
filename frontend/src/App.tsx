import React, { useEffect, useState } from 'react';
import { BrowserRouter as Router, Routes, Route } from 'react-router-dom';
import './App.css';
import KnowledgeGraph from './components/KnowledgeGraph';
import SemanticSearch from './components/SemanticSearch';
import FactList from './components/FactList';

function App() {
  const [healthStatus, setHealthStatus] = useState<string>('Loading...');

  useEffect(() => {
    // Check API health
    fetch('http://localhost:8000/api/v1/health')
      .then(r => r.json())
      .then(data => setHealthStatus(data.status))
      .catch(() => setHealthStatus('Offline'));
  }, []);

  return (
    <Router>
      <div className="app">
        <header className="app-header">
          <h1>🚀 Abrial - Semantic Knowledge Engine</h1>
          <div className="status">
            <span className={`indicator ${healthStatus === 'healthy' ? 'green' : 'red'}`} />
            API: {healthStatus}
          </div>
        </header>

        <nav className="app-nav">
          <a href="/">Dashboard</a>
          <a href="/graph">Graph</a>
          <a href="/search">Search</a>
          <a href="/facts">Facts</a>
        </nav>

        <main className="app-main">
          <Routes>
            <Route path="/" element={<Dashboard />} />
            <Route path="/graph" element={<KnowledgeGraph kbId="" />} />
            <Route path="/search" element={<SemanticSearch />} />
            <Route path="/facts" element={<FactList />} />
          </Routes>
        </main>
      </div>
    </Router>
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
      </div>
    </div>
  );
}

export default App;
