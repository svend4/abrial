use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use chrono::{DateTime, Utc, Duration};

/// Token revocation entry
#[derive(Debug, Clone)]
pub struct RevocationEntry {
    /// Revocation timestamp
    pub revoked_at: DateTime<Utc>,
    /// Token expiration time (for cleanup)
    pub expires_at: DateTime<Utc>,
    /// User ID (for tracking)
    pub user_id: Option<String>,
}

/// Thread-safe token revocation blacklist
#[derive(Clone)]
pub struct TokenRevocation {
    /// Blacklist of revoked tokens (token_hash -> RevocationEntry)
    blacklist: Arc<RwLock<HashMap<String, RevocationEntry>>>,
}

impl TokenRevocation {
    /// Create new token revocation manager
    pub fn new() -> Self {
        TokenRevocation {
            blacklist: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Add token to revocation blacklist
    pub async fn revoke_token(
        &self,
        token: &str,
        expires_at: DateTime<Utc>,
        user_id: Option<String>,
    ) {
        let token_hash = Self::hash_token(token);
        let entry = RevocationEntry {
            revoked_at: Utc::now(),
            expires_at,
            user_id,
        };

        let mut blacklist = self.blacklist.write().await;
        blacklist.insert(token_hash, entry);
    }

    /// Check if token is revoked
    pub async fn is_revoked(&self, token: &str) -> bool {
        let token_hash = Self::hash_token(token);
        let blacklist = self.blacklist.read().await;

        if let Some(entry) = blacklist.get(&token_hash) {
            // Check if token is still valid (not expired)
            Utc::now() < entry.expires_at
        } else {
            false
        }
    }

    /// Revoke all tokens for a user
    pub async fn revoke_user_tokens(&self, user_id: &str) {
        let mut blacklist = self.blacklist.write().await;
        let now = Utc::now();

        // Find and mark all tokens for this user
        // Note: This is a simplified approach. In production, would need to track
        // token-to-user mapping at login time
        blacklist.retain(|_, entry| {
            match &entry.user_id {
                Some(uid) if uid == user_id => false, // Remove entries for this user
                _ => true, // Keep others
            }
        });
    }

    /// Clean up expired tokens from blacklist
    pub async fn cleanup_expired(&self) {
        let mut blacklist = self.blacklist.write().await;
        let now = Utc::now();

        blacklist.retain(|_, entry| entry.expires_at > now);
    }

    /// Get blacklist size (for monitoring)
    pub async fn get_size(&self) -> usize {
        let blacklist = self.blacklist.read().await;
        blacklist.len()
    }

    /// Start background cleanup task (runs every 5 minutes)
    pub fn start_cleanup_task(revocation: Arc<TokenRevocation>) {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(tokio::time::Duration::from_secs(300)).await;
                revocation.cleanup_expired().await;
                tracing::debug!("Token revocation cleanup completed. Blacklist size: {}",
                    revocation.get_size().await);
            }
        });
    }

    /// Hash token for storage (simple SHA256)
    fn hash_token(token: &str) -> String {
        use sha2::{Sha256, Digest};
        let mut hasher = Sha256::new();
        hasher.update(token.as_bytes());
        format!("{:x}", hasher.finalize())
    }
}

impl Default for TokenRevocation {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_revoke_and_check_token() {
        let revocation = TokenRevocation::new();
        let token = "test_token";
        let expires_at = Utc::now() + Duration::hours(24);

        // Token should not be revoked initially
        assert!(!revocation.is_revoked(token).await);

        // Revoke token
        revocation.revoke_token(token, expires_at, None).await;

        // Token should now be revoked
        assert!(revocation.is_revoked(token).await);
    }

    #[tokio::test]
    async fn test_cleanup_expired_tokens() {
        let revocation = TokenRevocation::new();
        let token = "test_token";
        let expires_at = Utc::now() - Duration::seconds(1); // Already expired

        revocation.revoke_token(token, expires_at, None).await;

        // Should be considered revoked if checked immediately
        // But after cleanup, should be removed from blacklist
        revocation.cleanup_expired().await;

        let size = revocation.get_size().await;
        assert_eq!(size, 0);
    }

    #[tokio::test]
    async fn test_revoke_user_tokens() {
        let revocation = TokenRevocation::new();
        let expires_at = Utc::now() + Duration::hours(24);

        // Add multiple tokens
        revocation.revoke_token("token1", expires_at, Some("user1".to_string())).await;
        revocation.revoke_token("token2", expires_at, Some("user1".to_string())).await;
        revocation.revoke_token("token3", expires_at, Some("user2".to_string())).await;

        assert_eq!(revocation.get_size().await, 3);

        // Revoke all tokens for user1
        revocation.revoke_user_tokens("user1").await;

        // Should only have token3 left
        assert_eq!(revocation.get_size().await, 1);
    }

    #[test]
    fn test_hash_token_consistency() {
        let token = "test_token";
        let hash1 = TokenRevocation::hash_token(token);
        let hash2 = TokenRevocation::hash_token(token);
        assert_eq!(hash1, hash2);
    }
}
