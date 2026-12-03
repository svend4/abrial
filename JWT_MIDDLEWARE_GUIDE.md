# JWT Middleware Protection - Implementation Guide

## Overview

The Abrial API now includes JWT middleware protection on all data-modifying endpoints. This document explains how the authentication works and how to use it.

---

## 🔐 Architecture

### Request Flow

```
1. Client sends request with/without Authorization header
   ↓
2. Actix-web routes request to appropriate handler
   ↓
3. If route is protected (has .wrap(JwtMiddleware)):
   ├─ Extract Bearer token from Authorization header
   ├─ Validate token signature & expiration with JwtManager
   ├─ Token valid?
   │  ├─ YES → Store user in request extensions → Continue to handler
   │  └─ NO → Return 401 Unauthorized
   └─ No token?
      └─ Return 401 Unauthorized
   ↓
4. Handler processes request with authenticated user
   ↓
5. Return response
```

---

## 🛡️ Protected Endpoints

### Facts API
```
POST   /api/v1/facts          - Create fact (PROTECTED)
GET    /api/v1/facts          - List facts (PROTECTED)
GET    /api/v1/facts/{id}     - Read fact (PROTECTED)
PUT    /api/v1/facts/{id}     - Update fact (PROTECTED)
DELETE /api/v1/facts/{id}     - Delete fact (PROTECTED)
```

### Knowledge Base API
```
POST   /api/v1/kb             - Create KB (PROTECTED)
GET    /api/v1/kb             - List KBs (PROTECTED)
GET    /api/v1/kb/{id}        - Read KB (PROTECTED)
PUT    /api/v1/kb/{id}        - Update KB (PROTECTED)
DELETE /api/v1/kb/{id}        - Delete KB (PROTECTED)
```

### Relationships API
```
POST   /api/v1/relationships           - Create (PROTECTED)
GET    /api/v1/relationships           - List (PROTECTED)
GET    /api/v1/relationships/{id}      - Read (PROTECTED)
PUT    /api/v1/relationships/{id}      - Update (PROTECTED)
DELETE /api/v1/relationships/{id}      - Delete (PROTECTED)
```

### Provenance API
```
GET    /api/v1/provenance/{fact_id}    - Get chain (PROTECTED)
POST   /api/v1/provenance              - Add level (PROTECTED)
GET    /api/v1/provenance/{fact_id}/trace - Trace (PROTECTED)
GET    /api/v1/provenance/{fact_id}/verify - Verify (PROTECTED)
```

### Sync API (CRDT)
```
GET    /api/v1/sync/state              - Get state (PROTECTED)
POST   /api/v1/sync/apply              - Apply operation (PROTECTED)
GET    /api/v1/sync/changes            - Get changes (PROTECTED)
POST   /api/v1/sync/resolve            - Resolve conflict (PROTECTED)
```

---

## 🔓 Public Endpoints

These endpoints do NOT require authentication:

```
GET    /api/v1/health                  - Health check
POST   /api/v1/auth/login              - Get JWT token
POST   /api/v1/auth/register           - Register user
POST   /api/v1/auth/refresh            - Refresh token
GET    /api/v1/auth/me                 - Get current user
```

---

## 🚀 Usage Examples

### Step 1: Login and Get Token

```bash
curl -X POST http://localhost:8000/api/v1/auth/login \
  -H "Content-Type: application/json" \
  -d '{
    "username": "testuser",
    "password": "testpass"
  }'
```

**Response:**
```json
{
  "access_token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJ1c2VyX2lkIjoiMTIzNDU2Nzg5MCIsImV4cCI6MTcwMjg1NzY0MX0.signature...",
  "token_type": "Bearer",
  "expires_in": 86400
}
```

### Step 2: Use Token in Protected Requests

**Example: Create a fact**

```bash
TOKEN="<access_token_from_login>"

curl -X POST http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "content": "Example fact",
    "source": "knowledge_base",
    "confidence": 0.95
  }'
```

**Example: List facts**

```bash
curl -X GET http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer $TOKEN"
```

**Example: Get specific fact**

```bash
curl -X GET http://localhost:8000/api/v1/facts/fact-123 \
  -H "Authorization: Bearer $TOKEN"
```

---

## ❌ Error Responses

### No Token Provided

```bash
curl http://localhost:8000/api/v1/facts
```

**Response (401 Unauthorized):**
```json
{
  "error": "Unauthorized",
  "message": "Authorization header with Bearer token required"
}
```

### Invalid Token

```bash
curl http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer invalid_token_12345"
```

**Response (401 Unauthorized):**
```json
{
  "error": "Unauthorized",
  "message": "Invalid or expired token"
}
```

### Expired Token

If your token's 24-hour expiration has passed:

```bash
curl http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer <expired_token>"
```

**Response (401 Unauthorized):**
```json
{
  "error": "Unauthorized",
  "message": "Invalid or expired token"
}
```

**Solution**: Get a new token with `/api/v1/auth/refresh` or login again with `/api/v1/auth/login`

---

## 🔄 Token Refresh

To get a new token before expiration:

```bash
curl -X POST http://localhost:8000/api/v1/auth/refresh \
  -H "Authorization: Bearer <current_token>"
```

**Response:**
```json
{
  "access_token": "<new_token>",
  "token_type": "Bearer",
  "expires_in": 86400
}
```

---

## 🛠️ Implementation Details

### Middleware Code Location

**File**: `backend/src/auth/middleware.rs` (103 lines)

Key components:
- `JwtMiddleware` struct implements Actix `Transform` trait
- `JwtMiddlewareService` handles request interception
- `extract_bearer_token()` parses Authorization header
- `validate_token()` checks JWT signature & expiration
- 401 response with descriptive error messages

### Integration Points

**File**: `backend/src/main.rs`

Protected routes:

```rust
.service(
    web::scope("/facts")
        .wrap(JwtMiddleware)  // ← Apply middleware
        .route("", web::post().to(facts::create_fact))
        .route("", web::get().to(facts::list_facts))
        // ... other routes
)
```

### Module Exports

**File**: `backend/src/auth/mod.rs`

```rust
pub mod middleware;
pub use middleware::JwtMiddleware;
```

---

## 🧪 Testing the Middleware

### Automated Tests

Run the comprehensive test suite:

```bash
bash backend/tests/middleware_tests.sh
```

This script tests:
1. Health check (public - no token)
2. Login endpoint (public - get token)
3. Protected endpoints without token (401)
4. Protected endpoints with valid token (200)
5. Protected endpoints with invalid token (401)
6. All 5 protected scopes

### Manual Testing

**Test 1: Health check (should work)**
```bash
curl http://localhost:8000/api/v1/health
# 200 OK
```

**Test 2: Facts without token (should fail)**
```bash
curl http://localhost:8000/api/v1/facts
# 401 Unauthorized
```

**Test 3: Facts with valid token (should work)**
```bash
TOKEN=$(curl -s -X POST http://localhost:8000/api/v1/auth/login \
  -H "Content-Type: application/json" \
  -d '{"username":"user","password":"pass"}' | \
  grep -o '"access_token":"[^"]*' | cut -d'"' -f4)

curl http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer $TOKEN"
# 200 OK (or response based on data)
```

---

## 🔒 Security Considerations

### Token Security
- **Algorithm**: HMAC-SHA256
- **Secret**: Environment variable `JWT_SECRET` (default: dev key)
- **Expiration**: 24 hours (3600 × 24 = 86400 seconds)
- **Claims**: `user_id` + `exp` (expiration timestamp)

### Production Recommendations
1. **Change JWT_SECRET** in production (not 'dev_secret_key_change_in_production')
2. **Use HTTPS** in production (not HTTP)
3. **Implement rate limiting** on login/refresh endpoints
4. **Add password hashing** (bcrypt/argon2) for registration
5. **Implement token revocation** (blacklist/logout)
6. **Use secure cookies** with HttpOnly flag for token storage
7. **Add CORS** headers for cross-origin requests
8. **Monitor authentication logs** for suspicious activity

---

## 📊 Performance Impact

**Middleware overhead per request**:
- Bearer token extraction: < 1ms
- JWT validation & signature check: 1-2ms
- Total: 1-3ms per protected request

**Optimization strategies**:
1. Cache validated tokens in Redis
2. Implement async token validation
3. Use connection pooling for auth service

---

## 🐛 Troubleshooting

### "Authorization header with Bearer token required"
- **Cause**: Missing Authorization header
- **Solution**: Add `-H "Authorization: Bearer <token>"` to your request

### "Invalid or expired token"
- **Cause**: Token signature invalid or expired
- **Solution**: Get a new token using `/api/v1/auth/refresh` or `/api/v1/auth/login`

### "JWT Manager not configured"
- **Cause**: JwtManager not passed to app data
- **Solution**: Check `src/main.rs` - should have `.app_data(web::Data::new(jwt_manager))`

### Tokens work locally but not in Docker
- **Cause**: JWT_SECRET differs between environments
- **Solution**: Ensure same JWT_SECRET in `.env`, docker-compose, and production

---

## 📚 Related Documentation

- [Week 2 Phase 3](WEEK2_PHASE3.md) - JWT Authentication Implementation
- [Week 2 Phase 4](WEEK2_PHASE4.md) - Middleware Protection (This Phase)
- [STATUS.md](STATUS.md) - Project status and timeline

---

**Last Updated**: 2026-12-04  
**Version**: 1.0 (Phase 4 Complete)
