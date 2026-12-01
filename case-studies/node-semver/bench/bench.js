// In-process benchmark: same requests, same functions, no JSON/IPC in the timed loop.
// Usage: SEMVER_PATH=... node bench.js ../gen/cases.jsonl
'use strict'
const fs = require('fs')
const semver = require(process.env.SEMVER_PATH || 'semver')
const FNS = ['satisfies', 'valid', 'compare', 'inc', 'validRange', 'maxSatisfying', 'coerce', 'sort']
const reqs = fs.readFileSync(process.argv[2], 'utf8').trim().split('\n').map((l) => JSON.parse(l))
const out = {}
for (const fn of FNS) {
  const calls = reqs.filter((r) => r.fn === fn).map((r) => r.args)
  const f = semver[fn]
  const run = () => { for (const a of calls) { try { f(...(fn.endsWith('sort') ? [a[0].slice(), ...a.slice(1)] : a)) } catch {} } }
  for (let i = 0; i < 5; i++) run() // warm-up / JIT
  const iters = Math.max(3, Math.ceil(2e5 / calls.length))
  const t0 = process.hrtime.bigint()
  for (let i = 0; i < iters; i++) run()
  const ns = Number(process.hrtime.bigint() - t0) / (iters * calls.length)
  out[fn] = { calls: calls.length, ns_per_op: Math.round(ns) }
}
console.log(JSON.stringify(out))
