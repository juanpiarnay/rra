// A tiny "real app": resolve dependency ranges against registry versions, like a package
// manager would. Used to show record / shadow / rust modes of the rra shim.
// Usage: SEMVER_PATH=... RRA_MODE=original|record|shadow|rust node resolve.js [driver...]
'use strict'
const rra = require('./rra')
const driver = process.argv.slice(2)
const semver = rra.wrap(require(process.env.SEMVER_PATH || 'semver'), {
  name: 'semver',
  dir: '../.rra',
  driver: driver.length ? driver : ['../port/target/release/semver-driver'],
  bridge: process.env.RRA_BRIDGE,   // e.g. ../bridges/node/semver_rra.node (in process)
  mode: process.env.RRA_MODE || 'original',
})

// deterministic fake registry
let s = 12345
const rnd = (n) => { s = (s * 1103515245 + 12345) & 0x7fffffff; return s % n }
const versions = []
for (let M = 0; M < 6; M++) for (let m = 0; m < 12; m++) for (let p = 0; p < 6; p++) {
  versions.push(`${M}.${m}.${p}`)
  if (rnd(5) === 0) versions.push(`${M}.${m}.${p}-beta.${rnd(4)}`)
}
const ops = ['^', '~', '>=', '', '<']
const ranges = []
for (let i = 0; i < 400; i++) {
  const v = versions[rnd(versions.length)]
  ranges.push(rnd(6) === 0 ? `${ops[rnd(5)]}${v} || ${ops[rnd(5)]}${versions[rnd(versions.length)]}` : `${ops[rnd(5)]}${v}`)
  if (rnd(10) === 0) ranges.push(`${semver.major(v)}.x`)
}

const t0 = process.hrtime.bigint()
const lock = {}
for (const r of ranges) {
  if (!semver.validRange(r)) continue
  const best = semver.maxSatisfying(versions, r)
  lock[r] = best && semver.valid(best)
  if (best && semver.prerelease(best)) lock[r] += ' (pre)'
}
const sorted = semver.sort(Object.values(lock).filter(Boolean).map((x) => x.replace(' (pre)', '')))
const ms = Number(process.hrtime.bigint() - t0) / 1e6

const digest = require('crypto').createHash('sha256').update(JSON.stringify([lock, sorted])).digest('hex').slice(0, 16)
semver.__rra.flush().then((st) => {
  console.log(JSON.stringify({ mode: process.env.RRA_MODE || 'original', ranges: ranges.length, resolved: Object.keys(lock).length, digest, ms: Math.round(ms), stats: st }))
})
