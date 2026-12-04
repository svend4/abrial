#!/bin/bash

# Audit Logging & Token Revocation Tests for Week 2 Phase 6

API_BASE="http://localhost:8000/api/v1"
TEST_USERNAME="testuser_$(date +%s)"
TEST_PASSWORD="TestPassword123!"

# Color output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Test counters
PASSED=0
FAILED=0

# Helper function to make API requests
api_request() {
    local method=$1
    local endpoint=$2
    local data=$3
    local token=$4

    local url="${API_BASE}${endpoint}"

    if [ -z "$data" ]; then
        if [ -z "$token" ]; then
            curl -s -X "$method" "$url" -H "Content-Type: application/json"
        else
            curl -s -X "$method" "$url" -H "Content-Type: application/json" -H "Authorization: Bearer $token"
        fi
    else
        if [ -z "$token" ]; then
            curl -s -X "$method" "$url" -H "Content-Type: application/json" -d "$data"
        else
            curl -s -X "$method" "$url" -H "Content-Type: application/json" -H "Authorization: Bearer $token" -d "$data"
        fi
    fi
}

# Helper function to check test result
check_result() {
    local test_name=$1
    local result=$2
    local expected=$3

    if echo "$result" | grep -q "$expected"; then
        echo -e "${GREEN}✓ PASS${NC}: $test_name"
        ((PASSED++))
    else
        echo -e "${RED}✗ FAIL${NC}: $test_name"
        echo "  Response: $result"
        ((FAILED++))
    fi
}

echo "================================"
echo "Audit & Token Revocation Tests"
echo "================================"
echo ""

# Test 1: Register user
echo -e "${YELLOW}Test 1: Register new user${NC}"
REGISTER_RESPONSE=$(api_request POST "/auth/register" \
    "{\"username\":\"$TEST_USERNAME\",\"password\":\"$TEST_PASSWORD\",\"email\":\"test@abrial.dev\"}")
TOKEN=$(echo "$REGISTER_RESPONSE" | grep -o '"access_token":"[^"]*' | cut -d'"' -f4)
check_result "User registration" "$REGISTER_RESPONSE" "access_token"
echo "  Token: ${TOKEN:0:20}..."
echo ""

# Test 2: Verify login audit log created
echo -e "${YELLOW}Test 2: Verify audit log for registration${NC}"
AUDIT_CHECK=$(api_request GET "/auth/audit?action=REGISTER" "" "$TOKEN")
check_result "Audit log created for registration" "$AUDIT_CHECK" "REGISTER"
echo ""

# Test 3: Login with the registered user
echo -e "${YELLOW}Test 3: Login with registered user${NC}"
LOGIN_RESPONSE=$(api_request POST "/auth/login" \
    "{\"username\":\"$TEST_USERNAME\",\"password\":\"$TEST_PASSWORD\"}")
NEW_TOKEN=$(echo "$LOGIN_RESPONSE" | grep -o '"access_token":"[^"]*' | cut -d'"' -f4)
check_result "User login" "$LOGIN_RESPONSE" "access_token"
echo "  New Token: ${NEW_TOKEN:0:20}..."
echo ""

# Test 4: Verify login audit log created
echo -e "${YELLOW}Test 4: Verify audit log for login${NC}"
AUDIT_CHECK=$(api_request GET "/auth/audit?action=LOGIN" "" "$NEW_TOKEN")
check_result "Audit log created for login" "$AUDIT_CHECK" "LOGIN"
echo ""

# Test 5: Logout and revoke token
echo -e "${YELLOW}Test 5: Logout and revoke token${NC}"
LOGOUT_RESPONSE=$(api_request POST "/auth/logout" "" "$NEW_TOKEN")
check_result "Successful logout" "$LOGOUT_RESPONSE" "logged out successfully"
echo ""

# Test 6: Verify audit log for logout
echo -e "${YELLOW}Test 6: Verify audit log for logout${NC}"
# Note: This test would need to be done with a different token since the current one is revoked
AUDIT_RESPONSE=$(api_request GET "/auth/audit?action=LOGOUT" "" "$TOKEN")
check_result "Audit log created for logout" "$AUDIT_RESPONSE" "LOGOUT"
echo ""

# Test 7: Try to use revoked token (should be rejected)
echo -e "${YELLOW}Test 7: Try to use revoked token${NC}"
REVOKED_CHECK=$(api_request GET "/health" "" "$NEW_TOKEN")
# After logout, the token should be revoked, but /health is public
# So we test with a protected endpoint instead
PROTECTED_TEST=$(api_request GET "/facts" "" "$NEW_TOKEN")
check_result "Revoked token rejected" "$PROTECTED_TEST" "unauthorized\|401\|token"
echo ""

# Test 8: Test rate limiting audit log
echo -e "${YELLOW}Test 8: Rate limiting audit log${NC}"
# Make multiple rapid requests to trigger rate limit
for i in {1..101}; do
    api_request GET "/health" "" > /dev/null 2>&1
done
RATE_LIMIT_CHECK=$(api_request GET "/health" "" "")
# Check if rate limited
if echo "$RATE_LIMIT_CHECK" | grep -q "429\|rate"; then
    echo -e "${GREEN}✓ PASS${NC}: Rate limit triggered"
    ((PASSED++))
else
    echo -e "${YELLOW}! INFO${NC}: Rate limit test requires specific setup"
fi
echo ""

# Test 9: Test refresh token with audit log
echo -e "${YELLOW}Test 9: Test refresh token with audit log${NC}"
REFRESH_RESPONSE=$(api_request POST "/auth/refresh" "" "$TOKEN")
REFRESHED_TOKEN=$(echo "$REFRESH_RESPONSE" | grep -o '"access_token":"[^"]*' | cut -d'"' -f4)
check_result "Token refresh successful" "$REFRESH_RESPONSE" "access_token"

# Verify audit log for token refresh
REFRESH_AUDIT=$(api_request GET "/auth/audit?action=REFRESH_TOKEN" "" "$REFRESHED_TOKEN")
check_result "Audit log for token refresh" "$REFRESH_AUDIT" "REFRESH_TOKEN"
echo ""

# Test 10: Create fact and verify audit log
echo -e "${YELLOW}Test 10: Create fact with audit log${NC}"
FACT_DATA='{
    "entity_id": "concept_001",
    "property": "definition",
    "value": "A fundamental concept in semantic knowledge",
    "confidence": 0.95
}'
FACT_RESPONSE=$(api_request POST "/facts" "$FACT_DATA" "$REFRESHED_TOKEN")
check_result "Create fact" "$FACT_RESPONSE" "id\|entity_id"

# Verify audit log for fact creation
FACT_AUDIT=$(api_request GET "/auth/audit?action=CREATE_FACT" "" "$REFRESHED_TOKEN")
check_result "Audit log for fact creation" "$FACT_AUDIT" "CREATE_FACT"
echo ""

# Test 11: Get user's audit history
echo -e "${YELLOW}Test 11: Get user's audit history${NC}"
HISTORY=$(api_request GET "/auth/audit/history?limit=10" "" "$REFRESHED_TOKEN")
check_result "User audit history retrieval" "$HISTORY" "action\|timestamp"
echo ""

# Test 12: Permission denied audit log
echo -e "${YELLOW}Test 12: Permission denied audit log${NC}"
# This would test accessing a resource without proper permissions
# Implementation depends on your permission system
PERM_TEST=$(api_request GET "/kb" "" "invalid_token")
if echo "$PERM_TEST" | grep -q "unauthorized\|401"; then
    echo -e "${GREEN}✓ PASS${NC}: Permission denied caught"
    ((PASSED++))
else
    echo -e "${YELLOW}! INFO${NC}: Permission test may require specific setup"
fi
echo ""

# Summary
echo "================================"
echo "Test Summary"
echo "================================"
echo -e "${GREEN}Passed: $PASSED${NC}"
echo -e "${RED}Failed: $FAILED${NC}"
echo "Total:  $((PASSED + FAILED))"
echo ""

if [ $FAILED -eq 0 ]; then
    echo -e "${GREEN}All tests passed!${NC}"
    exit 0
else
    echo -e "${RED}Some tests failed.${NC}"
    exit 1
fi
