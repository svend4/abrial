import React, { useState, useEffect } from 'react';
import './SemanticSearchUI.css';

interface SearchResult {
  id: string;
  entity_id: string;
  property: string;
  value: any;
  confidence: number;
  relevance: number;
}

export const SemanticSearchUI = () => {
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<SearchResult[]>([]);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [searchType, setSearchType] = useState<'semantic' | 'entity'>('semantic');

  // Fetch autocomplete suggestions
  useEffect(() => {
    if (query.length < 2) {
      setSuggestions([]);
      return;
    }

    const fetchSuggestions = async () => {
      try {
        const response = await fetch(
          `/api/v2/autocomplete?prefix=${encodeURIComponent(query)}&limit=5`
        );
        const data = await response.json();
        setSuggestions(data.suggestions);
      } catch (error) {
        console.error('Autocomplete error:', error);
      }
    };

    const timer = setTimeout(fetchSuggestions, 300);
    return () => clearTimeout(timer);
  }, [query]);

  // Perform search
  const handleSearch = async (searchQuery: string) => {
    if (!searchQuery.trim()) {
      setResults([]);
      return;
    }

    setLoading(true);
    try {
      const endpoint =
        searchType === 'semantic'
          ? `/api/v2/search?q=${encodeURIComponent(searchQuery)}&limit=20`
          : `/api/v2/search/entities?q=${encodeURIComponent(searchQuery)}&limit=20`;

      const response = await fetch(endpoint);
      const data = await response.json();
      setResults(data.results || []);
    } catch (error) {
      console.error('Search error:', error);
      setResults([]);
    } finally {
      setLoading(false);
    }
  };

  const handleKeyPress = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      handleSearch(query);
    }
  };

  const handleSuggestionClick = (suggestion: string) => {
    setQuery(suggestion);
    setSuggestions([]);
    handleSearch(suggestion);
  };

  return (
    <div className="semantic-search">
      <div className="search-header">
        <h2>🔍 Semantic Search</h2>
        <p>Find facts by meaning, not just keywords</p>
      </div>

      <div className="search-controls">
        <div className="search-input-wrapper">
          <input
            type="text"
            className="search-input"
            placeholder="Search for transparency, AI, trust, etc..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyPress={handleKeyPress}
            autoFocus
          />
          <button
            className="search-button"
            onClick={() => handleSearch(query)}
            disabled={loading}
          >
            {loading ? '⏳ Searching...' : '🔎 Search'}
          </button>
        </div>

        {suggestions.length > 0 && (
          <div className="suggestions">
            <p className="suggestions-label">Suggestions:</p>
            <div className="suggestion-items">
              {suggestions.map((suggestion, idx) => (
                <button
                  key={idx}
                  className="suggestion-item"
                  onClick={() => handleSuggestionClick(suggestion)}
                >
                  {suggestion}
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="search-type-selector">
          <label>
            <input
              type="radio"
              name="searchType"
              value="semantic"
              checked={searchType === 'semantic'}
              onChange={() => setSearchType('semantic')}
            />
            Semantic Search (Relevance-based)
          </label>
          <label>
            <input
              type="radio"
              name="searchType"
              value="entity"
              checked={searchType === 'entity'}
              onChange={() => setSearchType('entity')}
            />
            Entity Search (Name-based)
          </label>
        </div>
      </div>

      <div className="search-results">
        {results.length > 0 && (
          <div className="results-header">
            Found <strong>{results.length}</strong> results
            {searchType === 'semantic' && ' (sorted by relevance)'}
          </div>
        )}

        {results.length === 0 && !loading && query && (
          <div className="no-results">
            <p>No results found for "{query}"</p>
            <p className="hint">Try different keywords or search terms</p>
          </div>
        )}

        {loading && (
          <div className="loading">
            <p>🔍 Searching...</p>
          </div>
        )}

        {results.map((result, idx) => (
          <div key={result.id} className="result-card">
            <div className="result-index">{idx + 1}</div>
            <div className="result-content">
              <div className="result-entity">
                <span className="label">Entity:</span>
                <span className="value">{result.entity_id}</span>
              </div>
              <div className="result-property">
                <span className="label">Property:</span>
                <span className="value">{result.property}</span>
              </div>
              <div className="result-value">
                <span className="label">Value:</span>
                <span className="value">
                  {typeof result.value === 'object'
                    ? JSON.stringify(result.value)
                    : String(result.value)}
                </span>
              </div>
              <div className="result-scores">
                <div className="score confidence">
                  <span className="label">Confidence:</span>
                  <div className="score-bar">
                    <div
                      className="score-fill"
                      style={{
                        width: `${result.confidence * 100}%`,
                        backgroundColor: getConfidenceColor(result.confidence)
                      }}
                    />
                  </div>
                  <span className="value">{(result.confidence * 100).toFixed(0)}%</span>
                </div>
                {result.relevance && (
                  <div className="score relevance">
                    <span className="label">Relevance:</span>
                    <div className="score-bar">
                      <div
                        className="score-fill"
                        style={{
                          width: `${result.relevance * 100}%`,
                          backgroundColor: '#50E3C2'
                        }}
                      />
                    </div>
                    <span className="value">{(result.relevance * 100).toFixed(0)}%</span>
                  </div>
                )}
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
};

function getConfidenceColor(confidence: number): string {
  if (confidence >= 0.8) return '#2ecc71';
  if (confidence >= 0.6) return '#f39c12';
  return '#e74c3c';
}
