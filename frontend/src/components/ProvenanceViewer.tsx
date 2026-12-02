import React, { useEffect, useState } from 'react';
import './ProvenanceViewer.css';

interface ProvenanceRecord {
  level: number;
  title: string;
  explanation: string;
  source: string;
  timestamp: string;
}

interface ProvenanceViewerProps {
  factId: string;
}

const PROVENANCE_LEVELS: Record<number, { icon: string; title: string; description: string }> = {
  1: {
    icon: '👔',
    title: 'Executive Summary',
    description: 'High-level business impact and strategic importance'
  },
  2: {
    icon: '🎯',
    title: 'CEO View',
    description: 'Organization-wide implications and priorities'
  },
  3: {
    icon: '📊',
    title: 'Manager Perspective',
    description: 'Team-level impact and operational details'
  },
  4: {
    icon: '⚙️',
    title: 'Technical Details',
    description: 'Implementation specifics and technical requirements'
  },
  5: {
    icon: '✓',
    title: 'Audit Trail',
    description: 'Verification, validation, and compliance records'
  }
};

export const ProvenanceViewer: React.FC<ProvenanceViewerProps> = ({ factId }) => {
  const [provenance, setProvenance] = useState<ProvenanceRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const fetchProvenance = async () => {
      try {
        setLoading(true);
        const response = await fetch(`/api/v1/facts/${factId}`);

        if (!response.ok) {
          throw new Error('Failed to fetch provenance');
        }

        const data = await response.json();

        // Convert provenance_chain to our format
        const enhanced = data.provenance_chain?.map((p: any) => ({
          ...p,
          ...PROVENANCE_LEVELS[p.level]
        })) || [];

        setProvenance(enhanced);
        setError(null);
      } catch (err) {
        const message = err instanceof Error ? err.message : 'Error loading provenance';
        setError(message);
        console.error('Provenance fetch error:', err);
      } finally {
        setLoading(false);
      }
    };

    if (factId) {
      fetchProvenance();
    }
  }, [factId]);

  if (loading) {
    return (
      <div className="provenance-viewer">
        <div className="provenance-loading">
          <p>⏳ Loading provenance chain...</p>
        </div>
      </div>
    );
  }

  if (error) {
    return (
      <div className="provenance-viewer">
        <div className="provenance-error">
          <p>❌ {error}</p>
        </div>
      </div>
    );
  }

  return (
    <div className="provenance-viewer">
      <div className="provenance-header">
        <h3>📋 Provenance Chain (5 Levels)</h3>
        <p>Transparency through organizational hierarchy</p>
      </div>

      {provenance.length === 0 ? (
        <div className="provenance-empty">
          <p>No provenance data available</p>
        </div>
      ) : (
        <div className="provenance-chain">
          {[1, 2, 3, 4, 5].map(level => {
            const record = provenance.find(p => p.level === level);
            const levelInfo = PROVENANCE_LEVELS[level];

            return (
              <div key={level} className={`provenance-level ${record ? 'has-data' : 'no-data'}`}>
                <div className="level-header">
                  <span className="level-icon">{levelInfo.icon}</span>
                  <div className="level-info">
                    <h4 className="level-title">{levelInfo.title}</h4>
                    <p className="level-description">{levelInfo.description}</p>
                  </div>
                </div>

                {record ? (
                  <div className="level-content">
                    <div className="explanation">
                      <p>{record.explanation}</p>
                    </div>
                    <div className="meta">
                      <div className="source">
                        <strong>📌 Source:</strong> {record.source}
                      </div>
                      <div className="timestamp">
                        <strong>🕒 Recorded:</strong> {new Date(record.timestamp).toLocaleString()}
                      </div>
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
