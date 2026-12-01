#!/usr/bin/env node
// rra driver for npm's node-semver: one JSON call per line in, one answer per line out.
// Reads JSONL requests on stdin, writes one JSONL response per request on stdout.
//   request:  {"id": 1, "fn": "satisfies", "args": ["1.2.3", "^1.0.0"]}
//   response: {"id": 1, "ok": true}            (return value)
//             {"id": 1, "error": "TypeError: Invalid Version: x"}   (thrown)
// Usage: SEMVER_PATH=/path/to/node-semver node driver.js < cases.jsonl
'use strict'
const readline = require('readline')
const semver = require(process.env.SEMVER_PATH || 'semver')

// Return values must be plain JSON: SemVer/Range/Comparator objects become strings.
const plain = (v) =>
  v && typeof v === 'object' && typeof v.format === 'function' ? v.format()
    : Array.isArray(v) ? v.map(plain)
      : v === undefined ? null : v

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity })
rl.on('line', (line) => {
  if (!line.trim()) return
  const { id, fn, args = [] } = JSON.parse(line)
  let out
  try {
    if (typeof semver[fn] !== 'function') throw new Error(`unknown fn: ${fn}`)
    out = { id, ok: plain(semver[fn](...args)) }
  } catch (e) {
    out = { id, error: `${e.name}: ${e.message}` }
  }
  process.stdout.write(JSON.stringify(out) + '\n')
})
