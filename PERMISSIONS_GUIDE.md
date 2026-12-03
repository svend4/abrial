# Permission System User Guide

## Overview

The Abrial API implements a role-based access control (RBAC) system with three user roles and granular permissions for each resource type.

## User Roles

### 1. Admin
**Default Permissions**: All operations on all resources

```
Facts:
  ✓ read_facts
  ✓ write_facts
  ✓ delete_facts

Knowledge Bases:
  ✓ read_kb
  ✓ write_kb
  ✓ delete_kb

Relationships:
  ✓ read_relationships
  ✓ write_relationships
  ✓ delete_relationships

Special:
  ✓ admin (manage users and permissions)
```

**Use Case**: Project owners, system administrators

### 2. Editor
**Default Permissions**: Read and write operations (no delete)

```
Facts:
  ✓ read_facts
  ✓ write_facts
  ✗ delete_facts

Knowledge Bases:
  ✓ read_kb
  ✓ write_kb
  ✗ delete_kb

Relationships:
  ✓ read_relationships
  ✓ write_relationships
  ✗ delete_relationships
```

**Use Case**: Team members who contribute content

### 3. Viewer
**Default Permissions**: Read-only operations

```
Facts:
  ✓ read_facts
  ✗ write_facts
  ✗ delete_facts

Knowledge Bases:
  ✓ read_kb
  ✗ write_kb
  ✗ delete_kb

Relationships:
  ✓ read_relationships
  ✗ write_relationships
  ✗ delete_relationships
```

**Use Case**: Read-only access for analytics, reporting, or external users

## Permission Checks in API Endpoints

### Facts Endpoints

#### GET /api/v1/facts (List Facts)
- **Required Permission**: `read_facts`
- **Response on Denied**: 403 Forbidden

#### GET /api/v1/facts/{id} (Read Fact)
- **Required Permission**: `read_facts`
- **Response on Denied**: 403 Forbidden

#### POST /api/v1/facts (Create Fact)
- **Required Permission**: `write_facts`
- **Response on Denied**: 403 Forbidden
- **Example**:
```bash
curl -X POST http://localhost:8000/api/v1/facts \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer YOUR_TOKEN" \
  -d '{
    "kb_id": "uuid",
    "entity_id": "entity123",
    "property": "color",
    "value": "red",
    "confidence": 0.95
  }'
```

#### PUT /api/v1/facts/{id} (Update Fact)
- **Required Permission**: `write_facts`
- **Response on Denied**: 403 Forbidden

#### DELETE /api/v1/facts/{id} (Delete Fact)
- **Required Permission**: `delete_facts`
- **Response on Denied**: 403 Forbidden

### Knowledge Base Endpoints

#### GET /api/v1/kb (List KBs)
- **Required Permission**: `read_kb`
- **Response on Denied**: 403 Forbidden

#### GET /api/v1/kb/{id} (Read KB)
- **Required Permission**: `read_kb`
- **Response on Denied**: 403 Forbidden

#### POST /api/v1/kb (Create KB)
- **Required Permission**: `write_kb`
- **Response on Denied**: 403 Forbidden

#### PUT /api/v1/kb/{id} (Update KB)
- **Required Permission**: `write_kb`
- **Response on Denied**: 403 Forbidden

#### DELETE /api/v1/kb/{id} (Delete KB)
- **Required Permission**: `delete_kb`
- **Response on Denied**: 403 Forbidden

### Relationships Endpoints

#### GET /api/v1/relationships (List Relationships)
- **Required Permission**: `read_relationships`
- **Response on Denied**: 403 Forbidden

#### GET /api/v1/relationships/{id} (Read Relationship)
- **Required Permission**: `read_relationships`
- **Response on Denied**: 403 Forbidden

#### POST /api/v1/relationships (Create Relationship)
- **Required Permission**: `write_relationships`
- **Response on Denied**: 403 Forbidden

#### PUT /api/v1/relationships/{id} (Update Relationship)
- **Required Permission**: `write_relationships`
- **Response on Denied**: 403 Forbidden

#### DELETE /api/v1/relationships/{id} (Delete Relationship)
- **Required Permission**: `delete_relationships`
- **Response on Denied**: 403 Forbidden

## Error Responses

### Permission Denied (403 Forbidden)

```json
{
  "code": "FORBIDDEN",
  "message": "You do not have permission to create facts",
  "details": null
}
```

### Authentication Required (401 Unauthorized)

```json
{
  "code": "UNAUTHORIZED",
  "message": "Authorization header with Bearer token required",
  "details": null
}
```

## Rate Limiting

The API implements rate limiting to prevent abuse:

### Rate Limits by Type

1. **IP-Based Limit**: 100 requests per minute per IP address
2. **User-Based Limit**: 1000 requests per hour per authenticated user

### Rate Limit Exceeded (429)

```json
{
  "code": "RATE_LIMIT_EXCEEDED",
  "message": "Rate limit exceeded: 100 requests per minute",
  "retry_after": 60
}
```

**What to Do**:
- Wait the number of seconds specified in `retry_after`
- For IP-based limits, wait at least 60 seconds
- For user-based limits, wait at least 3600 seconds (1 hour)

### Rate Limit Headers

Responses include rate limit information:

```
X-RateLimit-Limit: 100
X-RateLimit-Remaining: 42
X-RateLimit-Reset: 1670000000
```

## Best Practices

### 1. Use Appropriate Roles
- **Admin**: Only for trusted administrators
- **Editor**: For team members who contribute
- **Viewer**: For external stakeholders, analytics, reporting

### 2. Minimize Permissions
Assign the minimum permissions necessary for a user's role:
- Don't make everyone an admin
- Restrict delete permissions to needed staff only
- Use viewer role for read-only integrations

### 3. Handle Rate Limits Gracefully
- Implement exponential backoff when receiving 429
- Monitor your request rate patterns
- Use batch operations to reduce total requests

### 4. Secure Your Tokens
- Never share JWT tokens
- Rotate tokens regularly (default: 24-hour expiration)
- Use HTTPS to prevent token interception
- Store tokens securely on client-side

### 5. API Usage Patterns

#### Viewer Reading Facts
```bash
# Allowed - read operations
curl -X GET http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer VIEWER_TOKEN"

# Denied - write operation
curl -X POST http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer VIEWER_TOKEN" \
  -d '...'
# Returns 403 Forbidden
```

#### Editor Creating Facts
```bash
# Allowed - write operation
curl -X POST http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer EDITOR_TOKEN" \
  -d '...'

# Denied - delete operation
curl -X DELETE http://localhost:8000/api/v1/facts/123 \
  -H "Authorization: Bearer EDITOR_TOKEN"
# Returns 403 Forbidden
```

#### Admin Full Access
```bash
# All operations allowed
curl -X GET http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer ADMIN_TOKEN"

curl -X POST http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer ADMIN_TOKEN" \
  -d '...'

curl -X DELETE http://localhost:8000/api/v1/facts/123 \
  -H "Authorization: Bearer ADMIN_TOKEN"
# All return 200/201/204
```

## Troubleshooting

### "FORBIDDEN" Error When Trying to Create

**Problem**: 403 Forbidden when creating resources

**Causes**:
- User role is "viewer" (read-only)
- Missing `write_*` permission for the resource type
- Token has expired

**Solution**:
- Ask admin to upgrade your role to "editor" or "admin"
- Use a fresh token from login endpoint
- Check your token expiration with `GET /api/v1/auth/me`

### "UNAUTHORIZED" Error

**Problem**: 401 Unauthorized on every request

**Causes**:
- Missing Authorization header
- Malformed Bearer token
- Expired token

**Solution**:
```bash
# Correct format
curl -X GET http://localhost:8000/api/v1/facts \
  -H "Authorization: Bearer YOUR_TOKEN_HERE"

# Get fresh token
curl -X POST http://localhost:8000/api/v1/auth/login \
  -d '{"username":"user","password":"pass"}'
```

### Rate Limit Exceeded

**Problem**: 429 Too Many Requests

**Causes**:
- Exceeded 100 requests per minute (IP-based)
- Exceeded 1000 requests per hour (user-based)
- Making requests from multiple processes

**Solution**:
- Wait at least 60 seconds (1 minute) before retrying
- Implement request batching to reduce total requests
- Use connection pooling if making multiple requests

## Permission Assignment

> **Admin Only**: Permission assignment is handled by administrators

Currently, permissions are assigned based on user role at registration:
- New users register with "viewer" role
- Admin can manually upgrade roles in database
- Future: Web UI for permission management

### How to Change User Role (Admin Only)

```sql
-- Connect to PostgreSQL
psql postgresql://user:password@localhost:5432/abrial

-- View current permissions
SELECT user_id, permissions FROM users WHERE username = 'user123';

-- Update permissions (admin use only)
UPDATE users 
SET permissions = ARRAY['read_facts', 'write_facts', 'read_kb', 'write_kb', 'read_relationships', 'write_relationships']
WHERE username = 'user123';
```

## See Also

- [Architecture Documentation](./docs/ARCHITECTURE.md)
- [API Reference](./docs/API.md)
- [Security Guidelines](./docs/SECURITY.md)
- [Rate Limiting Details](./WEEK2_PHASE5.md)
