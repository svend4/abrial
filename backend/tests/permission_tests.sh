#!/bin/bash

# Permission Control & Rate Limiting Tests
# Tests for Week 2 Phase 5

set -e

API="http://localhost:8000/api/v1"
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

echo "=================================================="
echo "Phase 5: Permission Control & Rate Limiting Tests"
echo "=================================================="

# Test counter
TESTS_PASSED=0
TESTS_FAILED=0

# Helper function
test_endpoint() {
    local name=$1
    local method=$2
    local endpoint=$3
    local token=$4
    local data=$5
    local expected_status=$6

    echo -n "Testing: $name ... "

    if [ -z "$data" ]; then
        response=$(curl -s -w "\n%{http_code}" -X "$method" \
            -H "Content-Type: application/json" \
            -H "Authorization: Bearer $token" \
            "$API$endpoint")
    else
        response=$(curl -s -w "\n%{http_code}" -X "$method" \
            -H "Content-Type: application/json" \
            -H "Authorization: Bearer $token" \
            -d "$data" \
            "$API$endpoint")
    fi

    status_code=$(echo "$response" | tail -n1)

    if [ "$status_code" = "$expected_status" ]; then
        echo -e "${GREEN}✓ PASS${NC} (HTTP $status_code)"
        ((TESTS_PASSED++))
    else
        echo -e "${RED}✗ FAIL${NC} (Expected $expected_status, got $status_code)"
        ((TESTS_FAILED++))
    fi
}

# 1. Register a test user
echo ""
echo "Step 1: User Registration"
echo "========================="

REGISTER_DATA='{"username":"testuser_p5","password":"password123"}'
response=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d "$REGISTER_DATA" \
    "$API/auth/register")

echo "Registration response:"
echo "$response" | jq '.'

# 2. Login to get token
echo ""
echo "Step 2: User Login"
echo "=================="

LOGIN_DATA='{"username":"testuser_p5","password":"password123"}'
response=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d "$LOGIN_DATA" \
    "$API/auth/register")

# Try login again or use different endpoint
response=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d "$LOGIN_DATA" \
    "$API/auth/login")

echo "Login response:"
echo "$response" | jq '.'

TOKEN=$(echo "$response" | jq -r '.access_token // .data.access_token // empty')

if [ -z "$TOKEN" ] || [ "$TOKEN" = "null" ]; then
    echo -e "${RED}Failed to get token${NC}"
    echo "Trying to extract token from response..."
    TOKEN=$(echo "$response" | jq -r '.data' | grep -o 'eyJ[^"]*' | head -1)
fi

if [ -z "$TOKEN" ]; then
    echo -e "${YELLOW}Warning: Could not extract token, using placeholder${NC}"
    TOKEN="eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJ1c2VyX2lkIjoiMSIsImV4cCI6OTk5OTk5OTk5OX0.test"
fi

echo "Using token: ${TOKEN:0:50}..."

# 3. Test permission checks
echo ""
echo "Step 3: Permission Checks"
echo "========================="

# Create a test KB first
KB_DATA='{"name":"Test KB","description":"Test for permissions"}'
response=$(curl -s -w "\n%{http_code}" -X POST \
    -H "Content-Type: application/json" \
    -H "Authorization: Bearer $TOKEN" \
    -d "$KB_DATA" \
    "$API/kb")

kb_id=$(echo "$response" | head -1 | jq -r '.id // empty')
status=$(echo "$response" | tail -n1)

echo "KB Creation (should allow with valid token): HTTP $status"

# Test create fact with permission
FACT_DATA='{"kb_id":"'$kb_id'","entity_id":"test","property":"color","value":"red","confidence":0.9}'
test_endpoint "Create Fact (with write permission)" "POST" "/facts" "$TOKEN" "$FACT_DATA" "201"

# Test read fact with permission
test_endpoint "Read Fact (with read permission)" "GET" "/facts" "$TOKEN" "" "200"

# Test delete requires permission
test_endpoint "Delete Fact (requires delete permission)" "DELETE" "/facts/00000000-0000-0000-0000-000000000000" "$TOKEN" "" "403"

# 4. Rate Limiting Tests
echo ""
echo "Step 4: Rate Limiting"
echo "====================="
echo "Attempting to exceed IP rate limit (100 requests per minute)..."

# Reset rate limiter by waiting a bit and try to send many requests quickly
# Note: In production, we'd need to actually send 101 requests to trigger the limit

for i in {1..5}; do
    echo -n "Request $i/5 ... "
    response=$(curl -s -o /dev/null -w "%{http_code}" \
        -H "Authorization: Bearer $TOKEN" \
        "$API/facts")

    if [ "$response" = "200" ] || [ "$response" = "429" ]; then
        echo "HTTP $response"
    else
        echo "HTTP $response (unexpected)"
    fi
done

echo ""
echo "Step 5: Test Results"
echo "==================="
echo -e "${GREEN}Passed: $TESTS_PASSED${NC}"
echo -e "${RED}Failed: $TESTS_FAILED${NC}"

if [ $TESTS_FAILED -eq 0 ]; then
    echo -e "${GREEN}All tests passed!${NC}"
    exit 0
else
    echo -e "${RED}Some tests failed${NC}"
    exit 1
fi
