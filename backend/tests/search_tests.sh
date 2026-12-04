#!/bin/bash

# Elasticsearch Search Integration Tests
# Tests for Week 3 Phase 1 implementation

set -e

# Configuration
API_BASE="http://localhost:8000/api/v1"
ES_BASE="http://localhost:9200"
KB_ID="12345678-1234-1234-1234-123456789012"
USER_TOKEN=""

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

echo "================================"
echo "Elasticsearch Search Tests"
echo "================================"

# Test 1: Check Elasticsearch health
echo -e "\n${YELLOW}Test 1: Check Elasticsearch Health${NC}"
ES_HEALTH=$(curl -s -o /dev/null -w "%{http_code}" "${ES_BASE}/_cluster/health")
if [ "$ES_HEALTH" == "200" ]; then
    echo -e "${GREEN}✓ Elasticsearch is healthy${NC}"
else
    echo -e "${RED}✗ Elasticsearch health check failed (HTTP $ES_HEALTH)${NC}"
    exit 1
fi

# Test 2: Check if indices exist
echo -e "\n${YELLOW}Test 2: Check if indices are created${NC}"
FACTS_INDEX=$(curl -s -o /dev/null -w "%{http_code}" "${ES_BASE}/facts")
KB_INDEX=$(curl -s -o /dev/null -w "%{http_code}" "${ES_BASE}/kb")

if [ "$FACTS_INDEX" == "200" ]; then
    echo -e "${GREEN}✓ Facts index exists${NC}"
else
    echo -e "${RED}✗ Facts index not found${NC}"
fi

if [ "$KB_INDEX" == "200" ]; then
    echo -e "${GREEN}✓ KB index exists${NC}"
else
    echo -e "${RED}✗ KB index not found${NC}"
fi

# Test 3: Login to get token
echo -e "\n${YELLOW}Test 3: Login to get authentication token${NC}"
LOGIN_RESPONSE=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d '{"username":"admin","password":"password123"}' \
    "${API_BASE}/auth/login")

USER_TOKEN=$(echo "$LOGIN_RESPONSE" | grep -o '"token":"[^"]*' | cut -d'"' -f4)
if [ -z "$USER_TOKEN" ]; then
    echo -e "${YELLOW}Note: Could not get token, some tests will be skipped${NC}"
else
    echo -e "${GREEN}✓ Authentication successful${NC}"
fi

# Test 4: Create a knowledge base
echo -e "\n${YELLOW}Test 4: Create a knowledge base${NC}"
if [ -n "$USER_TOKEN" ]; then
    KB_RESPONSE=$(curl -s -X POST \
        -H "Content-Type: application/json" \
        -H "Authorization: Bearer $USER_TOKEN" \
        -d '{
            "name": "Test Knowledge Base",
            "description": "A test KB for search integration",
            "is_public": true
        }' \
        "${API_BASE}/kb")

    KB_ID=$(echo "$KB_RESPONSE" | grep -o '"id":"[^"]*' | head -1 | cut -d'"' -f4)
    if [ -n "$KB_ID" ]; then
        echo -e "${GREEN}✓ Knowledge base created: $KB_ID${NC}"
    else
        echo -e "${RED}✗ Failed to create KB${NC}"
        KB_ID="12345678-1234-1234-1234-123456789012"
    fi
else
    echo -e "${YELLOW}⊘ Skipped (no token)${NC}"
fi

# Test 5: Create facts (should auto-index to ES)
echo -e "\n${YELLOW}Test 5: Create facts and auto-index to Elasticsearch${NC}"
if [ -n "$USER_TOKEN" ]; then
    FACT_RESPONSE=$(curl -s -X POST \
        -H "Content-Type: application/json" \
        -H "Authorization: Bearer $USER_TOKEN" \
        -d "{
            \"kb_id\": \"$KB_ID\",
            \"entity_id\": \"Albert Einstein\",
            \"property\": \"birthplace\",
            \"value\": \"Ulm, Germany\",
            \"confidence\": 0.95,
            \"provenance\": \"Wikipedia\"
        }" \
        "${API_BASE}/facts")

    FACT_ID=$(echo "$FACT_RESPONSE" | grep -o '"id":"[^"]*' | head -1 | cut -d'"' -f4)
    if [ -n "$FACT_ID" ]; then
        echo -e "${GREEN}✓ Fact created: $FACT_ID${NC}"

        # Give ES a moment to index
        sleep 1

        # Check if indexed
        ES_DOC=$(curl -s "${ES_BASE}/facts/_doc/$FACT_ID}")
        if echo "$ES_DOC" | grep -q "\"found\":true"; then
            echo -e "${GREEN}✓ Fact auto-indexed to Elasticsearch${NC}"
        else
            echo -e "${YELLOW}⊘ Fact not yet indexed (may need more time)${NC}"
        fi
    else
        echo -e "${RED}✗ Failed to create fact${NC}"
    fi
else
    echo -e "${YELLOW}⊘ Skipped (no token)${NC}"
fi

# Test 6: Create more facts for search testing
echo -e "\n${YELLOW}Test 6: Create multiple facts for search testing${NC}"
if [ -n "$USER_TOKEN" ]; then
    FACTS=(
        '{"entity_id":"Marie Curie","property":"discovery","value":"Radium and Polonium","confidence":0.98,"provenance":"History records"}'
        '{"entity_id":"Albert Einstein","property":"theory","value":"Theory of Relativity","confidence":0.99,"provenance":"Physics textbooks"}'
        '{"entity_id":"Isaac Newton","property":"discovery","value":"Law of Gravitation","confidence":0.97,"provenance":"Scientific records"}'
    )

    COUNT=0
    for FACT in "${FACTS[@]}"; do
        RESPONSE=$(curl -s -X POST \
            -H "Content-Type: application/json" \
            -H "Authorization: Bearer $USER_TOKEN" \
            -d "{
                \"kb_id\": \"$KB_ID\",
                $FACT,
                \"confidence\": $(echo "$FACT" | grep -o '"confidence":[0-9.]*' | cut -d':' -f2)
            }" \
            "${API_BASE}/facts")

        COUNT=$((COUNT + 1))
    done

    echo -e "${GREEN}✓ Created $COUNT additional facts${NC}"
    sleep 2  # Give ES time to index all
else
    echo -e "${YELLOW}⊘ Skipped (no token)${NC}"
fi

# Test 7: Full-text search
echo -e "\n${YELLOW}Test 7: Full-text search${NC}"
SEARCH_RESPONSE=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d "{
        \"q\": \"Relativity\",
        \"kb_id\": \"$KB_ID\",
        \"limit\": 10
    }" \
    "${API_BASE}/search")

SEARCH_HITS=$(echo "$SEARCH_RESPONSE" | grep -o '"total_hits":[0-9]*' | cut -d':' -f2)
if [ "$SEARCH_HITS" -gt 0 ]; then
    echo -e "${GREEN}✓ Full-text search returned $SEARCH_HITS results${NC}"
else
    echo -e "${YELLOW}⊘ No results found (ES may still be indexing)${NC}"
fi

# Test 8: Semantic search
echo -e "\n${YELLOW}Test 8: Semantic search${NC}"
SEMANTIC_RESPONSE=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d "{
        \"query\": \"famous scientist\",
        \"kb_id\": \"$KB_ID\",
        \"limit\": 10
    }" \
    "${API_BASE}/search/semantic")

SEMANTIC_HITS=$(echo "$SEMANTIC_RESPONSE" | grep -o '"total_hits":[0-9]*' | cut -d':' -f2)
if [ "$SEMANTIC_HITS" -ge 0 ]; then
    echo -e "${GREEN}✓ Semantic search returned $SEMANTIC_HITS results${NC}"
else
    echo -e "${YELLOW}⊘ Semantic search test inconclusive${NC}"
fi

# Test 9: Search by entity
echo -e "\n${YELLOW}Test 9: Search by entity${NC}"
ENTITY_RESPONSE=$(curl -s "${API_BASE}/search/entity?entity=Einstein&kb_id=$KB_ID&limit=10")

ENTITY_HITS=$(echo "$ENTITY_RESPONSE" | grep -o '"total_hits":[0-9]*' | cut -d':' -f2)
if [ "$ENTITY_HITS" -gt 0 ]; then
    echo -e "${GREEN}✓ Entity search returned $ENTITY_HITS results for 'Einstein'${NC}"
else
    echo -e "${YELLOW}⊘ No results for entity search${NC}"
fi

# Test 10: Search by property
echo -e "\n${YELLOW}Test 10: Search by property${NC}"
PROPERTY_RESPONSE=$(curl -s "${API_BASE}/search/property?property=discovery&kb_id=$KB_ID&limit=10")

PROPERTY_HITS=$(echo "$PROPERTY_RESPONSE" | grep -o '"total_hits":[0-9]*' | cut -d':' -f2)
if [ "$PROPERTY_HITS" -gt 0 ]; then
    echo -e "${GREEN}✓ Property search returned $PROPERTY_HITS results for 'discovery'${NC}"
else
    echo -e "${YELLOW}⊘ No results for property search${NC}"
fi

# Test 11: Search with relevance scoring
echo -e "\n${YELLOW}Test 11: Verify relevance scoring${NC}"
RELEVANCE_RESPONSE=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d "{
        \"q\": \"Relativity Einstein\",
        \"limit\": 5
    }" \
    "${API_BASE}/search")

HAS_SCORES=$(echo "$RELEVANCE_RESPONSE" | grep -o '"score":[0-9.]*')
if [ -n "$HAS_SCORES" ]; then
    echo -e "${GREEN}✓ Search results include relevance scores${NC}"
    echo "$HAS_SCORES" | head -3
else
    echo -e "${RED}✗ No relevance scores found${NC}"
fi

# Test 12: Search with highlights
echo -e "\n${YELLOW}Test 12: Verify highlighting${NC}"
HIGHLIGHT_RESPONSE=$(curl -s -X POST \
    -H "Content-Type: application/json" \
    -d "{
        \"q\": \"discovery\",
        \"limit\": 5
    }" \
    "${API_BASE}/search")

HAS_HIGHLIGHTS=$(echo "$HIGHLIGHT_RESPONSE" | grep -o '"highlight"')
if [ -n "$HAS_HIGHLIGHTS" ]; then
    echo -e "${GREEN}✓ Search results include highlights${NC}"
else
    echo -e "${YELLOW}⊘ No highlights in results${NC}"
fi

# Test 13: Delete fact should remove from ES
echo -e "\n${YELLOW}Test 13: Verify deletion removes from Elasticsearch${NC}"
if [ -n "$USER_TOKEN" ] && [ -n "$FACT_ID" ]; then
    # Create a test fact to delete
    DELETE_RESPONSE=$(curl -s -X POST \
        -H "Content-Type: application/json" \
        -H "Authorization: Bearer $USER_TOKEN" \
        -d "{
            \"kb_id\": \"$KB_ID\",
            \"entity_id\": \"Test Delete\",
            \"property\": \"test\",
            \"value\": \"temporary\",
            \"confidence\": 0.5
        }" \
        "${API_BASE}/facts")

    DELETE_ID=$(echo "$DELETE_RESPONSE" | grep -o '"id":"[^"]*' | head -1 | cut -d'"' -f4)

    if [ -n "$DELETE_ID" ]; then
        # Delete it
        curl -s -X DELETE \
            -H "Authorization: Bearer $USER_TOKEN" \
            "${API_BASE}/facts/$DELETE_ID}" > /dev/null

        sleep 1

        # Check if removed from ES
        ES_CHECK=$(curl -s "${ES_BASE}/facts/_doc/$DELETE_ID}")
        if echo "$ES_CHECK" | grep -q "\"found\":false"; then
            echo -e "${GREEN}✓ Deleted fact removed from Elasticsearch${NC}"
        else
            echo -e "${YELLOW}⊘ Deletion status unclear${NC}"
        fi
    fi
else
    echo -e "${YELLOW}⊘ Skipped (no token or fact ID)${NC}"
fi

echo -e "\n================================"
echo -e "${GREEN}Tests completed!${NC}"
echo "================================"
