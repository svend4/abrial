use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone)]
pub struct ElasticsearchClient {
    base_url: String,
    client: reqwest::Client,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SearchHit {
    pub id: String,
    pub score: f64,
    pub source: HashMap<String, Value>,
    pub highlight: Option<HashMap<String, Vec<String>>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub total: usize,
    pub took_ms: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IndexedDocument {
    pub id: String,
    pub entity_id: String,
    pub property: String,
    pub value: Value,
    pub confidence: f64,
    pub provenance: Option<String>,
    pub kb_id: String,
    pub content: String, // Full-text content for searching
    pub timestamp: String,
}

impl ElasticsearchClient {
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.to_string(),
            client: reqwest::Client::new(),
        }
    }

    pub async fn health_check(&self) -> Result<bool, String> {
        let url = format!("{}/_cluster/health", self.base_url);
        match self.client.get(&url).send().await {
            Ok(resp) => {
                if resp.status().is_success() {
                    Ok(true)
                } else {
                    Err(format!("Health check failed with status: {}", resp.status()))
                }
            }
            Err(e) => Err(format!("Health check error: {}", e)),
        }
    }

    pub async fn create_indices(&self) -> Result<(), String> {
        // Create facts index
        self.create_index("facts").await?;

        // Create kb index
        self.create_index("kb").await?;

        Ok(())
    }

    async fn create_index(&self, index_name: &str) -> Result<(), String> {
        let url = format!("{}/{}", self.base_url, index_name);

        // Check if index already exists
        match self.client.head(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                tracing::info!("Index {} already exists", index_name);
                return Ok(());
            }
            _ => {}
        }

        // Shared analysis block: bilingual Russian+English analyzer
        let bilingual_analysis = json!({
            "analyzer": {
                "default": {
                    "type": "custom",
                    "tokenizer": "standard",
                    "filter": ["lowercase", "russian_stop", "english_stop", "russian_stemmer"]
                },
                "russian_analyzer": {
                    "type": "custom",
                    "tokenizer": "standard",
                    "filter": ["lowercase", "russian_stop", "russian_stemmer"]
                },
                "english_analyzer": {
                    "type": "custom",
                    "tokenizer": "standard",
                    "filter": ["lowercase", "english_stop", "english_stemmer"]
                }
            },
            "filter": {
                "russian_stop": { "type": "stop", "stopwords": "_russian_" },
                "english_stop": { "type": "stop", "stopwords": "_english_" },
                "russian_stemmer": { "type": "stemmer", "language": "russian" },
                "english_stemmer": { "type": "stemmer", "language": "english" }
            }
        });

        let body = match index_name {
            "facts" => json!({
                "settings": {
                    "number_of_shards": 1,
                    "number_of_replicas": 0,
                    "analysis": bilingual_analysis
                },
                "mappings": {
                    "properties": {
                        "entity_id": { "type": "keyword" },
                        "property": { "type": "keyword" },
                        "value": { "type": "text", "analyzer": "default", "fields": { "ru": { "type": "text", "analyzer": "russian_analyzer" } } },
                        "confidence": { "type": "float" },
                        "provenance": { "type": "text" },
                        "kb_id": { "type": "keyword" },
                        "content": { "type": "text", "analyzer": "default", "fields": { "ru": { "type": "text", "analyzer": "russian_analyzer" } } },
                        "timestamp": { "type": "date" }
                    }
                }
            }),
            "kb" => json!({
                "settings": {
                    "number_of_shards": 1,
                    "number_of_replicas": 0,
                    "analysis": bilingual_analysis
                },
                "mappings": {
                    "properties": {
                        "name": { "type": "text", "analyzer": "default", "fields": { "ru": { "type": "text", "analyzer": "russian_analyzer" } } },
                        "description": { "type": "text", "analyzer": "default", "fields": { "ru": { "type": "text", "analyzer": "russian_analyzer" } } },
                        "content": { "type": "text", "analyzer": "default", "fields": { "ru": { "type": "text", "analyzer": "russian_analyzer" } } },
                        "timestamp": { "type": "date" }
                    }
                }
            }),
            _ => json!({}),
        };

        match self
            .client
            .put(&url)
            .json(&body)
            .send()
            .await
        {
            Ok(resp) => {
                if resp.status().is_success() {
                    tracing::info!("Created index: {}", index_name);
                    Ok(())
                } else {
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("Failed to create index {}: {}", index_name, body))
                }
            }
            Err(e) => Err(format!("Error creating index {}: {}", index_name, e)),
        }
    }

    pub async fn index_document(
        &self,
        index: &str,
        doc_id: &str,
        document: &IndexedDocument,
    ) -> Result<(), String> {
        let url = format!("{}/_doc/{}", self.index_url(index), doc_id);

        match self
            .client
            .put(&url)
            .json(document)
            .send()
            .await
        {
            Ok(resp) => {
                if resp.status().is_success() {
                    Ok(())
                } else {
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("Failed to index document: {}", body))
                }
            }
            Err(e) => Err(format!("Error indexing document: {}", e)),
        }
    }

    pub async fn bulk_index(
        &self,
        index: &str,
        documents: Vec<(String, IndexedDocument)>,
    ) -> Result<(), String> {
        let url = format!("{}/_bulk", self.base_url);

        let mut body = String::new();
        for (doc_id, doc) in documents {
            body.push_str(&format!(
                r#"{{"index":{{"_index":"{}","_id":"{}"}}}}"#,
                index, doc_id
            ));
            body.push('\n');
            body.push_str(&serde_json::to_string(&doc).map_err(|e| e.to_string())?);
            body.push('\n');
        }

        match self
            .client
            .post(&url)
            .header("Content-Type", "application/x-ndjson")
            .body(body)
            .send()
            .await
        {
            Ok(resp) => {
                if resp.status().is_success() {
                    Ok(())
                } else {
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("Bulk indexing failed: {}", body))
                }
            }
            Err(e) => Err(format!("Error in bulk indexing: {}", e)),
        }
    }

    pub async fn delete_document(&self, index: &str, doc_id: &str) -> Result<(), String> {
        let url = format!("{}/_doc/{}", self.index_url(index), doc_id);

        match self.client.delete(&url).send().await {
            Ok(resp) => {
                if resp.status().is_success() || resp.status().as_u16() == 404 {
                    Ok(())
                } else {
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("Failed to delete document: {}", body))
                }
            }
            Err(e) => Err(format!("Error deleting document: {}", e)),
        }
    }

    pub async fn full_text_search(
        &self,
        index: &str,
        query: &str,
        limit: usize,
    ) -> Result<SearchResponse, String> {
        // Query both default (bilingual) and Russian-stemmed subfields
        let search_body = json!({
            "size": limit,
            "query": {
                "multi_match": {
                    "query": query,
                    "fields": ["content^2", "content.ru^3", "entity_id", "property", "value", "value.ru^2"],
                    "type": "best_fields"
                }
            },
            "highlight": {
                "fields": {
                    "content": {},
                    "content.ru": {},
                    "value": {}
                }
            }
        });

        self.execute_search(index, &search_body).await
    }

    pub async fn semantic_search(
        &self,
        index: &str,
        query: &str,
        limit: usize,
    ) -> Result<SearchResponse, String> {
        // Fuzzy match across both default and Russian-stemmed fields
        let search_body = json!({
            "size": limit,
            "query": {
                "bool": {
                    "should": [
                        {
                            "match": {
                                "content": {
                                    "query": query,
                                    "fuzziness": "AUTO",
                                    "boost": 2.0
                                }
                            }
                        },
                        {
                            "match": {
                                "content.ru": {
                                    "query": query,
                                    "boost": 3.0
                                }
                            }
                        },
                        {
                            "match": {
                                "value.ru": {
                                    "query": query,
                                    "boost": 2.0
                                }
                            }
                        }
                    ]
                }
            },
            "highlight": {
                "fields": {
                    "content": {},
                    "content.ru": {}
                }
            }
        });

        self.execute_search(index, &search_body).await
    }

    pub async fn search_by_entity(
        &self,
        index: &str,
        entity_id: &str,
        limit: usize,
    ) -> Result<SearchResponse, String> {
        let search_body = json!({
            "size": limit,
            "query": {
                "term": {
                    "entity_id": entity_id
                }
            }
        });

        self.execute_search(index, &search_body).await
    }

    pub async fn search_by_property(
        &self,
        index: &str,
        property: &str,
        value: Option<&str>,
        limit: usize,
    ) -> Result<SearchResponse, String> {
        let query = if let Some(v) = value {
            json!({
                "bool": {
                    "must": [
                        { "term": { "property": property } },
                        { "match": { "value": v } }
                    ]
                }
            })
        } else {
            json!({
                "term": {
                    "property": property
                }
            })
        };

        let search_body = json!({
            "size": limit,
            "query": query
        });

        self.execute_search(index, &search_body).await
    }

    async fn execute_search(
        &self,
        index: &str,
        search_body: &Value,
    ) -> Result<SearchResponse, String> {
        let url = format!("{}/_search", self.index_url(index));

        let start = std::time::Instant::now();
        match self
            .client
            .post(&url)
            .json(search_body)
            .send()
            .await
        {
            Ok(resp) => {
                if resp.status().is_success() {
                    let body: Value = resp
                        .json()
                        .await
                        .map_err(|e| format!("Error parsing response: {}", e))?;

                    let hits = body
                        .get("hits")
                        .and_then(|h| h.get("hits"))
                        .and_then(|h| h.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|hit| {
                                    let id = hit
                                        .get("_id")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("unknown")
                                        .to_string();
                                    let score = hit
                                        .get("_score")
                                        .and_then(|v| v.as_f64())
                                        .unwrap_or(0.0);
                                    let source = hit
                                        .get("_source")
                                        .and_then(|v| {
                                            serde_json::from_value::<HashMap<String, Value>>(v.clone())
                                                .ok()
                                        })
                                        .unwrap_or_default();
                                    let highlight = hit
                                        .get("highlight")
                                        .and_then(|v| {
                                            serde_json::from_value::<HashMap<String, Vec<String>>>(
                                                v.clone(),
                                            )
                                            .ok()
                                        });

                                    Some(SearchHit {
                                        id,
                                        score,
                                        source,
                                        highlight,
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    let total = body
                        .get("hits")
                        .and_then(|h| h.get("total"))
                        .and_then(|t| {
                            if let Some(value) = t.get("value") {
                                value.as_u64().map(|v| v as usize)
                            } else {
                                t.as_u64().map(|v| v as usize)
                            }
                        })
                        .unwrap_or(0);

                    let took_ms = body
                        .get("took")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);

                    Ok(SearchResponse {
                        hits,
                        total,
                        took_ms,
                    })
                } else {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("Search failed with status {}: {}", status, body))
                }
            }
            Err(e) => Err(format!("Search error: {}", e)),
        }
    }

    fn index_url(&self, index: &str) -> String {
        format!("{}/{}", self.base_url, index)
    }

    pub async fn delete_index(&self, index: &str) -> Result<(), String> {
        let url = self.index_url(index);

        match self.client.delete(&url).send().await {
            Ok(resp) => {
                if resp.status().is_success() || resp.status().as_u16() == 404 {
                    Ok(())
                } else {
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("Failed to delete index: {}", body))
                }
            }
            Err(e) => Err(format!("Error deleting index: {}", e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_elasticsearch_client_creation() {
        let client = ElasticsearchClient::new("http://localhost:9200");
        assert_eq!(client.base_url, "http://localhost:9200");
    }
}
