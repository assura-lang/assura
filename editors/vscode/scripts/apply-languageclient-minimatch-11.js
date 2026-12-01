'use strict';

const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');

// minimatch 11 removed Minimatch#makeRe(). vscode-languageclient 11.0.1
// uses that call only to reject a pattern that did not compile. An empty
// set is that same result.
const replacements = [
  {
    file: 'node_modules/vscode-languageclient/lib/common/utils/globPattern.js',
    from: '    if (!matcher.makeRe()) {\n        return false;\n    }',
    to: '    if (matcher.set.length === 0) {\n        return false;\n    }',
  },
  {
    file: 'node_modules/vscode-languageclient/lib/common/fileOperations.js',
    from:
      '            if (!matcher.makeRe()) {\n' +
      '                throw new Error(`Invalid pattern ${filter.pattern.glob}!`);\n' +
      '            }',
    to:
      '            if (matcher.set.length === 0) {\n' +
      '                throw new Error(`Invalid pattern ${filter.pattern.glob}!`);\n' +
      '            }',
  },
];

for (const { file, from, to } of replacements) {
  const full = path.join(root, file);
  const text = fs.readFileSync(full, 'utf8');
  if (text.includes(to)) {
    continue;
  }
  if (!text.includes(from)) {
    console.error(`minimatch compat: expected snippet missing in ${file}`);
    process.exit(1);
  }
  fs.writeFileSync(full, text.replace(from, to));
}
