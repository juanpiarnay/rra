// node npm/build.mjs <version> <binaries dir> <out dir>
// <binaries dir>/<target>/rra[.exe] for each target in platforms.json (missing ones are skipped,
// with a warning). Writes one package per platform and the main package, ready for `npm publish`.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const [version, bins, out] = process.argv.slice(2)
if (!version || !bins || !out) {
  console.error('usage: node npm/build.mjs <version> <binaries dir> <out dir>')
  process.exit(2)
}
const v = version.replace(/^v/, '')
const repo = 'https://github.com/juanpiarnay/rra'
const common = {
  version: v,
  license: 'MIT OR Apache-2.0',
  repository: { type: 'git', url: `git+${repo}.git` },
  homepage: repo,
}
const platforms = JSON.parse(fs.readFileSync(path.join(here, 'platforms.json'), 'utf8'))
const built = []
for (const p of platforms) {
  const src = path.join(bins, p.target, p.exe)
  if (!fs.existsSync(src)) {
    console.warn(`skip ${p.target}: ${src} not found`)
    continue
  }
  const name = `rust-rewrite-anything-${p.os}-${p.cpu}`
  const dir = path.join(out, name)
  fs.mkdirSync(path.join(dir, 'bin'), { recursive: true })
  fs.copyFileSync(src, path.join(dir, 'bin', p.exe))
  fs.chmodSync(path.join(dir, 'bin', p.exe), 0o755)
  const pj = { name, ...common, description: `The rra binary for ${p.os}-${p.cpu} (installed by rust-rewrite-anything).`, os: [p.os], cpu: [p.cpu], files: ['bin'] }
  if (p.os === 'linux') pj.libc = ['glibc']
  fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify(pj, null, 2) + '\n')
  fs.writeFileSync(path.join(dir, 'README.md'), `The \`rra\` binary for ${p.os}-${p.cpu}. Install [rust-rewrite-anything](https://www.npmjs.com/package/rust-rewrite-anything) instead.\n`)
  built.push(name)
}
const main = path.join(out, 'rust-rewrite-anything')
fs.cpSync(path.join(here, 'rust-rewrite-anything'), main, { recursive: true })
const pj = JSON.parse(fs.readFileSync(path.join(main, 'package.json'), 'utf8'))
pj.version = v
pj.optionalDependencies = Object.fromEntries(platforms.map((p) => [`rust-rewrite-anything-${p.os}-${p.cpu}`, v]))
fs.writeFileSync(path.join(main, 'package.json'), JSON.stringify(pj, null, 2) + '\n')
for (const f of ['README.md', 'LICENSE-MIT', 'LICENSE-APACHE']) {
  const src = path.join(here, '..', f)
  if (fs.existsSync(src)) fs.copyFileSync(src, path.join(main, f))
}
console.log(`version ${v}: ${built.length} platform package(s): ${built.join(', ')}; main package in ${main}`)
