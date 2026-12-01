#!/usr/bin/env node
// Runs the prebuilt `rra` binary for this platform. npm installs exactly one of the
// platform packages listed in optionalDependencies (by `os` and `cpu`); no install scripts.
'use strict'
const { spawnSync } = require('child_process')
const path = require('path')

const pkg = `rust-rewrite-anything-${process.platform}-${process.arch}`
const exe = process.platform === 'win32' ? 'rra.exe' : 'rra'

let bin
try {
  bin = path.join(path.dirname(require.resolve(`${pkg}/package.json`)), 'bin', exe)
} catch {
  console.error(
    `rra: no prebuilt binary for ${process.platform}-${process.arch} (package ${pkg} is not installed).\n` +
      'If you installed with --omit=optional or --no-optional, reinstall without it.\n' +
      'Otherwise build from source: cargo install --git https://github.com/juanpiarnay/rra rra-cli'
  )
  process.exit(1)
}

const r = spawnSync(bin, process.argv.slice(2), { stdio: 'inherit' })
if (r.error) {
  console.error(`rra: cannot run ${bin}: ${r.error.message}`)
  process.exit(1)
}
if (r.signal) process.kill(process.pid, r.signal)
process.exit(r.status ?? 1)
