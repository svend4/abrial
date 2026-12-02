import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { inflateRawSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

process.chdir(fileURLToPath(new URL('../..', import.meta.url)));
const paths = execFileSync('git', ['ls-files', '-co', '--exclude-standard', '-z'], { encoding: 'utf8' })
  .split('\0').filter(Boolean);
const issues = [];
const normalize = data => data.toString('utf8').replace(/\r\n/g, '\n');

function checkLink(file, lineNumber, url) {
  if (!url || /^(?:[a-z][\w+.-]*:|\/\/|#)/i.test(url)) return;
  const [relative] = url.split(/[?#]/);
  if (!relative) return;
  let target;
  try {
    target = path.resolve(path.dirname(file), decodeURIComponent(relative).replaceAll('\\', '/'));
  } catch {
    issues.push(file + ':' + lineNumber + ' invalid URL ' + url);
    return;
  }
  if (!fs.existsSync(target)) issues.push(file + ':' + lineNumber + ' missing ' + url);
}

for (const file of paths.filter(f => /\.md$/i.test(f) && fs.existsSync(f))) {
  // The audit is an immutable record with references to its original snapshot.
  if (file === 'AUDIT_2026-12-02.md') continue;
  let fence = '';
  for (const [i, line] of normalize(fs.readFileSync(file)).split('\n').entries()) {
    const marker = /^\s*(\x60+|~+)/.exec(line)?.[1];
    if (marker && marker.length >= 3) {
      if (!fence) fence = marker;
      else if (marker[0] === fence[0] && marker.length >= fence.length) fence = '';
      continue;
    }
    if (fence) continue;
    for (const [, quoted, plain] of line.matchAll(/\]\(\s*(?:<([^>]+)>|([^\s)]+))(?:\s+["'][^)]*["'])?\s*\)/g)) {
      checkLink(file, i + 1, quoted || plain);
    }
  }
}

const archiveDir = 'abrial_doc-2006-12-17/doc';
const decoded = new TextDecoder('windows-1251');
const glossaryFile = archiveDir + '/glo.htm';
const glossaryAnchors = new Set(fs.existsSync(glossaryFile) ? Array.from(fs.readFileSync(glossaryFile, 'utf8').matchAll(/\bid="([^"]+)"/g), m => m[1]) : []);
for (const name of fs.readdirSync(archiveDir).filter(f => /\.htm$/i.test(f))) {
  const file = archiveDir + '/' + name;
  const html = decoded.decode(fs.readFileSync(file));
  // Match real navigation and image elements, not escaped HTML examples in PRE text.
  for (const tag of html.matchAll(/<(?:a|img)\b[^<>]*>/gi)) {
    const line = html.slice(0, tag.index).split('\n').length;
    for (const attr of tag[0].matchAll(/\s(?:href|src)\s*=\s*(["'])([^"'<>]*)\1/gi)) {
      checkLink(file, line, attr[2]);
      const glossary = /^glo\.htm#([\w-]+)$/i.exec(attr[2]);
      if (glossary && !glossaryAnchors.has(glossary[1])) issues.push(file + ':' + line + ' missing glossary anchor ' + glossary[1]);
    }
  }
}

const original = fs.readFileSync('abrial_doc-2006-12-17.zip');
assert.equal(createHash('sha256').update(original).digest('hex'),
  '77b27d1b1fa4745c57c2a84602bbae873d4f50e7f6b18f3569144be633f72e51',
  'Original historical distribution changed');

// Read the ZIP central directory to compare the downloadable research bundle with docs/.
const zip = fs.readFileSync('Abrial_Complete_Analysis_2026.zip');
const end = zip.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
assert.ok(end >= 0, 'Missing ZIP directory');
const expected = new Set(fs.readdirSync('Abrial_Complete_Analysis_2026').filter(f => f.endsWith('.md')));
const seen = new Set();
let offset = zip.readUInt32LE(end + 16);
for (let i = 0; i < zip.readUInt16LE(end + 10); i++) {
  assert.equal(zip.readUInt32LE(offset), 0x02014b50);
  const nameLength = zip.readUInt16LE(offset + 28);
  const entry = zip.subarray(offset + 46, offset + 46 + nameLength).toString('utf8');
  const local = zip.readUInt32LE(offset + 42);
  const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
  const bytes = zip.subarray(start, start + zip.readUInt32LE(offset + 20));
  const compression = zip.readUInt16LE(offset + 10);
  assert.ok(compression === 0 || compression === 8, 'Unsupported ZIP compression');
  if (!expected.has(entry) || seen.has(entry)) issues.push('Unexpected archive entry: ' + entry);
  else {
    const bytesOut = compression === 8 ? inflateRawSync(bytes) : bytes;
    const canonical = normalize(fs.readFileSync('docs/' + entry));
    if (normalize(bytesOut) !== canonical) issues.push('Stale archive entry: ' + entry);
    const mirror = normalize(fs.readFileSync('Abrial_Complete_Analysis_2026/' + entry));
    if (!mirror.includes('](../docs/' + entry + ')')) issues.push('Missing canonical redirect: ' + entry);
    seen.add(entry);
  }
  offset += 46 + nameLength + zip.readUInt16LE(offset + 30) + zip.readUInt16LE(offset + 32);
}
for (const entry of expected) if (!seen.has(entry)) issues.push('Missing archive entry: ' + entry);
if (issues.length) { console.error(issues.join('\n')); process.exitCode = 1; }
else console.log('Documentation paths, historical checksum and research archive verified.');
