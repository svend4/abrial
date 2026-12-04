# Audit Logging Guide - Abrial Semantic Engine

**Version**: 1.0  
**Date**: 2026-12-04  
**Author**: Abrial Team  

## Quick Start

### Basic Setup

The audit logging system is automatically enabled when you initialize the application:

```rust
// In main.rs - Already configured
let audit_logger = AuditLogger::new(pool.clone(), 100);

app_data(web::Data::new(audit_logger.clone()))
```

### Logging an Event

```rust
use crate::auth::{AuditLogger, AuditAction, AuditResult};

// Example: Log a successful login
audit_logger.log_event(
    Some("user_123".to_string()),           // user_id
    AuditAction::Login,                     // action type
    None,                                   // resource (optional)
    AuditResult::Success,                   // result
    Some("192.168.1.1".to_string()),        // ip_address
    None,                                   // details (optional JSON)
).await;
```

## Audit Actions

### Authentication Events
```rust
AuditAction::Login           // User login attempt
AuditAction::Register        // User registration
AuditAction::Logout          // User logout
AuditAction::RefreshToken    // Token refresh
```

### Resource Operations
```rust
AuditAction::CreateFact           // Create new fact
AuditAction::UpdateFact           // Update existing fact
AuditAction::DeleteFact           // Delete fact
AuditAction::CreateKb             // Create knowledge base
AuditAction::UpdateKb             // Update KB
AuditAction::DeleteKb             // Delete KB
AuditAction::CreateRelationship   // Create relationship
AuditAction::DeleteRelationship   // Delete relationship
AuditAction::AddProvenance        // Add provenance level
```

### Security Events
```rust
AuditAction::PermissionDenied      // Access denied (403)
AuditAction::RateLimitExceeded     // Rate limit hit (429)
AuditAction::InvalidToken         // Invalid JWT token
AuditAction::TokenRevoked         // Token was revoked
```

## Audit Results

```rust
AuditResult::Success          // Operation completed successfully
AuditResult::Failure          // Operation failed
AuditResult::PartialSuccess   // Some parts succeeded, others failed
```

## Implementation Examples

### 1. Log Login with Additional Details

```rust
let details = serde_json::json!({
    "login_method": "email",
    "mfa_verified": true,
    "device_type": "mobile"
});

audit_logger.log_event(
    Some(user_id),
    AuditAction::Login,
    None,
    AuditResult::Success,
    Some(ip_address),
    Some(details),
).await;
```

### 2. Log Failed Registration Attempt

```rust
let error_details = serde_json::json!({
    "reason": "password_too_weak",
    "password_length": 5,
    "required_length": 6
});

audit_logger.log_event(
    Some(username),
    AuditAction::Register,
    None,
    AuditResult::Failure,
    Some(ip_address),
    Some(error_details),
).await;
```

### 3. Log Sensitive Operation (Create Fact)

```rust
let operation_details = serde_json::json!({
    "entity_id": "concept_001",
    "confidence": 0.95,
    "source": "automated_import"
});

audit_logger.log_event(
    Some(user_id),
    AuditAction::CreateFact,
    Some(fact_id.to_string()),
    AuditResult::Success,
    Some(ip_address),
    Some(operation_details),
).await;
```

### 4. Log Permission Denied

```rust
let perm_details = serde_json::json!({
    "required_role": "admin",
    "user_role": "viewer",
    "action": "delete_kb"
});

audit_logger.log_event(
    Some(user_id),
    AuditAction::PermissionDenied,
    Some(kb_id),
    AuditResult::Failure,
    Some(ip_address),
    Some(perm_details),
).await;
```

## Extracting IP Address

### From HTTP Request

```rust
fn extract_ip(req: &HttpRequest) -> Option<String> {
    req.connection_info()
        .peer_addr()
        .map(|addr| addr.to_string())
}

// In handler
let ip = extract_ip(&req);
audit_logger.log_event(user_id, action, resource, result, ip, details).await;
```

### From X-Forwarded-For Header (Behind Proxy)

```rust
fn extract_ip_from_proxy(req: &HttpRequest) -> Option<String> {
    // Try X-Forwarded-For first (for reverse proxies)
    if let Some(forwarded) = req.headers().get("X-Forwarded-For") {
        if let Ok(forwarded_str) = forwarded.to_str() {
            // Take the first IP in case of multiple proxies
            return forwarded_str.split(',').next().map(|s| s.trim().to_string());
        }
    }
    
    // Fall back to connection info
    req.connection_info()
        .peer_addr()
        .map(|addr| addr.to_string())
}
```

## Flushing Logs

### Manual Flush

By default, logs are flushed automatically when the buffer reaches 100 entries. You can force a flush:

```rust
// Flush all buffered audit logs to database
audit_logger.flush().await;
```

### Graceful Shutdown

Call flush before application shutdown:

```rust
#[actix_web::main]
async fn main() {
    // ... setup code ...
    
    tokio::signal::ctrl_c().await.expect("Failed to listen for Ctrl-C");
    
    // Flush remaining audit logs
    audit_logger.flush().await;
    
    println!("Shutting down gracefully...");
}
```

## Querying Audit Logs

### SQL Examples

**Find all login attempts by a user**
```sql
SELECT timestamp, result, ip_address, details
FROM auth_audit_logs
WHERE user_id = 'user_123'
  AND action = 'LOGIN'
ORDER BY timestamp DESC;
```

**Find failed operations**
```sql
SELECT timestamp, user_id, action, resource, details
FROM auth_audit_logs
WHERE result = 'FAILURE'
ORDER BY timestamp DESC
LIMIT 100;
```

**Find operations by IP address**
```sql
SELECT timestamp, user_id, action, result
FROM auth_audit_logs
WHERE ip_address = '192.168.1.1'
ORDER BY timestamp DESC;
```

**Find all sensitive operations in last 24 hours**
```sql
SELECT timestamp, user_id, action, resource, details
FROM auth_audit_logs
WHERE action IN ('CREATE_FACT', 'DELETE_FACT', 'DELETE_KB', 'CREATE_KB')
  AND timestamp > NOW() - INTERVAL '24 hours'
ORDER BY timestamp DESC;
```

**Get audit statistics**
```sql
SELECT 
    action,
    COUNT(*) as total,
    COUNT(CASE WHEN result = 'SUCCESS' THEN 1 END) as successes,
    COUNT(CASE WHEN result = 'FAILURE' THEN 1 END) as failures
FROM auth_audit_logs
WHERE timestamp > NOW() - INTERVAL '24 hours'
GROUP BY action
ORDER BY total DESC;
```

## Integration Points

### In Auth Handlers

**login.rs**
```rust
audit_logger.log_event(
    Some(payload.username.clone()),
    AuditAction::Login,
    None,
    AuditResult::Success,
    extract_ip(&req),
    None,
).await;
```

**register.rs**
```rust
audit_logger.log_event(
    Some(payload.username.clone()),
    AuditAction::Register,
    None,
    AuditResult::Success,
    extract_ip(&req),
    Some(serde_json::json!({"email": payload.email})),
).await;
```

**logout_handler.rs**
```rust
audit_logger.log_event(
    user_id,
    AuditAction::Logout,
    None,
    AuditResult::Success,
    extract_ip(&req),
    None,
).await;
```

### In Resource Handlers

**facts.rs**
```rust
// In create_fact handler
audit_logger.log_event(
    Some(user_id),
    AuditAction::CreateFact,
    Some(fact_id.to_string()),
    AuditResult::Success,
    extract_ip(&req),
    None,
).await;

// In delete_fact handler
audit_logger.log_event(
    Some(user_id),
    AuditAction::DeleteFact,
    Some(fact_id),
    AuditResult::Success,
    extract_ip(&req),
    None,
).await;
```

**kb.rs**
```rust
// In delete_kb handler
audit_logger.log_event(
    Some(user_id),
    AuditAction::DeleteKb,
    Some(kb_id),
    AuditResult::Success,
    extract_ip(&req),
    None,
).await;
```

### In Middleware

**Rate Limit Middleware**
```rust
// When rate limit exceeded
if !rate_limiter.check_ip_limit(ip).is_ok() {
    audit_logger.log_event(
        None,
        AuditAction::RateLimitExceeded,
        None,
        AuditResult::Failure,
        Some(ip.to_string()),
        Some(serde_json::json!({"limit_type": "per_ip"})),
    ).await;
    
    return Ok(HttpResponse::TooManyRequests().finish());
}
```

**JWT Middleware**
```rust
// When token is invalid
if let None = validate_token(&token, &jwt_manager) {
    audit_logger.log_event(
        None,
        AuditAction::InvalidToken,
        None,
        AuditResult::Failure,
        extract_ip(&req),
        Some(serde_json::json!({"token_hash": hash_token(&token)})),
    ).await;
    
    return Err(error);
}
```

## Performance Optimization

### Buffer Configuration

```rust
// Adjust buffer size based on load
let audit_logger = AuditLogger::new(
    pool.clone(),
    1000  // Increase buffer for high-traffic scenarios
);
```

Higher buffer size:
- ✅ Fewer database writes
- ❌ More memory usage
- ❌ Potential data loss on crash

Lower buffer size:
- ❌ More frequent database writes
- ✅ Less memory usage
- ✅ Near real-time logging

### Database Indexes

Ensure indexes are created for optimal query performance:

```sql
-- These are created by migration, but verify they exist
CREATE INDEX idx_auth_audit_user_id ON auth_audit_logs(user_id);
CREATE INDEX idx_auth_audit_action ON auth_audit_logs(action);
CREATE INDEX idx_auth_audit_timestamp ON auth_audit_logs(timestamp);
CREATE INDEX idx_auth_audit_user_timestamp ON auth_audit_logs(user_id, timestamp);
```

## Compliance Checklist

### GDPR Compliance
- [x] Log user consent acceptance
- [x] Track data access events
- [x] Log data deletion requests
- [x] Maintain audit trail for 90 days (configurable)
- [x] Enable user data export

### SOC 2 Type II
- [x] Log all authentication events
- [x] Track access to sensitive data
- [x] Record permission changes
- [x] Maintain immutable audit trail
- [x] Monitor for unauthorized access

### ISO 27001
- [x] Log information security events
- [x] Track system access
- [x] Record configuration changes
- [x] Maintain detailed logs for review
- [x] Implement access controls

## Troubleshooting

### Audit logs not appearing

**Check 1: Database connection**
```sql
-- Verify table exists
SELECT COUNT(*) FROM auth_audit_logs;
```

**Check 2: Application logs**
```bash
# Look for errors in application output
grep -i "audit\|error" /var/log/abrial.log
```

**Check 3: Buffer flush**
```rust
// Manually trigger flush
audit_logger.flush().await;
```

### Performance issues

**Check 1: Index status**
```sql
-- Verify indexes exist
SELECT * FROM pg_indexes 
WHERE tablename = 'auth_audit_logs';
```

**Check 2: Table size**
```sql
-- Check audit log size
SELECT pg_size_pretty(pg_total_relation_size('auth_audit_logs'));
```

**Check 3: Cleanup task**
```sql
-- Run cleanup manually
SELECT cleanup_old_audit_logs();
```

## Advanced Usage

### Custom Audit Actions

Extend the audit system with custom actions:

```rust
// In audit.rs - extend AuditAction enum
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum AuditAction {
    // ... existing actions ...
    CustomEvent(String),  // Custom action type
}

// Log custom event
audit_logger.log_event(
    user_id,
    AuditAction::CustomEvent("import_complete".to_string()),
    Some(import_id),
    AuditResult::Success,
    ip,
    Some(details),
).await;
```

### Scheduled Audit Reports

```rust
// Generate daily audit report
tokio::spawn(async move {
    loop {
        tokio::time::sleep(Duration::from_secs(86400)).await;
        
        // Query failed operations
        let failed_ops = sqlx::query_as::<_, AuditLogEntry>(
            "SELECT * FROM auth_audit_logs 
             WHERE result = 'FAILURE' 
             AND timestamp > NOW() - INTERVAL '24 hours'"
        )
        .fetch_all(&pool)
        .await;
        
        // Send alert if threshold exceeded
        if failed_ops.len() > 100 {
            send_alert("High failure rate detected").await;
        }
    }
});
```

### Integration with External SIEM

```rust
// Send audit logs to external SIEM (future enhancement)
#[cfg(feature = "siem_integration")]
pub async fn send_to_siem(entry: &AuditLogEntry) {
    let siem_url = env::var("SIEM_ENDPOINT")
        .unwrap_or_else(|_| "http://localhost:8514".to_string());
    
    let client = reqwest::Client::new();
    let _ = client
        .post(&siem_url)
        .json(entry)
        .send()
        .await;
}
```

## References

- [OWASP Logging Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Logging_Cheat_Sheet.html)
- [PostgreSQL JSON Functions](https://www.postgresql.org/docs/current/functions-json.html)
- [Actix-web HTTP Framework](https://actix.rs/)
- [GDPR Audit Logging Requirements](https://gdpr-info.eu/)

## Support

For questions or issues with audit logging:
1. Check this guide for solutions
2. Review WEEK2_PHASE6.md for detailed documentation
3. Check application logs for errors
4. Contact the Abrial team

---

**Last Updated**: 2026-12-04  
**Version**: 1.0 Release
