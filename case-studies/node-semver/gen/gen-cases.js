#!/usr/bin/env node
// Generates the request suite for the node-semver case study.
// Inputs come from node-semver's own test fixtures plus hand-written edge cases
// (Unicode whitespace, non-ASCII digits, huge numbers, length limits...).
// Usage: SEMVER_PATH=/path/to/node-semver node gen-cases.js > cases.jsonl
'use strict'
const path = require('path')
const root = process.env.SEMVER_PATH
if (!root) throw new Error('set SEMVER_PATH to a node-semver checkout')
const fx = (name) => require(path.join(root, 'test', 'fixtures', name))

// Deterministic PRNG (mulberry32) so the suite is reproducible.
let seed = 0x5eed
const rand = () => {
  seed |= 0; seed = (seed + 0x6D2B79F5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const pick = (arr) => arr[Math.floor(rand() * arr.length)]
const sample = (arr, n) => Array.from({ length: n }, () => pick(arr))

let id = 0
const out = []
const seen = new Set()
const emit = (fn, args) => {
  // JSON can't carry undefined: trailing undefined args are dropped, inner ones become null.
  while (args.length && args[args.length - 1] === undefined) args.pop()
  args = args.map((a) => (a === undefined ? null : a))
  const key = fn + JSON.stringify(args)
  if (seen.has(key)) return
  seen.add(key)
  out.push(JSON.stringify({ id: ++id, fn, args }))
}

const OPTS = [undefined, true, { loose: true }, { includePrerelease: true }, { loose: true, includePrerelease: true }]
const RELEASES = ['major', 'premajor', 'minor', 'preminor', 'patch', 'prepatch', 'prerelease', 'release', 'pre', 'fake']
const isJson = (x) => typeof x === 'string' || typeof x === 'number' || typeof x === 'boolean' || x === null ||
  (typeof x === 'object' && !(x instanceof RegExp))

// ---------- pools ----------
const LONG = (n) => '1.2.3-' + 'a'.repeat(n - 6)
const EDGE_VERSIONS = [
  '  1.2.3  ', '\t1.2.3\n', ' 1.2.3', '﻿1.2.3', '\u00851.2.3', '1.2.3\u0085', ' 1.2.3', '1.2.3　',
  '１.２.３', '١.٢.٣', '1.2.٣', '1.2.3-ß', '1.2.3-🦀', '🦀1.2.3',
  'v1.2.3', '=v1.2.3', 'vv1.2.3', '==1.2.3', 'V1.2.3', 'v 1.2.3', '= 1.2.3',
  '01.2.3', '1.02.3', '1.2.03', '1.2.3-01', '1.2.3-0a', '1.2.3-a.01', '1.2.3+01', '1.2.3-', '1.2.3+', '1.2.3-+',
  '1.2.3--', '1.2.3-a..b', '1.2.3-a.', '1.2.3-.a',
  '9007199254740991.0.0', '9007199254740992.0.0', '0.0.9007199254740991', '0.9007199254740992.0',
  '1.2.3-9007199254740990', '1.2.3-9007199254740991', '1.2.3-9007199254740992', '1.2.3-99999999999999999999',
  '1.2.3-99999999999999999999.1', '1.2.3-0x10', '1.2.3-1e5', '1.2.3-Infinity', '1.2.3-NaN', '1.2.3-0b1', '1.2.3-0o7',
  LONG(256), LONG(257), '1'.repeat(250) + '.0.0', '1.2.3.4', '1.2', '1', '', ' ', 'x.x.x', '1.2.3beta',
  '1.2.3-beta+build.1', '1.2.3+build-1.a', 'a.b.c', '\n', '1.2.3-alpha.1.beta.2', '0.0.0-0', '0.0.0',
  '1.2.3-alpha-1', '1.2.3-a-', '1.2.3-1-2', '1.2.3-Alpha', '1.2.3-alpha', '1.2.3-ALPHA',
]
const versions = new Set(EDGE_VERSIONS)
for (const [v] of fx('valid-versions.js')) versions.add(v)
for (const [v] of fx('invalid-versions.js')) if (typeof v === 'string') versions.add(v)
for (const [a, b] of fx('comparisons.js')) { versions.add(a); versions.add(b) }
for (const [a, b] of fx('equality.js')) { versions.add(a); versions.add(b) }
for (const [v] of fx('increments.js')) versions.add(v)
for (const [v] of fx('truncations.js')) versions.add(v)
for (const f of ['range-include.js', 'range-exclude.js', 'version-gt-range.js', 'version-lt-range.js',
  'version-not-gt-range.js', 'version-not-lt-range.js']) {
  for (const [, v] of fx(f)) if (typeof v === 'string') versions.add(v)
}
const V = [...versions]

const EDGE_RANGES = [
  '', ' ', '*', 'x', 'X', '>=1.2.3 <2', '^ 1.2.3', '~ 1.2', '~> 1.2', '> 1.2.3 < 2', '1.2.3 - 2.3.4', '1.2.3 -2.3.4',
  '1.2.3- 2.3.4', '^1.2.3+build', '||', '1.2.3 ||', '|| 1.2.3', '1.x || 2.x', '>=1.0.0 <1.0.0-0', '<0.0.0-0',
  '>=0.0.0', '>=0.0.0-0', '^0.0.x', '^0.x', '~0', '^99999999999999999999', '~9007199254740991', '^9007199254740990.1',
  '>9007199254740991', '<=9007199254740991.x', '1.2.3   2.0.0', '>=1.2.3\u00852', '^１.２.３',
  '>=١.0.0', '=1.2.3', '>=v1.2.3', '>= v1.2.3', '>1.2.3-alpha <1.2.3', '^1.2.3-' + 'a'.repeat(300),
  '~1.2.3-' + 'b'.repeat(251), '>=1.2.3+' + 'c'.repeat(260), '1.2.3 - *', '* - 1.2.3', '>=*', '<*', '>x', 'x - 1',
  '1.2.3pre', '~1.2.3pre', '^1.2.3beta.1', '>01.2.3', '^01.2', '~1.02', '1.2.3 >=1.2.3 <=1.2.3', '>1 <1',
  '<=1.2.3-alpha.1 >=1.2.3-alpha.0', '^0.0.1-beta', '~0.0.1-beta', '1 - 2 || 3 - 4', '> = 1', '>==1', '~>~1',
  '^^1', '1.2.3 1.2.4', '\t^1.2.3\n', '﻿^1.2.3', '1.2.3　- 2', '^1.2.3 || garbage', 'garbage || ^1.2.3',
]
const ranges = new Set(EDGE_RANGES)
for (const f of ['range-include.js', 'range-exclude.js', 'range-parse.js', 'version-gt-range.js',
  'version-lt-range.js', 'version-not-gt-range.js', 'version-not-lt-range.js']) {
  for (const [r] of fx(f)) if (typeof r === 'string') ranges.add(r)
}
for (const [a, b] of fx('range-intersection.js')) { ranges.add(a); ranges.add(b) }
for (const [a, b] of fx('comparator-intersection.js')) { ranges.add(a); ranges.add(b) }
const R = [...ranges]
const validV = V.filter((v) => { try { return require(root).valid(v) !== null } catch { return false } })

// ---------- versions ----------
for (const v of V) {
  for (const o of OPTS) emit('valid', [v, o])
  for (const o of [undefined, true]) {
    emit('clean', [v, o]); emit('prerelease', [v, o])
    emit('major', [v, o]); emit('minor', [v, o]); emit('patch', [v, o])
  }
  for (const o of [undefined, { rtl: true }, { includePrerelease: true }, { rtl: true, includePrerelease: true }]) {
    emit('coerce', [v, o])
  }
  for (const t of RELEASES) {
    emit('truncate', [v, t])
    emit('inc', [v, t])
    if (t.startsWith('pre')) {
      emit('inc', [v, t, 'beta'])
      emit('inc', [v, t, undefined, 'beta', '1'])
      emit('inc', [v, t, undefined, 'alpha', false])
    }
  }
}
// odd argument types
for (const x of [123, 1.5, 1e21, -1, null, true, {}, [], ['1.2.3']]) {
  emit('valid', [x]); emit('coerce', [x]); emit('compare', [x, '1.2.3']); emit('satisfies', [x, '*'])
  emit('validRange', [x]); emit('inc', [x, 'major']); emit('diff', [x, '1.2.3'])
}

// ---------- fixture rows, exactly as the tests call them ----------
for (const [v, what, , o, idf, base] of fx('increments.js')) emit('inc', [v, what, o, idf, base])
for (const [v, t] of fx('truncations.js')) emit('truncate', [v, t])
for (const [r, , o] of fx('range-parse.js')) if (isJson(o)) emit('validRange', [r, o])

const pairs = [...fx('comparisons.js'), ...fx('equality.js')]
for (let i = 0; i < 3000; i++) pairs.push([pick(validV), pick(validV), rand() < 0.3])
for (let i = 0; i < 500; i++) pairs.push([pick(V), pick(V), rand() < 0.5])
const OPS = ['', '=', '==', '===', '!=', '!==', '>', '>=', '<', '<=', 'nope']
for (const [a, b, loose] of pairs) {
  for (const fn of ['compare', 'rcompare', 'compareBuild', 'gt', 'lt', 'eq', 'neq', 'gte', 'lte']) {
    emit(fn, [a, b, loose]); emit(fn, [b, a, loose])
  }
  emit('compareLoose', [a, b]); emit('diff', [a, b]); emit('diff', [b, a])
  emit('cmp', [a, pick(OPS), b, loose])
}

const rangeRows = []
for (const f of ['range-include.js', 'range-exclude.js', 'version-gt-range.js', 'version-lt-range.js',
  'version-not-gt-range.js', 'version-not-lt-range.js']) {
  for (const row of fx(f)) if (isJson(row[2])) rangeRows.push(row)
}
for (let i = 0; i < 25000; i++) rangeRows.push([pick(R), pick(rand() < 0.8 ? validV : V), pick(OPTS)])
for (const [r, v, o] of rangeRows) {
  emit('satisfies', [v, r, o])
  emit('gtr', [v, r, o]); emit('ltr', [v, r, o])
  emit('outside', [v, r, pick(['<', '>', '>', '<', 'x']), o])
}

// ---------- ranges ----------
for (const r of R) {
  for (const o of OPTS) emit('validRange', [r, o])
  for (const o of [undefined, true, { includePrerelease: true }]) emit('toComparators', [r, o])
  emit('minVersion', [r]); emit('minVersion', [r, true])
  for (const o of [undefined, true, { includePrerelease: true }]) {
    const list = sample(rand() < 0.85 ? validV : V, 2 + Math.floor(rand() * 14))
    emit('maxSatisfying', [list, r, o]); emit('minSatisfying', [list, r, o])
  }
}
for (const [a, b, , incPre] of fx('comparator-intersection.js')) {
  emit('intersects', [a, b, incPre ? { includePrerelease: true } : undefined])
}
for (const [a, b] of fx('range-intersection.js')) {
  for (const o of [undefined, true, { includePrerelease: true }]) emit('intersects', [a, b, o])
}
for (let i = 0; i < 4000; i++) emit('intersects', [pick(R), pick(R), pick(OPTS)])

// ---------- sorting ----------
for (let i = 0; i < 600; i++) {
  const list = sample(rand() < 0.9 ? validV : V, 1 + Math.floor(rand() * 30))
  emit(rand() < 0.5 ? 'sort' : 'rsort', [list, rand() < 0.3])
}

process.stdout.write(out.join('\n') + '\n')
process.stderr.write(`${out.length} requests (${V.length} versions, ${R.length} ranges)\n`)
