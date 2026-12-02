import React, { useState, useEffect } from 'react';
import { useAuth } from '../context/AuthContext';
import './FactEditor.css';

interface FactFormData {
  kb_id?: string;
  entity_id: string;
  property: string;
  value: any;
  confidence: number;
}

interface FactEditorProps {
  factId?: string;
  onSave: (fact: any) => void;
  onCancel: () => void;
}

export const FactEditor: React.FC<FactEditorProps> = ({ factId, onSave, onCancel }) => {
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
  const [valueType, setValueType] = useState('boolean');

  // Load existing fact if editing
  useEffect(() => {
    if (factId) {
      fetchFact();
    }
  }, [factId]);

  const fetchFact = async () => {
    if (!factId) return;
    try {
      const response = await fetch(`/api/v1/facts/${factId}`);
      if (!response.ok) throw new Error('Failed to load fact');

      const fact = await response.json();

      // Detect value type
      let type = 'boolean';
      if (typeof fact.value === 'string') type = 'string';
      else if (typeof fact.value === 'number') type = 'number';
      else if (typeof fact.value === 'object') type = 'json';

      setValueType(type);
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

  const handleValueChange = (val: string) => {
    try {
      let parsed = val;
      if (valueType === 'boolean') {
        parsed = val === 'true';
      } else if (valueType === 'number') {
        parsed = parseFloat(val);
      } else if (valueType === 'json') {
        parsed = JSON.parse(val);
      }
      setFormData({ ...formData, value: parsed });
    } catch (err) {
      setFormData({ ...formData, value: val });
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
        const data = await response.json();
        throw new Error(data.error || 'Save failed');
      }

      const saved = await response.json();
      onSave(saved);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Error saving fact');
    } finally {
      setLoading(false);
    }
  };

  if (!hasRole('editor')) {
    return (
      <div className="fact-editor-error">
        <p>🔒 You don't have permission to edit facts (editor role required)</p>
      </div>
    );
  }

  return (
    <div className="fact-editor">
      <div className="editor-header">
        <h3>{factId ? '✏️ Edit Fact' : '➕ Create New Fact'}</h3>
      </div>

      {error && <div className="editor-error">{error}</div>}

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
          <label>Value Type</label>
          <select
            value={valueType}
            onChange={(e) => {
              setValueType(e.target.value);
              handleValueChange(String(formData.value));
            }}
          >
            <option value="boolean">Boolean</option>
            <option value="string">String</option>
            <option value="number">Number</option>
            <option value="json">JSON</option>
          </select>
        </div>

        <div className="form-group">
          <label>Value *</label>
          {valueType === 'boolean' ? (
            <select
              value={String(formData.value)}
              onChange={(e) => handleValueChange(e.target.value)}
            >
              <option value="true">True</option>
              <option value="false">False</option>
            </select>
          ) : (
            <input
              type="text"
              value={JSON.stringify(formData.value)}
              onChange={(e) => handleValueChange(e.target.value)}
              placeholder="Enter value"
              required
            />
          )}
        </div>

        <div className="form-group">
          <label>Confidence (0-1) *</label>
          <div className="confidence-input">
            <input
              type="range"
              min="0"
              max="1"
              step="0.01"
              value={formData.confidence}
              onChange={(e) => setFormData({ ...formData, confidence: parseFloat(e.target.value) })}
            />
            <div className="confidence-display">
              {(formData.confidence * 100).toFixed(0)}%
            </div>
          </div>
        </div>

        <div className="form-actions">
          <button
            type="submit"
            disabled={loading}
            className="btn-primary"
          >
            {loading ? '💾 Saving...' : (factId ? '💾 Update Fact' : '➕ Create Fact')}
          </button>
          <button
            type="button"
            onClick={onCancel}
            className="btn-secondary"
            disabled={loading}
          >
            ✕ Cancel
          </button>
        </div>
      </form>
    </div>
  );
};
