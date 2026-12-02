# PHASE 3 TESTING GUIDE
**Date:** 2026-12-02  
**Status:** Ready for Manual Testing

---

## 🧪 Testing Plan

### Manual Tests (Priority 1)

#### Authentication System
```bash
# Test 1: Login with admin credentials
curl -X POST http://localhost:8000/api/v1/auth/login \
  -H "Content-Type: application/json" \
  -d '{"email":"admin@abrial.dev","password":"admin123"}'

Expected: Returns token and user object with roles [admin, editor, viewer]

# Test 2: Login with invalid credentials
curl -X POST http://localhost:8000/api/v1/auth/login \
  -H "Content-Type: application/json" \
  -d '{"email":"admin@abrial.dev","password":"wrong"}'

Expected: 401 Unauthorized error

# Test 3: Refresh token
curl -X POST http://localhost:8000/api/v1/auth/refresh \
  -H "Content-Type: application/json" \
  -d '{"token":"<your_token_here>"}'

Expected: Returns new token
```

#### Protected Fact Endpoints
```bash
# Test 4: Create fact (requires editor role)
TOKEN="<token_from_login>"
curl -X POST http://localhost:8000/api/v1/facts \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $TOKEN" \
  -d '{
    "kb_id":"kb-001",
    "entity_id":"NewEntity",
    "property":"test_property",
    "value":true,
    "confidence":0.85
  }'

Expected: 201 Created with new fact data

# Test 5: Get fact with provenance
curl http://localhost:8000/api/v1/facts/fact-001

Expected: Fact data with provenance_chain array

# Test 6: Update fact (requires editor role)
curl -X PUT http://localhost:8000/api/v1/facts/fact-001 \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $TOKEN" \
  -d '{
    "entity_id":"UpdatedEntity",
    "property":"updated_property",
    "value":false,
    "confidence":0.9
  }'

Expected: 200 OK with updated fact

# Test 7: Delete fact (requires admin role)
curl -X DELETE http://localhost:8000/api/v1/facts/fact-001 \
  -H "Authorization: Bearer $TOKEN"

Expected: 200 OK with success message
```

#### Authorization Testing
```bash
# Test 8: Editor trying to delete (should fail)
TOKEN_EDITOR="<editor_token>"
curl -X DELETE http://localhost:8000/api/v1/facts/fact-002 \
  -H "Authorization: Bearer $TOKEN_EDITOR"

Expected: 403 Forbidden

# Test 9: Viewer trying to edit (should fail)
TOKEN_VIEWER="<viewer_token>"
curl -X POST http://localhost:8000/api/v1/facts \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $TOKEN_VIEWER" \
  -d '{"entity_id":"Test","property":"prop","value":true,"confidence":0.8}'

Expected: 403 Forbidden
```

---

### Frontend Testing (UI)

#### Login Flow
- [ ] Login screen displays with test users listed
- [ ] Login with admin@abrial.dev/admin123 succeeds
- [ ] Token saved to localStorage
- [ ] User info and logout button appear in header
- [ ] Logout clears token and returns to login

#### Provenance Viewer
- [ ] Provenance page loads
- [ ] Can enter fact ID
- [ ] Shows all 5 provenance levels
- [ ] Icons and descriptions display correctly
- [ ] Timestamps formatted properly

#### Fact Editor
- [ ] Create fact form displays
- [ ] All input fields work (entity_id, property, value, confidence)
- [ ] Value type selector changes input type
- [ ] Confidence slider works (0-100%)
- [ ] Submit creates new fact with 201 response
- [ ] Success message appears

#### Role-Based Access
- [ ] Admin user sees all features
- [ ] Editor user sees create/edit but not delete
- [ ] Viewer user sees read-only interface

---

## 🚀 Test Execution Steps

### Step 1: Start Backend
```bash
cd C:\xampp\htdocs\01\ab
npm install  # if not done
node backend-semantic.js
```

Expected output:
```
╔════════════════════════════════════════════════════════════╗
║   🔍 Abrial Semantic Search Server (Phase 3) 🔍           ║
╚════════════════════════════════════════════════════════════╝
...
✅ Ready for requests!
```

### Step 2: Start Frontend
```bash
cd C:\xampp\htdocs\01\ab\frontend
npm install  # if not done
npm start
```

Expected: React app opens at http://localhost:3000

### Step 3: Test Login
- Browser loads login screen
- Enter admin@abrial.dev / admin123
- Click Login
- Should redirect to dashboard

### Step 4: Test Protected Routes
- Click "Editor" tab → FactEditor displays
- Click "Provenance" tab → ProvenanceViewer displays
- Try operations based on role

### Step 5: Test API Directly (curl tests from above)

---

## ✅ Success Criteria

| Component | Requirement | Status |
|-----------|------------|--------|
| Authentication | Users can login with JWT | ⏳ Testing |
| Authorization | Roles enforce permissions | ⏳ Testing |
| Token Refresh | Tokens can be refreshed | ⏳ Testing |
| Provenance | 5-level transparency works | ⏳ Testing |
| Fact Editor | Can create/edit/delete | ⏳ Testing |
| UI Integration | Components render correctly | ⏳ Testing |
| Error Handling | Errors display to user | ⏳ Testing |
| Performance | All requests <200ms | ⏳ Testing |

---

## 🐛 Known Issues

None yet - phase just implemented.

---

## 📋 Test Results Template

```
Test Date: 2026-12-02
Backend: OK / FAIL
Frontend: OK / FAIL
Login: OK / FAIL
Authorization: OK / FAIL
Provenance: OK / FAIL
FactEditor: OK / FAIL
Performance: OK / FAIL

Notes:
- <observation 1>
- <observation 2>
```

---

## 🔄 Continuous Testing

After Phase 3 implementation:
1. Run all tests from "Testing Plan" section
2. Verify localStorage persistence
3. Test with different browsers
4. Test on mobile viewport
5. Run performance profiling

---

**Ready to proceed with testing!** 🚀
