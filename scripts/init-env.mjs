import { randomBytes } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const path = fileURLToPath(new URL('../.env', import.meta.url));
const lines = [
  'POSTGRES_PASSWORD=' + randomBytes(32).toString('hex'),
  'ABRIAL_API_KEYS=local:' + randomBytes(32).toString('hex'),
  '',
];

try {
  writeFileSync(path, lines.join('\n'), { flag: 'wx', mode: 0o600 });
  console.log('Created .env. To write in the UI, use the token after local: in that file.');
} catch (error) {
  if (error.code !== 'EEXIST') throw error;
  console.log('Using the existing .env.');
}
