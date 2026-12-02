import React, { useEffect, useState } from 'react';

interface Fact {
  id: string;
  kb_id: string;
  entity_id: string;
  property: string;
  value: any;
  confidence: number;
  created_at: string;
}

const FactList: React.FC = () => {
  const [facts, setFacts] = useState<Fact[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    // Fetch facts from API
    const fetchFacts = async () => {
      try {
        const response = await fetch('http://localhost:8000/api/v1/facts');
        if (!response.ok) throw new Error('Failed to fetch facts');
        const data = await response.json();
        setFacts(data.facts || []);
      } catch (err) {
        setError(err instanceof Error ? err.message : 'Unknown error');
      } finally {
        setIsLoading(false);
      }
    };

    fetchFacts();
  }, []);

  if (isLoading) return <div className="loading">Loading facts...</div>;
  if (error) return <div className="error">Error: {error}</div>;

  return (
    <div className="fact-list">
      <h2>Facts</h2>
      <p className="fact-count">Total: {facts.length} facts</p>

      {facts.length > 0 ? (
        <table className="facts-table">
          <thead>
            <tr>
              <th>Entity</th>
              <th>Property</th>
              <th>Value</th>
              <th>Confidence</th>
              <th>Created</th>
            </tr>
          </thead>
          <tbody>
            {facts.map(fact => (
              <tr key={fact.id}>
                <td><code>{fact.entity_id}</code></td>
                <td>{fact.property}</td>
                <td><code>{JSON.stringify(fact.value).slice(0, 50)}...</code></td>
                <td>
                  <div className="confidence-bar">
                    <div
                      className="confidence-fill"
                      style={{ width: `${fact.confidence * 100}%` }}
                    />
                    <span>{(fact.confidence * 100).toFixed(0)}%</span>
                  </div>
                </td>
                <td>{new Date(fact.created_at).toLocaleDateString()}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <div className="empty-state">
          <p>No facts found. Create your first fact!</p>
        </div>
      )}
    </div>
  );
};

export default FactList;
