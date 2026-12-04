use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum WsEvent {
    FactCreated { id: Uuid, kb_id: Uuid, entity_id: String },
    FactUpdated { id: Uuid },
    FactDeleted { id: Uuid },
    KbCreated { id: Uuid, name: String },
    KbUpdated { id: Uuid },
    KbDeleted { id: Uuid },
    Ping,
}
