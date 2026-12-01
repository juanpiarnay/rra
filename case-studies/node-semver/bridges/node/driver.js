// Driver over the in-process bridge, so `rra verify` can check the bridge path itself.
'use strict'
const b = require('./semver_rra.node')
const rl = require('readline').createInterface({ input: process.stdin, crlfDelay: Infinity })
const out = []
rl.on('line', (l) => {
  if (!l.trim()) return
  const { id, fn, args } = JSON.parse(l)
  out.push(`{"id":${id},${b.call(fn, JSON.stringify(args)).slice(1)}`)
  if (out.length >= 4096) { process.stdout.write(out.join('\n') + '\n'); out.length = 0 }
})
rl.on('close', () => { if (out.length) process.stdout.write(out.join('\n') + '\n') })
