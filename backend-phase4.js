/**
 * Abrial Phase 4: Advanced Features
 * - Advanced Search & Filtering
 * - Fact Relationships
 * - Comments & Collaboration
 * - Edit Suggestions
 * - Import/Export
 * - Analytics
 */

const Database = require('better-sqlite3');
const path = require('path');
const { v4: uuidv4 } = require('uuid');

const dbPath = path.join(__dirname, 'backend', 'abrial.db');
const db = new Database(dbPath);
db.pragma('foreign_keys = ON');

// ============ ADVANCED SEARCH & FILTERING ============

/**
 * Advanced search with filters
 */
function advancedSearch(query, filters = {}) {
  let sql = `
    SELECT id, kb_id, entity_id, property, value, confidence, created_at, updated_at
    FROM facts WHERE 1=1
  `;
  const params = [];

  // Full-text search
  if (query && query.trim()) {
    sql += ` AND (
      LOWER(entity_id) LIKE ? OR
      LOWER(property) LIKE ? OR
      LOWER(value) LIKE ?
    )`;
    const searchPattern = `%${query.toLowerCase()}%`;
    params.push(searchPattern, searchPattern, searchPattern);
  }

  // Filter by entity
  if (filters.entity) {
    sql += ` AND LOWER(entity_id) LIKE ?`;
    params.push(`%${filters.entity.toLowerCase()}%`);
  }

  // Filter by property
  if (filters.property) {
    sql += ` AND LOWER(property) LIKE ?`;
    params.push(`%${filters.property.toLowerCase()}%`);
  }

  // Filter by confidence range
  if (filters.minConfidence !== undefined) {
    sql += ` AND confidence >= ?`;
    params.push(filters.minConfidence);
  }
  if (filters.maxConfidence !== undefined) {
    sql += ` AND confidence <= ?`;
    params.push(filters.maxConfidence);
  }

  // Filter by date range
  if (filters.fromDate) {
    sql += ` AND created_at >= ?`;
    params.push(filters.fromDate);
  }
  if (filters.toDate) {
    sql += ` AND created_at <= ?`;
    params.push(filters.toDate);
  }

  // Order and limit
  sql += ` ORDER BY confidence DESC LIMIT ?`;
  params.push(filters.limit || 50);

  const stmt = db.prepare(sql);
  const results = stmt.all(...params);

  return results.map(r => ({
    ...r,
    value: JSON.parse(r.value)
  }));
}

/**
 * Save search to history
 */
function saveSearchHistory(userId, query, filters, resultCount) {
  const id = `search-${uuidv4()}`;
  db.prepare(`
    INSERT INTO search_history (id, user_id, query, filters, result_count)
    VALUES (?, ?, ?, ?, ?)
  `).run(id, userId, query, JSON.stringify(filters), resultCount);
  return id;
}

/**
 * Get search history for user
 */
function getSearchHistory(userId, limit = 20) {
  const searches = db.prepare(`
    SELECT * FROM search_history
    WHERE user_id = ?
    ORDER BY timestamp DESC
    LIMIT ?
  `).all(userId, limit);

  return searches.map(s => ({
    ...s,
    filters: JSON.parse(s.filters || '{}')
  }));
}

// ============ FACT RELATIONSHIPS ============

/**
 * Create relationship between facts
 */
function createRelationship(sourceFact, targetFact, relationType, strength = 0.8) {
  const id = `rel-${uuidv4()}`;
  db.prepare(`
    INSERT INTO relationships (id, source_id, target_id, type, strength)
    VALUES (?, ?, ?, ?, ?)
  `).run(id, sourceFact, targetFact, relationType, strength);
  return id;
}

/**
 * Get related facts
 */
function getRelatedFacts(factId) {
  const relationships = db.prepare(`
    SELECT id, source_id, target_id, type, strength, metadata
    FROM relationships
    WHERE source_id = ? OR target_id = ?
    ORDER BY strength DESC
  `).all(factId, factId);

  return relationships.map(rel => {
    const relatedId = rel.source_id === factId ? rel.target_id : rel.source_id;
    const fact = db.prepare('SELECT * FROM facts WHERE id = ?').get(relatedId);

    return {
      relationship_id: rel.id,
      fact_id: relatedId,
      type: rel.type,
      strength: rel.strength,
      direction: rel.source_id === factId ? 'outgoing' : 'incoming',
      fact: fact ? { ...fact, value: JSON.parse(fact.value) } : null
    };
  });
}

/**
 * Delete relationship
 */
function deleteRelationship(relationshipId) {
  db.prepare('DELETE FROM relationships WHERE id = ?').run(relationshipId);
}

// ============ COMMENTS & COLLABORATION ============

/**
 * Add comment to fact
 */
function addComment(factId, userId, text) {
  const id = `comment-${uuidv4()}`;
  db.prepare(`
    INSERT INTO comments (id, fact_id, user_id, text)
    VALUES (?, ?, ?, ?)
  `).run(id, factId, userId, text);
  return id;
}

/**
 * Get comments for fact
 */
function getComments(factId) {
  const comments = db.prepare(`
    SELECT id, fact_id, user_id, text, created_at, updated_at
    FROM comments
    WHERE fact_id = ?
    ORDER BY created_at DESC
  `).all(factId);

  return comments;
}

/**
 * Update comment
 */
function updateComment(commentId, newText) {
  db.prepare(`
    UPDATE comments SET text = ?, updated_at = CURRENT_TIMESTAMP
    WHERE id = ?
  `).run(newText, commentId);
}

/**
 * Delete comment
 */
function deleteComment(commentId) {
  db.prepare('DELETE FROM comments WHERE id = ?').run(commentId);
}

// ============ EDIT SUGGESTIONS ============

/**
 * Propose fact edit
 */
function proposeFactEdit(factId, userId, suggestedChanges, rationale = '') {
  const id = `suggestion-${uuidv4()}`;
  db.prepare(`
    INSERT INTO edit_suggestions (id, fact_id, user_id, suggested_changes, rationale, status)
    VALUES (?, ?, ?, ?, ?, 'pending')
  `).run(id, factId, userId, JSON.stringify(suggestedChanges), rationale);
  return id;
}

/**
 * Get edit suggestions
 */
function getEditSuggestions(factId = null, status = null) {
  let sql = 'SELECT * FROM edit_suggestions WHERE 1=1';
  const params = [];

  if (factId) {
    sql += ' AND fact_id = ?';
    params.push(factId);
  }

  if (status) {
    sql += ' AND status = ?';
    params.push(status);
  }

  sql += ' ORDER BY created_at DESC';

  const suggestions = db.prepare(sql).all(...params);
  return suggestions.map(s => ({
    ...s,
    suggested_changes: JSON.parse(s.suggested_changes)
  }));
}

/**
 * Approve/reject suggestion
 */
function reviewSuggestion(suggestionId, approved, reviewedBy) {
  const status = approved ? 'approved' : 'rejected';
  db.prepare(`
    UPDATE edit_suggestions
    SET status = ?, reviewed_at = CURRENT_TIMESTAMP, reviewed_by = ?
    WHERE id = ?
  `).run(status, reviewedBy, suggestionId);

  if (approved) {
    const suggestion = db.prepare('SELECT * FROM edit_suggestions WHERE id = ?').get(suggestionId);
    const changes = JSON.parse(suggestion.suggested_changes);

    // Apply changes to fact
    if (changes.entity_id || changes.property || changes.value || changes.confidence) {
      const updateFields = [];
      const updateValues = [];

      if (changes.entity_id) {
        updateFields.push('entity_id = ?');
        updateValues.push(changes.entity_id);
      }
      if (changes.property) {
        updateFields.push('property = ?');
        updateValues.push(changes.property);
      }
      if (changes.value !== undefined) {
        updateFields.push('value = ?');
        updateValues.push(JSON.stringify(changes.value));
      }
      if (changes.confidence) {
        updateFields.push('confidence = ?');
        updateValues.push(changes.confidence);
      }

      updateFields.push('updated_at = CURRENT_TIMESTAMP');
      updateValues.push(suggestion.fact_id);

      const sql = `UPDATE facts SET ${updateFields.join(', ')} WHERE id = ?`;
      db.prepare(sql).run(...updateValues);

      // Log to edit history
      recordEdit(suggestion.fact_id, suggestion.user_id, 'suggestion_applied', changes);
    }
  }
}

/**
 * Record edit in history
 */
function recordEdit(factId, userId, changeType, changes) {
  const id = `edit-${uuidv4()}`;
  db.prepare(`
    INSERT INTO edit_history (id, fact_id, user_id, change_type, old_value, new_value)
    VALUES (?, ?, ?, ?, ?, ?)
  `).run(
    id,
    factId,
    userId,
    changeType,
    changes.old ? JSON.stringify(changes.old) : null,
    changes.new ? JSON.stringify(changes.new) : null
  );
  return id;
}

/**
 * Get edit history
 */
function getEditHistory(factId) {
  const history = db.prepare(`
    SELECT id, fact_id, user_id, change_type, old_value, new_value, timestamp
    FROM edit_history
    WHERE fact_id = ?
    ORDER BY timestamp DESC
  `).all(factId);

  return history.map(h => ({
    ...h,
    old_value: h.old_value ? JSON.parse(h.old_value) : null,
    new_value: h.new_value ? JSON.parse(h.new_value) : null
  }));
}

// ============ IMPORT/EXPORT ============

/**
 * Export facts to JSON
 */
function exportFactsJSON(filters = {}) {
  const facts = advancedSearch('', filters);
  return {
    format: 'json',
    version: '1.0',
    exported_at: new Date().toISOString(),
    count: facts.length,
    facts: facts
  };
}

/**
 * Export facts to CSV
 */
function exportFactsCSV(filters = {}) {
  const facts = advancedSearch('', filters);

  let csv = 'ID,Entity,Property,Value,Confidence,Created,Updated\n';
  facts.forEach(f => {
    const value = typeof f.value === 'string' ? f.value : JSON.stringify(f.value);
    csv += `"${f.id}","${f.entity_id}","${f.property}","${value.replace(/"/g, '""')}",${f.confidence},"${f.created_at}","${f.updated_at}"\n`;
  });

  return csv;
}

/**
 * Import facts from JSON
 */
function importFactsJSON(jsonData, userId) {
  const jobId = `import-${uuidv4()}`;

  try {
    const data = typeof jsonData === 'string' ? JSON.parse(jsonData) : jsonData;
    const facts = data.facts || [];

    let imported = 0;
    facts.forEach(fact => {
      const id = `fact-${uuidv4()}`;
      db.prepare(`
        INSERT INTO facts (id, kb_id, entity_id, property, value, confidence)
        VALUES (?, ?, ?, ?, ?, ?)
      `).run(
        id,
        fact.kb_id || 'kb-001',
        fact.entity_id,
        fact.property,
        JSON.stringify(fact.value),
        fact.confidence || 0.8
      );
      imported++;
    });

    // Log import job
    db.prepare(`
      UPDATE import_export_jobs
      SET status = 'completed', record_count = ?, completed_at = CURRENT_TIMESTAMP
      WHERE id = ?
    `).run(imported, jobId);

    return { jobId, imported, success: true };
  } catch (error) {
    db.prepare(`
      UPDATE import_export_jobs
      SET status = 'failed', error_message = ?, completed_at = CURRENT_TIMESTAMP
      WHERE id = ?
    `).run(error.message, jobId);

    return { jobId, success: false, error: error.message };
  }
}

// ============ ANALYTICS ============

/**
 * Calculate analytics snapshot
 */
function calculateAnalytics() {
  const stats = {
    total_facts: db.prepare('SELECT COUNT(*) as count FROM facts').get().count,
    total_relationships: db.prepare('SELECT COUNT(*) as count FROM relationships').get().count,
    total_comments: db.prepare('SELECT COUNT(*) as count FROM comments').get().count,
    avg_confidence: db.prepare('SELECT AVG(confidence) as avg FROM facts').get().avg || 0,
    entities_count: db.prepare('SELECT COUNT(DISTINCT entity_id) as count FROM facts').get().count,
    properties_count: db.prepare('SELECT COUNT(DISTINCT property) as count FROM facts').get().count,
    top_entities: db.prepare(`
      SELECT entity_id, COUNT(*) as count
      FROM facts
      GROUP BY entity_id
      ORDER BY count DESC
      LIMIT 10
    `).all(),
    confidence_distribution: db.prepare(`
      SELECT
        CASE
          WHEN confidence >= 0.9 THEN 'High (0.9+)'
          WHEN confidence >= 0.7 THEN 'Medium (0.7-0.9)'
          ELSE 'Low (<0.7)'
        END as level,
        COUNT(*) as count
      FROM facts
      GROUP BY level
    `).all()
  };

  return stats;
}

/**
 * Get analytics
 */
function getAnalytics() {
  return calculateAnalytics();
}

// ============ EXPORTS ============

module.exports = {
  // Search & Filtering
  advancedSearch,
  saveSearchHistory,
  getSearchHistory,

  // Relationships
  createRelationship,
  getRelatedFacts,
  deleteRelationship,

  // Comments
  addComment,
  getComments,
  updateComment,
  deleteComment,

  // Edit Suggestions
  proposeFactEdit,
  getEditSuggestions,
  reviewSuggestion,
  recordEdit,
  getEditHistory,

  // Import/Export
  exportFactsJSON,
  exportFactsCSV,
  importFactsJSON,

  // Analytics
  calculateAnalytics,
  getAnalytics,

  // Database
  db
};
