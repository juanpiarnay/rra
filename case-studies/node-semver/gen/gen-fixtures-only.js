#!/usr/bin/env node
// Baseline suite: node-semver's own test fixtures, one call per row, no extra edge cases.
// Used to measure what `rra fuzz` adds on top of a project's existing tests.
'use strict'
const path = require('path')
const root = process.env.SEMVER_PATH
const fx = (n) => require(path.join(root, 'test', 'fixtures', n))
let id = 0
const out = []
const emit = (fn, args) => {
  while (args.length && args[args.length - 1] === undefined) args.pop()
  out.push(JSON.stringify({ id: ++id, fn, args: args.map((a) => (a === undefined ? null : a)) }))
}
const json = (x) => x === undefined || x === null || typeof x !== 'object' || !(x instanceof RegExp)
for (const [v, , , , , ] of fx('valid-versions.js')) emit('valid', [v])
for (const [v, , o] of fx('invalid-versions.js')) if (typeof v === 'string' && json(o)) emit('valid', [v, o])
for (const [a, b, l] of fx('comparisons.js')) emit('gt', [a, b, l])
for (const [a, b, l] of fx('equality.js')) emit('eq', [a, b, l])
for (const [v, what, , o, idf, base] of fx('increments.js')) emit('inc', [v, what, o, idf, base])
for (const [v, t] of fx('truncations.js')) emit('truncate', [v, t])
for (const [r, v, o] of fx('range-include.js')) if (json(o)) emit('satisfies', [v, r, o])
for (const [r, v, o] of fx('range-exclude.js')) if (json(o)) emit('satisfies', [v, r, o])
for (const [r, , o] of fx('range-parse.js')) if (json(o)) emit('validRange', [r, o])
for (const [r, v, o] of fx('version-gt-range.js')) if (json(o)) emit('gtr', [v, r, o])
for (const [r, v, o] of fx('version-lt-range.js')) if (json(o)) emit('ltr', [v, r, o])
for (const [a, b, , p] of fx('comparator-intersection.js')) emit('intersects', [a, b, p ? { includePrerelease: true } : undefined])
for (const [a, b] of fx('range-intersection.js')) emit('intersects', [a, b])
process.stdout.write(out.join('\n') + '\n')
process.stderr.write(`${out.length} fixture calls\n`)
