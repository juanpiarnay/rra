// rra shim for JavaScript: record real calls, shadow a Rust port, or route calls to it.
// Same JSONL protocol as `rra capture`/`verify`: one driver, three uses.
//
//   const rra = require('./rra')
//   const semver = rra.wrap(require('semver'), {
//     name: 'semver',
//     driver: ['./port/target/release/semver-driver'],   // the Rust port's driver (out of process)
//     bridge: './semver_rra.node',       // or an in-process bridge from `rra bridge node` (faster)
//     mode: process.env.RRA_MODE,        // 'original' (default) | 'record' | 'shadow' | 'rust'
//     route: { satisfies: 'rust' },      // per-function override, for incremental migration
//   })
//
// record : calls the original and appends each call to .rra/recordings/<name>.jsonl
//          (then: rra capture --suite real --inputs .rra/recordings/<name>.jsonl -- <original driver>)
// shadow : returns the original's result; the same call goes to the Rust driver in the
//          background; any difference is appended to .rra/shadow/<name>.jsonl as a ready-made case
// rust   : returns the Rust driver's result. On a driver failure it falls back to the original
//          and logs it, so a migration can never take the app down.
'use strict'
const fs = require('fs')
const path = require('path')
const os = require('os')
const { spawn, execFileSync } = require('child_process')

const plain = (v) =>
  v && typeof v === 'object' && typeof v.format === 'function' ? v.format()
    : Array.isArray(v) ? v.map(plain)
      : v === undefined ? null : v

function appendLine (file, obj) {
  fs.mkdirSync(path.dirname(file), { recursive: true })
  fs.appendFileSync(file, JSON.stringify(obj) + '\n')
}

function encodable (args) {
  try { return JSON.parse(JSON.stringify(args)).length === args.length } catch { return false }
}

// Synchronous driver over named pipes (blocking reads), for `rust` mode.
class SyncDriver {
  constructor (cmd) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'rra-'))
    this.inPath = path.join(dir, 'in')
    this.outPath = path.join(dir, 'out')
    execFileSync('mkfifo', [this.inPath, this.outPath])
    this.child = spawn('sh', ['-c', `exec "$@" < "${this.inPath}" > "${this.outPath}"`, 'rra-driver', ...cmd], { stdio: 'inherit' })
    this.child.unref()
    this.w = fs.openSync(this.inPath, 'w')
    this.r = fs.openSync(this.outPath, 'r')
    this.buf = ''
    this.id = 0
  }

  call (fn, args) {
    const id = ++this.id
    fs.writeSync(this.w, JSON.stringify({ id, fn, args }) + '\n')
    const chunk = Buffer.alloc(1 << 16)
    while (!this.buf.includes('\n')) {
      const n = fs.readSync(this.r, chunk, 0, chunk.length, null)
      if (n === 0) throw new Error('rra: driver closed')
      this.buf += chunk.toString('utf8', 0, n)
    }
    const i = this.buf.indexOf('\n')
    const line = this.buf.slice(0, i)
    this.buf = this.buf.slice(i + 1)
    return JSON.parse(line)
  }
}

// Asynchronous driver for `shadow` mode: never blocks the app.
class AsyncDriver {
  constructor (cmd, onResponse) {
    this.child = spawn(cmd[0], cmd.slice(1), { stdio: ['pipe', 'pipe', 'inherit'] })
    this.child.unref()
    this.child.stdin.on('error', () => {})
    let buf = ''
    this.child.stdout.on('data', (d) => {
      buf += d
      let i
      while ((i = buf.indexOf('\n')) >= 0) {
        const line = buf.slice(0, i)
        buf = buf.slice(i + 1)
        try { onResponse(JSON.parse(line)) } catch {}
      }
    })
    this.child.stdout.unref?.()
    this.child.stdin.unref?.()
  }

  send (req) { this.child.stdin.write(JSON.stringify(req) + '\n') }
  close () { this.child.stdin.end() }
}

function wrap (mod, opts = {}) {
  const name = opts.name || 'module'
  const dir = opts.dir || '.rra'
  const mode = opts.mode || 'original'
  const route = opts.route || {}
  const recordFile = path.join(dir, 'recordings', `${name}.jsonl`)
  const shadowFile = path.join(dir, 'shadow', `${name}.jsonl`)
  const stats = { calls: 0, recorded: 0, shadowed: 0, divergences: 0, rust: 0, fallbacks: 0, skipped: 0 }
  let seq = 0
  let sync = null
  let async = null
  const pending = new Map()

  const modeFor = (fn) => route[fn] || mode
  let bridge = null
  const getSync = () => {
    if (opts.bridge) {
      bridge ||= require(path.resolve(opts.bridge))
      return { call: (fn, args) => JSON.parse(bridge.call(fn, JSON.stringify(args))) }
    }
    return (sync ||= new SyncDriver(opts.driver))
  }
  const getAsync = () => (async ||= new AsyncDriver(opts.driver, (resp) => {
    const p = pending.get(resp.id)
    if (!p) return
    pending.delete(resp.id)
    const actual = 'error' in resp ? { error: resp.error } : { ok: resp.ok }
    if (JSON.stringify(actual) !== JSON.stringify(p.expect)) {
      stats.divergences++
      appendLine(shadowFile, { id: resp.id, fn: p.fn, args: p.args, expect: p.expect, actual })
    }
  }))

  const proxy = {}
  for (const key of Object.keys(mod)) {
    const f = mod[key]
    if (typeof f !== 'function' || /^[A-Z]/.test(key)) { proxy[key] = f; continue }
    proxy[key] = function (...args) {
      stats.calls++
      const m = modeFor(key)
      if (m === 'original') return f.apply(this, args)
      if (!encodable(args)) { stats.skipped++; return f.apply(this, args) }
      const id = ++seq
      if (m === 'rust') {
        try {
          const r = getSync().call(key, args)
          stats.rust++
          if ('error' in r && r.error.startsWith('rra: ')) throw new Error(r.error)
          if ('error' in r) { const e = new Error(r.error.replace(/^\w+: /, '')); e.name = r.error.split(':')[0]; throw e }
          return r.ok
        } catch (e) {
          if (e && e.message && e.message.startsWith('rra: ')) {
            stats.fallbacks++
            appendLine(shadowFile, { id, fn: key, args, fallback: String(e.message) })
            return f.apply(this, args)
          }
          throw e
        }
      }
      let expect
      let result
      let threw = null
      const t0 = process.hrtime.bigint()
      try { result = f.apply(this, args) } catch (e) { threw = e }
      const ns = Number(process.hrtime.bigint() - t0)
      expect = threw ? { error: `${threw.name}: ${threw.message}` } : { ok: plain(result) }
      if (m === 'record') {
        stats.recorded++
        appendLine(recordFile, { id, fn: key, args, ns })
      } else if (m === 'shadow') {
        stats.shadowed++
        pending.set(id, { fn: key, args, expect })
        getAsync().send({ id, fn: key, args })
      }
      if (threw) throw threw
      return result
    }
  }
  proxy.__rra = {
    stats,
    // Wait for in-flight shadow comparisons (call before exiting in scripts and tests).
    flush: () => new Promise((resolve) => {
      if (!async) return resolve(stats)
      async.child.ref()
      async.child.stdout.ref?.()
      async.child.on('close', () => resolve(stats))
      async.close()
    }),
  }
  return proxy
}

module.exports = { wrap }
