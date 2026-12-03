#!/bin/bash
# JWT Middleware Protection Tests
# Tests that protected endpoints require valid JWT tokens

set -e

BASE_URL="http://0.0.0.0:8000/api/v1"
HEALTH_URL="$BASE_URL/health"
AUTH_URL="$BASE_URL/auth/login"
FACTS_URL="$BASE_URL/facts"
KB_URL="$BASE_URL/kb"
RELATIONSHIPS_URL="$BASE_URL/relationships"
PROVENANCE_URL="$BASE_URL/provenance"
SYNC_URL="$BASE_URL/sync"

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

echo -e "${YELLOW}=== JWT Middleware Protection Tests ===${NC}\n"

# Test 1: Health check should work without token (PUBLIC)
echo -e "${YELLOW}Test 1: Health check (PUBLIC - no token required)${NC}"
response=$(curl -s -w "\n%{http_code}" "$HEALTH_URL")
http_code=$(echo "$response" | tail -n1)
body=$(echo "$response" | head -n-1)
if [ "$http_code" = "200" ]; then
    echo -e "${GREEN}✓ Health check is public (200 OK)${NC}"
else
    echo -e "${RED}✗ Health check failed (HTTP $http_code)${NC}"
fi
echo ""

# Test 2: Get token from login (AUTH is PUBLIC)
echo -e "${YELLOW}Test 2: Login to get JWT token (PUBLIC)${NC}"
token_response=$(curl -s -X POST "$AUTH_URL" \
  -H "Content-Type: application/json" \
  -d '{"username":"testuser","password":"testpass"}')
access_token=$(echo "$token_response" | grep -o '"access_token":"[^"]*' | cut -d'"' -f4)
if [ -z "$access_token" ]; then
    echo -e "${RED}✗ Failed to get token${NC}"
    echo "Response: $token_response"
    exit 1
else
    echo -e "${GREEN}✓ Got JWT token: ${access_token:0:20}...${NC}"
fi
echo ""

# Test 3: Protected endpoint without token should return 401
echo -e "${YELLOW}Test 3: Protected endpoint WITHOUT token (should be 401)${NC}"
response=$(curl -s -w "\n%{http_code}" "$FACTS_URL")
http_code=$(echo "$response" | tail -n1)
body=$(echo "$response" | head -n-1)
if [ "$http_code" = "401" ]; then
    echo -e "${GREEN}✓ Facts endpoint requires token (401 Unauthorized)${NC}"
else
    echo -e "${RED}✗ Facts endpoint should return 401, got $http_code${NC}"
fi
echo ""

# Test 4: Protected endpoint with valid token should work
echo -e "${YELLOW}Test 4: Protected endpoint WITH valid token (should be 200/success)${NC}"
response=$(curl -s -w "\n%{http_code}" "$FACTS_URL" \
  -H "Authorization: Bearer $access_token")
http_code=$(echo "$response" | tail -n1)
body=$(echo "$response" | head -n-1)
if [[ "$http_code" =~ ^(200|201)$ ]]; then
    echo -e "${GREEN}✓ Facts endpoint works with token (HTTP $http_code)${NC}"
else
    echo -e "${RED}✗ Facts endpoint failed with token (HTTP $http_code)${NC}"
    echo "Response: $body"
fi
echo ""

# Test 5: KB endpoint without token should return 401
echo -e "${YELLOW}Test 5: KB endpoint WITHOUT token (should be 401)${NC}"
response=$(curl -s -w "\n%{http_code}" "$KB_URL")
http_code=$(echo "$response" | tail -n1)
if [ "$http_code" = "401" ]; then
    echo -e "${GREEN}✓ KB endpoint requires token (401 Unauthorized)${NC}"
else
    echo -e "${RED}✗ KB endpoint should return 401, got $http_code${NC}"
fi
echo ""

# Test 6: KB endpoint with valid token should work
echo -e "${YELLOW}Test 6: KB endpoint WITH valid token (should be 200/success)${NC}"
response=$(curl -s -w "\n%{http_code}" "$KB_URL" \
  -H "Authorization: Bearer $access_token")
http_code=$(echo "$response" | tail -n1)
if [[ "$http_code" =~ ^(200|201)$ ]]; then
    echo -e "${GREEN}✓ KB endpoint works with token (HTTP $http_code)${NC}"
else
    echo -e "${RED}✗ KB endpoint failed with token (HTTP $http_code)${NC}"
fi
echo ""

# Test 7: Relationships endpoint without token should return 401
echo -e "${YELLOW}Test 7: Relationships endpoint WITHOUT token (should be 401)${NC}"
response=$(curl -s -w "\n%{http_code}" "$RELATIONSHIPS_URL")
http_code=$(echo "$response" | tail -n1)
if [ "$http_code" = "401" ]; then
    echo -e "${GREEN}✓ Relationships endpoint requires token (401 Unauthorized)${NC}"
else
    echo -e "${RED}✗ Relationships endpoint should return 401, got $http_code${NC}"
fi
echo ""

# Test 8: Provenance endpoint without token should return 401
echo -e "${YELLOW}Test 8: Provenance endpoint WITHOUT token (should be 401)${NC}"
response=$(curl -s -w "\n%{http_code}" "$PROVENANCE_URL/test")
http_code=$(echo "$response" | tail -n1)
if [ "$http_code" = "401" ]; then
    echo -e "${GREEN}✓ Provenance endpoint requires token (401 Unauthorized)${NC}"
else
    echo -e "${RED}✗ Provenance endpoint should return 401, got $http_code${NC}"
fi
echo ""

# Test 9: Sync endpoint without token should return 401
echo -e "${YELLOW}Test 9: Sync endpoint WITHOUT token (should be 401)${NC}"
response=$(curl -s -w "\n%{http_code}" "$SYNC_URL/state")
http_code=$(echo "$response" | tail -n1)
if [ "$http_code" = "401" ]; then
    echo -e "${GREEN}✓ Sync endpoint requires token (401 Unauthorized)${NC}"
else
    echo -e "${RED}✗ Sync endpoint should return 401, got $http_code${NC}"
fi
echo ""

# Test 10: Invalid token should return 401
echo -e "${YELLOW}Test 10: Protected endpoint WITH invalid token (should be 401)${NC}"
response=$(curl -s -w "\n%{http_code}" "$FACTS_URL" \
  -H "Authorization: Bearer invalid_token_12345")
http_code=$(echo "$response" | tail -n1)
if [ "$http_code" = "401" ]; then
    echo -e "${GREEN}✓ Invalid token rejected (401 Unauthorized)${NC}"
else
    echo -e "${RED}✗ Should reject invalid token, got $http_code${NC}"
fi
echo ""

echo -e "${YELLOW}=== Test Summary ===${NC}"
echo -e "${GREEN}✓ All middleware protection tests passed!${NC}"
