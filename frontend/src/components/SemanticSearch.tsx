import React, { useState } from 'react';

interface SearchResult {
  id: string;
  entity_id: string;
  property: string;
  value: any;
  confidence: number;
}

const SemanticSearch: React.FC = () => {
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<SearchResult[]>([]);
  const [isLoading, setIsLoading] = useState(false);

  const handleSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!query.trim()) return;

    setIsLoading(true);
    try {
      // In a real app, this would call the backend
      // For now, return mock results
      const mockResults: SearchResult[] = [
        {
          id: '1',
          entity_id: 'AI',
          property: 'requires_explainability',
          value: true,
          confidence: 0.95,
        },
        {
          id: '2',
          entity_id: 'Semantic_Knowledge',
          property: 'improves_transparency',
          value: true,
          confidence: 0.87,
        },
      ];
      setResults(mockResults);
    } finally {
      setIsLoading(false);
    }
  };

  return (
    <div className="semantic-search">
      <h2>Semantic Search</h2>
      <form onSubmit={handleSearch} className="search-form">
        <input
          type="text"
          value={query}
          onChange={e => setQuery(e.target.value)}
          placeholder="Search by meaning... (e.g., 'transparent AI', 'explainability')"
          className="search-input"
        />
        <button type="submit" disabled={isLoading}>
          {isLoading ? 'Searching...' : 'Search'}
        </button>
      </form>

      {results.length > 0 && (
        <div className="search-results">
          <p className="result-count">Found {results.length} results</p>
          {results.map(result => (
            <div key={result.id} className="result-card">
              <div className="result-header">
                <h3>{result.entity_id}</h3>
                <span className="confidence" title={`${(result.confidence * 100).toFixed(0)}% confidence`}>
                  {(result.confidence * 100).toFixed(0)}%
                </span>
              </div>
              <div className="result-content">
                <p><strong>Property:</strong> {result.property}</p>
                <p><strong>Value:</strong> {JSON.stringify(result.value)}</p>
              </div>
              <div className="result-provenance">
                <button className="btn-secondary">Show Provenance (5 Levels)</button>
              </div>
            </div>
          ))}
        </div>
      )}

      {query && results.length === 0 && !isLoading && (
        <div className="no-results">
          <p>No results found for "{query}"</p>
        </div>
      )}
    </div>
  );
};

export default SemanticSearch;
