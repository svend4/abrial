# Elasticsearch Integration Guide

Comprehensive guide for using Elasticsearch with the Abrial Semantic Engine.

## Quick Start

### Starting Elasticsearch

```bash
# Navigate to project directory
cd /c/xampp/htdocs/01/ab

# Start all services including Elasticsearch
docker-compose up -d

# Wait for Elasticsearch to be ready (5-10 seconds)
sleep 10

# Verify Elasticsearch is running
curl http://localhost:9200/_cluster/health
```

**Expected Output**:
```json
{
  "cluster_name": "docker-cluster",
  "status": "yellow",
  "timed_out": false,
  "number_of_nodes": 1,
  "number_of_data_nodes": 1,
  "active_primary_shards": 2,
  "active_shards": 2,
  "relocating_shards": 0,
  "initializing_shards": 0,
  "unassigned_shards": 0,
  "delayed_unassigned_shards": 0,
  "number_of_pending_tasks": 0,
  "number_of_in_flight_fetch": 0,
  "task_max_waiting_in_queue_millis": 0,
  "active_shards_percent_as_number": 100.0
}
```

## Available Indices

### Facts Index
Stores facts about entities with properties and values.

**Index Name**: `facts`

**Mapping**:
```json
{
  "properties": {
    "entity_id": {
      "type": "keyword"
    },
    "property": {
      "type": "keyword"
    },
    "value": {
      "type": "text",
      "analyzer": "default"
    },
    "confidence": {
      "type": "float"
    },
    "provenance": {
      "type": "text"
    },
    "kb_id": {
      "type": "keyword"
    },
    "content": {
      "type": "text",
      "analyzer": "default"
    },
    "timestamp": {
      "type": "date"
    }
  }
}
```

### KB (Knowledge Base) Index
Stores knowledge base metadata.

**Index Name**: `kb`

**Mapping**:
```json
{
  "properties": {
    "name": {
      "type": "text",
      "analyzer": "default"
    },
    "description": {
      "type": "text",
      "analyzer": "default"
    },
    "content": {
      "type": "text",
      "analyzer": "default"
    },
    "timestamp": {
      "type": "date"
    }
  }
}
```

## API Endpoints

### 1. Full-Text Search

**Endpoint**: `POST /api/v1/search`

**Request**:
```json
{
  "q": "search query",
  "kb_id": "optional uuid",
  "limit": 10
}
```

**Response**:
```json
{
  "query": "search query",
  "kb_id": "uuid",
  "limit": 10,
  "results": [
    {
      "id": "fact id",
      "entity_id": "entity name",
      "property": "property",
      "value": "value",
      "score": 2.5,
      "highlight": {
        "content": ["highlighted <em>text</em>"]
      }
    }
  ],
  "total_hits": 42,
  "search_time_ms": 15
}
```

**Examples**:
```bash
# Simple search
curl -X POST http://localhost:8000/api/v1/search \
  -H "Content-Type: application/json" \
  -d '{
    "q": "Einstein",
    "limit": 5
  }'

# Search within KB
curl -X POST http://localhost:8000/api/v1/search \
  -H "Content-Type: application/json" \
  -d '{
    "q": "relativity",
    "kb_id": "12345678-1234-1234-1234-123456789012",
    "limit": 20
  }'

# Multi-word search
curl -X POST http://localhost:8000/api/v1/search \
  -H "Content-Type: application/json" \
  -d '{
    "q": "Albert Einstein physics theory",
    "limit": 10
  }'
```

### 2. Semantic Search (Fuzzy Matching)

**Endpoint**: `POST /api/v1/search/semantic`

Performs fuzzy matching and handles typos/variations.

**Request**:
```json
{
  "query": "search term",
  "kb_id": "optional uuid",
  "limit": 10
}
```

**Examples**:
```bash
# Fuzzy match (handles typos)
curl -X POST http://localhost:8000/api/v1/search/semantic \
  -H "Content-Type: application/json" \
  -d '{
    "query": "relitivity",
    "limit": 10
  }'

# Natural language query
curl -X POST http://localhost:8000/api/v1/search/semantic \
  -H "Content-Type: application/json" \
  -d '{
    "query": "famous scientists discoveries",
    "limit": 10
  }'
```

### 3. Entity Search

**Endpoint**: `GET /api/v1/search/entity`

Search for all facts about a specific entity.

**Parameters**:
- `entity` (required): Entity name
- `kb_id` (optional): Knowledge base ID
- `limit` (optional): Result limit (default: 10)

**Examples**:
```bash
# Find all facts about Einstein
curl "http://localhost:8000/api/v1/search/entity?entity=Einstein&limit=10"

# Find facts in specific KB
curl "http://localhost:8000/api/v1/search/entity?entity=Einstein&kb_id=12345678-1234-1234-1234-123456789012&limit=20"

# Multiple results per entity
curl "http://localhost:8000/api/v1/search/entity?entity=Marie%20Curie&limit=50"
```

**Response**:
```json
{
  "entity": "Einstein",
  "kb_id": "uuid",
  "limit": 10,
  "results": [
    {
      "id": "fact id",
      "entity_id": "Einstein",
      "property": "birthplace",
      "value": "Ulm, Germany",
      "score": 1.0,
      "highlight": null
    }
  ],
  "total_hits": 15
}
```

### 4. Property Search

**Endpoint**: `GET /api/v1/search/property`

Search for facts with specific properties.

**Parameters**:
- `property` (required): Property name
- `value` (optional): Property value to filter
- `kb_id` (optional): Knowledge base ID
- `limit` (optional): Result limit (default: 10)

**Examples**:
```bash
# Find all "birthplace" properties
curl "http://localhost:8000/api/v1/search/property?property=birthplace&limit=10"

# Find properties with specific value
curl "http://localhost:8000/api/v1/search/property?property=birthplace&value=Germany&limit=10"

# Find "discovery" properties in specific KB
curl "http://localhost:8000/api/v1/search/property?property=discovery&kb_id=12345678-1234-1234-1234-123456789012&limit=20"
```

**Response**:
```json
{
  "property": "birthplace",
  "value": null,
  "kb_id": "uuid",
  "limit": 10,
  "results": [
    {
      "id": "fact id",
      "entity_id": "Einstein",
      "property": "birthplace",
      "value": "Ulm, Germany",
      "score": 1.0,
      "highlight": null
    }
  ],
  "total_hits": 25
}
```

## Direct Elasticsearch Queries

For advanced users who need direct access to Elasticsearch.

### Browse Indices

```bash
# List all indices
curl http://localhost:9200/_cat/indices?v

# Get index stats
curl http://localhost:9200/facts/_stats

# Get index mappings
curl http://localhost:9200/facts/_mapping
```

### Search Directly

```bash
# Simple search in facts index
curl -X GET "http://localhost:9200/facts/_search?q=Einstein"

# Search with JSON query
curl -X POST "http://localhost:9200/facts/_search" \
  -H "Content-Type: application/json" \
  -d '{
    "query": {
      "match": {
        "content": "Einstein"
      }
    }
  }'

# Search with filters
curl -X POST "http://localhost:9200/facts/_search" \
  -H "Content-Type: application/json" \
  -d '{
    "query": {
      "bool": {
        "must": [
          { "match": { "content": "Einstein" } }
        ],
        "filter": [
          { "term": { "entity_id": "Einstein" } }
        ]
      }
    }
  }'
```

### View Documents

```bash
# Get a specific document
curl http://localhost:9200/facts/_doc/{document_id}

# Count documents in index
curl http://localhost:9200/facts/_count

# Get first 10 documents
curl http://localhost:9200/facts/_search?size=10
```

### Index Management

```bash
# Delete an index (WARNING: deletes all data)
curl -X DELETE http://localhost:9200/facts

# Clear index
curl -X POST http://localhost:9200/facts/_delete_by_query \
  -H "Content-Type: application/json" \
  -d '{ "query": { "match_all": {} } }'

# Create custom index
curl -X PUT http://localhost:9200/my_index \
  -H "Content-Type: application/json" \
  -d '{
    "settings": { "number_of_shards": 1 },
    "mappings": { "properties": { "field": { "type": "text" } } }
  }'
```

## Query Examples

### Advanced Search Queries

**Boolean Query** (AND/OR/NOT):
```bash
curl -X POST "http://localhost:9200/facts/_search" \
  -H "Content-Type: application/json" \
  -d '{
    "query": {
      "bool": {
        "must": [
          { "match": { "entity_id": "Einstein" } }
        ],
        "should": [
          { "match": { "property": "birthplace" } }
        ],
        "must_not": [
          { "match": { "value": "unknown" } }
        ]
      }
    }
  }'
```

**Range Query**:
```bash
curl -X POST "http://localhost:9200/facts/_search" \
  -H "Content-Type: application/json" \
  -d '{
    "query": {
      "range": {
        "confidence": {
          "gte": 0.9,
          "lte": 1.0
        }
      }
    }
  }'
```

**Wildcard Query**:
```bash
curl -X POST "http://localhost:9200/facts/_search" \
  -H "Content-Type: application/json" \
  -d '{
    "query": {
      "wildcard": {
        "entity_id": "Ein*"
      }
    }
  }'
```

**Aggregation** (Faceting):
```bash
curl -X POST "http://localhost:9200/facts/_search" \
  -H "Content-Type: application/json" \
  -d '{
    "aggs": {
      "entities": {
        "terms": {
          "field": "entity_id",
          "size": 10
        }
      },
      "avg_confidence": {
        "avg": {
          "field": "confidence"
        }
      }
    }
  }'
```

## Performance Tuning

### Query Optimization

**Use Filters for Exact Matches** (faster):
```json
{
  "query": {
    "bool": {
      "filter": {
        "term": { "entity_id": "Einstein" }
      }
    }
  }
}
```

**Use Analyzers for Text Search** (more flexible):
```json
{
  "query": {
    "match": {
      "content": {
        "query": "Einstein",
        "fuzziness": "AUTO"
      }
    }
  }
}
```

### Index Configuration

For production, consider:

```bash
# Update settings for better indexing performance
curl -X PUT "http://localhost:9200/facts/_settings" \
  -H "Content-Type: application/json" \
  -d '{
    "settings": {
      "number_of_replicas": 1,
      "refresh_interval": "30s"
    }
  }'

# Force merge after bulk indexing (improves search speed)
curl -X POST "http://localhost:9200/facts/_forcemerge?max_num_segments=1"
```

## Monitoring

### Check Health

```bash
# Cluster health
curl http://localhost:9200/_cluster/health

# Node stats
curl http://localhost:9200/_nodes/stats

# Task management
curl http://localhost:9200/_tasks
```

### View Logs

```bash
# Docker logs
docker-compose logs elasticsearch

# Follow logs in real-time
docker-compose logs -f elasticsearch

# Check specific log level
docker-compose exec elasticsearch cat /var/log/elasticsearch/elasticsearch.log
```

## Troubleshooting

### Elasticsearch Won't Start

```bash
# Check Docker logs
docker-compose logs elasticsearch

# Verify port 9200 is not in use
netstat -an | grep 9200

# Check Java memory
docker stats elasticsearch
```

### Connection Refused

```bash
# API service can't connect to Elasticsearch
curl http://localhost:9200  # Check if ES is running

# Verify network connectivity
docker-compose exec api curl http://elasticsearch:9200

# Check environment variable
docker-compose exec api env | grep ELASTICSEARCH
```

### Search Returns No Results

```bash
# Check if index exists
curl http://localhost:9200/_cat/indices

# Count documents in index
curl http://localhost:9200/facts/_count

# Verify document mapping
curl http://localhost:9200/facts/_mapping

# Try a broad search
curl -X POST "http://localhost:9200/facts/_search" \
  -H "Content-Type: application/json" \
  -d '{ "query": { "match_all": {} } }'
```

### High Memory Usage

**Check memory stats**:
```bash
curl http://localhost:9200/_nodes/stats/jvm

# Reduce heap size in docker-compose.yml
# ES_JAVA_OPTS: -Xms256m -Xmx256m  # Smaller values
```

## Backup and Recovery

### Backup Index

```bash
# Create snapshot repository
curl -X PUT "http://localhost:9200/_snapshot/backup" \
  -H "Content-Type: application/json" \
  -d '{
    "type": "fs",
    "settings": {
      "location": "/mnt/data/snapshots"
    }
  }'

# Create snapshot of specific index
curl -X PUT "http://localhost:9200/_snapshot/backup/snapshot1?wait_for_completion=true" \
  -H "Content-Type: application/json" \
  -d '{
    "indices": "facts,kb"
  }'
```

### Restore Index

```bash
# Restore from snapshot
curl -X POST "http://localhost:9200/_snapshot/backup/snapshot1/_restore" \
  -H "Content-Type: application/json" \
  -d '{
    "indices": "facts"
  }'
```

## Best Practices

1. **Index Naming**: Use lowercase, avoid special characters
2. **Mapping**: Define mappings before ingesting data
3. **Analyzers**: Use appropriate analyzers for text fields
4. **Performance**: Use filters for exact matches, queries for text search
5. **Monitoring**: Track cluster health and query performance
6. **Backups**: Regular snapshots for disaster recovery
7. **Security**: Enable authentication in production
8. **Scaling**: Use multiple nodes for high availability

## Related Documentation

- [WEEK3_PHASE1.md](WEEK3_PHASE1.md) - Implementation details
- [docker-compose.yml](docker-compose.yml) - Docker configuration
- [backend/src/search/elasticsearch.rs](backend/src/search/elasticsearch.rs) - Rust client code
- [Elasticsearch Official Docs](https://www.elastic.co/guide/en/elasticsearch/reference/current/index.html)

---

**Last Updated**: 2026-12-04
**Version**: 1.0.0
