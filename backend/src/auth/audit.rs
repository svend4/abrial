use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Audit log event types
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
pub enum AuditAction {
    Login,
    Register,
    Logout,
    RefreshToken,
    CreateFact,
    UpdateFact,
    DeleteFact,
    CreateKb,
    UpdateKb,
    DeleteKb,
    CreateRelationship,
    DeleteRelationship,
    AddProvenance,
    PermissionDenied,
    RateLimitExceeded,
    InvalidToken,
    TokenRevoked,
}

impl ToString for AuditAction {
    fn to_string(&self) -> String {
        match self {
            AuditAction::Login => "LOGIN".to_string(),
            AuditAction::Register => "REGISTER".to_string(),
            AuditAction::Logout => "LOGOUT".to_string(),
            AuditAction::RefreshToken => "REFRESH_TOKEN".to_string(),
            AuditAction::CreateFact => "CREATE_FACT".to_string(),
            AuditAction::UpdateFact => "UPDATE_FACT".to_string(),
            AuditAction::DeleteFact => "DELETE_FACT".to_string(),
            AuditAction::CreateKb => "CREATE_KB".to_string(),
            AuditAction::UpdateKb => "UPDATE_KB".to_string(),
            AuditAction::DeleteKb => "DELETE_KB".to_string(),
            AuditAction::CreateRelationship => "CREATE_RELATIONSHIP".to_string(),
            AuditAction::DeleteRelationship => "DELETE_RELATIONSHIP".to_string(),
            AuditAction::AddProvenance => "ADD_PROVENANCE".to_string(),
            AuditAction::PermissionDenied => "PERMISSION_DENIED".to_string(),
            AuditAction::RateLimitExceeded => "RATE_LIMIT_EXCEEDED".to_string(),
            AuditAction::InvalidToken => "INVALID_TOKEN".to_string(),
            AuditAction::TokenRevoked => "TOKEN_REVOKED".to_string(),
        }
    }
}

/// Result of audit action
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
pub enum AuditResult {
    Success,
    Failure,
    PartialSuccess,
}

impl ToString for AuditResult {
    fn to_string(&self) -> String {
        match self {
            AuditResult::Success => "SUCCESS".to_string(),
            AuditResult::Failure => "FAILURE".to_string(),
            AuditResult::PartialSuccess => "PARTIAL_SUCCESS".to_string(),
        }
    }
}

/// Audit log entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub id: Option<Uuid>,
    pub timestamp: DateTime<Utc>,
    pub user_id: Option<String>,
    pub action: String,
    pub resource: Option<String>,
    pub result: String,
    pub ip_address: Option<String>,
    pub details: Option<serde_json::Value>,
}

/// In-memory buffer for async audit logging
#[derive(Clone)]
pub struct AuditLogger {
    pool: Arc<PgPool>,
    buffer: Arc<RwLock<Vec<AuditLogEntry>>>,
    buffer_size: usize,
}

impl AuditLogger {
    /// Create new audit logger
    pub fn new(pool: PgPool, buffer_size: usize) -> Self {
        AuditLogger {
            pool: Arc::new(pool),
            buffer: Arc::new(RwLock::new(Vec::with_capacity(buffer_size))),
            buffer_size,
        }
    }

    /// Log an audit event (async, non-blocking)
    pub async fn log_event(
        &self,
        user_id: Option<String>,
        action: AuditAction,
        resource: Option<String>,
        result: AuditResult,
        ip_address: Option<String>,
        details: Option<serde_json::Value>,
    ) {
        let entry = AuditLogEntry {
            id: None,
            timestamp: Utc::now(),
            user_id: user_id.clone(),
            action: action.to_string(),
            resource: resource.clone(),
            result: result.to_string(),
            ip_address: ip_address.clone(),
            details: details.clone(),
        };

        // Add to buffer
        {
            let mut buffer = self.buffer.write().await;
            buffer.push(entry.clone());

            // Flush if buffer is full
            if buffer.len() >= self.buffer_size {
                let entries_to_save = buffer.drain(..).collect::<Vec<_>>();
                drop(buffer); // Release lock before async operation

                let pool = self.pool.clone();
                tokio::spawn(async move {
                    if let Err(e) = Self::save_entries(&pool, entries_to_save).await {
                        eprintln!("Failed to save audit logs: {}", e);
                    }
                });
            }
        }
    }

    /// Manually flush the buffer
    pub async fn flush(&self) {
        let mut buffer = self.buffer.write().await;
        if !buffer.is_empty() {
            let entries_to_save = buffer.drain(..).collect::<Vec<_>>();
            drop(buffer); // Release lock before async operation

            let pool = self.pool.clone();
            tokio::spawn(async move {
                if let Err(e) = Self::save_entries(&pool, entries_to_save).await {
                    eprintln!("Failed to save audit logs: {}", e);
                }
            });
        }
    }

    /// Save entries to database
    async fn save_entries(pool: &PgPool, entries: Vec<AuditLogEntry>) -> Result<(), sqlx::Error> {
        for entry in entries {
            sqlx::query(
                "INSERT INTO auth_audit_logs
                (id, user_id, action, resource, result, ip_address, details, timestamp)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"
            )
            .bind(Uuid::new_v4())
            .bind(&entry.user_id)
            .bind(&entry.action)
            .bind(&entry.resource)
            .bind(&entry.result)
            .bind(&entry.ip_address)
            .bind(&entry.details)
            .bind(entry.timestamp)
            .execute(pool)
            .await?;
        }
        Ok(())
    }

    /// Query audit logs
    pub async fn get_audit_logs(
        pool: &PgPool,
        user_id: Option<String>,
        action: Option<String>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AuditLogEntry>, sqlx::Error> {
        let query_str = "
            SELECT id, timestamp, user_id, action, resource, result, ip_address, details
            FROM auth_audit_logs
            WHERE 1=1
        ";

        let mut query = sqlx::query_as::<_, AuditLogEntry>(query_str);

        // Build dynamic query
        if user_id.is_some() {
            query = sqlx::query_as(
                "SELECT id, timestamp, user_id, action, resource, result, ip_address, details
                FROM auth_audit_logs
                WHERE user_id = $1
                ORDER BY timestamp DESC
                LIMIT $2 OFFSET $3"
            );
        } else if action.is_some() {
            query = sqlx::query_as(
                "SELECT id, timestamp, user_id, action, resource, result, ip_address, details
                FROM auth_audit_logs
                WHERE action = $1
                ORDER BY timestamp DESC
                LIMIT $2 OFFSET $3"
            );
        } else {
            query = sqlx::query_as(
                "SELECT id, timestamp, user_id, action, resource, result, ip_address, details
                FROM auth_audit_logs
                ORDER BY timestamp DESC
                LIMIT $1 OFFSET $2"
            );
        }

        query.fetch_all(pool).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audit_action_to_string() {
        assert_eq!(AuditAction::Login.to_string(), "LOGIN");
        assert_eq!(AuditAction::Logout.to_string(), "LOGOUT");
        assert_eq!(AuditAction::CreateFact.to_string(), "CREATE_FACT");
    }

    #[test]
    fn test_audit_result_to_string() {
        assert_eq!(AuditResult::Success.to_string(), "SUCCESS");
        assert_eq!(AuditResult::Failure.to_string(), "FAILURE");
    }
}
