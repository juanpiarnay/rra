// Sends realistic traffic to a server (default: the rra proxy on :8080). Usage: node traffic.js [base] [n]
'use strict'
const base = process.argv[2] || 'http://127.0.0.1:8080'
const n = Number(process.argv[3] || 1500)
const path = require('path')
const fx = (f) => require(path.join(process.env.SEMVER_PATH, 'test', 'fixtures', f))
const versions = fx('valid-versions.js').map((r) => r[0]).concat(fx('invalid-versions.js').map((r) => r[0]).filter((v) => typeof v === 'string'))
const ranges = fx('range-include.js').map((r) => r[0])
let s = 7
const rnd = (k) => { s = (s * 1103515245 + 12345) & 0x7fffffff; return s % k }
const pick = (a) => a[rnd(a.length)]
let failed = 0
async function main () {
  for (let i = 0; i < n; i++) {
    const kind = rnd(5)
    let res
    if (kind === 0) res = await fetch(`${base}/valid?v=${encodeURIComponent(pick(versions))}${rnd(3) ? '' : '&loose=1'}`)
    else if (kind === 1) res = await fetch(`${base}/coerce?v=${encodeURIComponent(pick(versions) + ' build ' + rnd(100))}`)
    else if (kind === 2) res = await fetch(`${base}/satisfies?v=${encodeURIComponent(pick(versions))}&r=${encodeURIComponent(pick(ranges))}`)
    else if (kind === 3) {
      const body = rnd(20) ? JSON.stringify({ versions: Array.from({ length: 1 + rnd(12) }, () => pick(versions)), range: pick(ranges) }) : '{oops'
      res = await fetch(`${base}/resolve`, { method: 'POST', headers: { 'content-type': 'application/json' }, body })
    } else res = await fetch(`${base}/${rnd(2) ? 'nope' : 'valid'}?v=${encodeURIComponent(pick(versions))}`)
    if (res.status === 502) failed++
    await res.text()
  }
}
main().then(() => console.log(`sent ${n} requests to ${base}, ${failed} failed (502)`))
