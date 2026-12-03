use uuid::Uuid;

pub enum CacheKey {
    FactsList(Uuid), // kb_id
    FactById(Uuid),  // fact_id
    KbList,
    KbById(Uuid),
    RelationshipsList(Uuid), // kb_id
    ProvenanceChain(Uuid),   // fact_id
}

impl CacheKey {
    pub fn as_str(&self) -> String {
        match self {
            CacheKey::FactsList(kb_id) => format!("facts:list:{}", kb_id),
            CacheKey::FactById(id) => format!("facts:item:{}", id),
            CacheKey::KbList => "kb:list".to_string(),
            CacheKey::KbById(id) => format!("kb:item:{}", id),
            CacheKey::RelationshipsList(kb_id) => format!("relationships:list:{}", kb_id),
            CacheKey::ProvenanceChain(fact_id) => format!("provenance:chain:{}", fact_id),
        }
    }
}
