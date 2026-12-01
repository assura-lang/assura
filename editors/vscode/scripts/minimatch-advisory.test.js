'use strict';

const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const lock = JSON.parse(
  fs.readFileSync(path.join(root, 'package-lock.json'), 'utf8'),
);
const MIN = [11, 0, 8];

function olderThan(version, min) {
  const parts = version.split('.').map((part) => Number(part));
  for (let i = 0; i < 3; i++) {
    const got = parts[i] || 0;
    if (got !== min[i]) {
      return got < min[i];
    }
  }
  return false;
}

function fail(message) {
  console.error(message);
  process.exit(1);
}

const copies = [];
for (const [name, meta] of Object.entries(lock.packages)) {
  if (
    name === 'node_modules/minimatch' ||
    name.endsWith('/node_modules/minimatch')
  ) {
    copies.push(`${name}@${meta.version}`);
    if (olderThan(meta.version, MIN)) {
      fail(`vulnerable minimatch ${meta.version} at ${name}`);
    }
  }
}
if (copies.length === 0) {
  fail('minimatch missing from package-lock.json');
}

const installed = path.join(root, 'node_modules', 'minimatch');
if (!fs.existsSync(installed)) {
  fail('minimatch is not installed');
}

const { minimatch, escape, Minimatch } = require(installed);

for (const literal of ['!secret', '#comment']) {
  const pattern = escape(literal);
  if (minimatch(literal, pattern) !== true) {
    fail(`escape(${literal}) does not match itself`);
  }
  if (minimatch('other', pattern) !== false) {
    fail(`escape(${literal}) matches an unrelated string`);
  }
}
if (minimatch('secret', escape('!secret')) !== false) {
  fail('escape(!secret) still acts as negation');
}

const ok = new Minimatch('**/*.assura', { noext: true });
if (ok.set.length === 0) {
  fail('valid glob compiled to an empty set');
}
if (ok.match('src/foo.assura') !== true) {
  fail('**/*.assura did not match src/foo.assura');
}
const comment = new Minimatch('#not-a-glob');
if (comment.set.length !== 0) {
  fail('comment pattern compiled to a matcher');
}

const clientFiles = [
  'node_modules/vscode-languageclient/lib/common/utils/globPattern.js',
  'node_modules/vscode-languageclient/lib/common/fileOperations.js',
];
for (const rel of clientFiles) {
  const text = fs.readFileSync(path.join(root, rel), 'utf8');
  if (text.includes('makeRe')) {
    fail(`${rel} still calls makeRe`);
  }
  if (!text.includes('matcher.set.length === 0')) {
    fail(`${rel} missing empty-set check`);
  }
}

console.log(`ok ${copies.join(', ')}`);
