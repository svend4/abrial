import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';

const origin = new URL(process.env.ABRIAL_BASE_URL || 'http://localhost:3000');
assert.ok(['http:', 'https:'].includes(origin.protocol) && origin.pathname === '/' &&
  !origin.username && !origin.password && !origin.search && !origin.hash, 'Provide a trusted HTTP origin');
const token = process.env.ABRIAL_API_KEY;
assert.ok(token, 'Provide a personal token in ABRIAL_API_KEY');
const seed = process.argv[2] === '--seed';
assert.ok(process.argv.length === (seed ? 3 : 2), 'Usage: node docs/tools/api-example.mjs [--seed]');

async function request(method, route, status, body) {
  const headers = { Authorization: `Bearer ${token}` };
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const response = await fetch(origin.origin + '/api/v1' + route, {
    method, headers, redirect: 'error',
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  assert.equal(response.status, status, `${method} ${route} returned ${response.status}`);
  return status === 204 ? undefined : response.json();
}

assert.equal((await request('GET', '/health', 200)).status, 'healthy');
const name = `documentation-${randomUUID()}`;
const kbId = process.env.ABRIAL_EXAMPLE_KB_ID ||
  (await request('POST', '/kb', 201, { name, is_public: false })).id;
assert.ok(kbId, 'A knowledge base id is required');
const fact = await request('POST', '/facts', 201, {
  kb_id: kbId, entity_id: name, property: 'sample', value: 'blue',
  confidence: 0.9, provenance: 'local documentation example',
});
assert.ok(fact.id, 'Creation must return a fact id');
const route = `/facts/${encodeURIComponent(fact.id)}`;
let keep = false;
try {
  const filter = new URLSearchParams({ kb_id: kbId, q: name, limit: '1', offset: '0' });
  const result = await request('GET', `/facts?${filter}`, 200);
  assert.equal(result.count, 1);
  assert.equal(result.facts[0].id, fact.id);
  assert.equal((await request('PUT', route, 200, { value: 'green' })).value, 'green');
  assert.equal((await request('GET', route, 200)).value, 'green');
  const history = await request('GET', route + '/provenance', 200);
  assert.ok(history.entries.length >= 2, 'Expected recorded creation and update');
  keep = seed;
} finally {
  if (!keep) await request('DELETE', route, 204);
}
if (keep) {
  console.log(`Sample ${name} retained in KB ${kbId}: fact ${fact.id}`);
} else {
  await request('GET', route, 404);
  console.log('Passed: readiness, creation, search, update, history and deletion.');
}
