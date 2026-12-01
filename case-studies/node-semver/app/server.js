// A small HTTP API over node-semver: the "original" server for the HTTP example.
// Usage: SEMVER_PATH=... PORT=3000 node server.js
'use strict'
const http = require('http')
const semver = require(process.env.SEMVER_PATH || 'semver')

const json = (res, status, obj) => {
  res.writeHead(status, { 'content-type': 'application/json' })
  res.end(JSON.stringify(obj))
}

http.createServer((req, res) => {
  let body = ''
  req.on('data', (d) => { body += d })
  req.on('end', () => {
    const url = new URL(req.url, 'http://localhost')
    const q = (k) => url.searchParams.get(k)
    const loose = q('loose') === '1'
    try {
      if (req.method === 'GET' && url.pathname === '/valid') return json(res, 200, { result: semver.valid(q('v'), loose) })
      if (req.method === 'GET' && url.pathname === '/coerce') {
        const c = semver.coerce(q('v'))
        return json(res, 200, { result: c && c.version })
      }
      if (req.method === 'GET' && url.pathname === '/satisfies') return json(res, 200, { result: semver.satisfies(q('v'), q('r'), loose) })
      if (req.method === 'POST' && url.pathname === '/resolve') {
        let input
        try { input = JSON.parse(body) } catch { return json(res, 400, { error: 'invalid JSON' }) }
        if (!input || !Array.isArray(input.versions) || typeof input.range !== 'string') return json(res, 422, { error: 'expected {versions: string[], range: string}' })
        return json(res, 200, { result: semver.maxSatisfying(input.versions, input.range) })
      }
      return json(res, 404, { error: 'not found' })
    } catch (e) {
      return json(res, 400, { error: `${e.name}: ${e.message}` })
    }
  })
}).listen(Number(process.env.PORT || 3000), '127.0.0.1')
