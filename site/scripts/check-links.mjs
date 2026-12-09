// Checks every internal link and anchor in the built site (.vitepress/dist).
// Exit code 1 if any link points to a missing page or a missing #anchor.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const BASE = '/spring-ultrafast/'
const dist = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../.vitepress/dist')
if (!fs.existsSync(dist)) {
  console.error(`No build output at ${dist}; run "npm run build" first.`)
  process.exit(2)
}

function walk(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name)
    return e.isDirectory() ? walk(p) : [p]
  })
}

const files = walk(dist)
const pages = files.filter((f) => f.endsWith('.html'))
const ids = new Map()
const stripScripts = (html) => html.replace(/<script[\s\S]*?<\/script>/g, '')
for (const f of pages) {
  const html = stripScripts(fs.readFileSync(f, 'utf8'))
  ids.set(f, new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])))
}

function resolve(from, href) {
  const [rawPath, rawHash = ''] = href.split('#')
  let target
  if (!rawPath) target = from
  else {
    let p = decodeURIComponent(rawPath.split('?')[0])
    if (p.startsWith(BASE)) p = p.slice(BASE.length)
    else if (p.startsWith('/')) return { error: `outside base ${BASE}` }
    else p = path.relative(dist, path.resolve(path.dirname(from), p))
    target = path.join(dist, p)
    if (p === '' || p.endsWith('/')) target = path.join(target, 'index.html')
    else if (!fs.existsSync(target) && fs.existsSync(target + '.html')) target += '.html'
  }
  if (!fs.existsSync(target) || fs.statSync(target).isDirectory()) return { error: 'missing file' }
  if (rawHash && target.endsWith('.html')) {
    const id = decodeURIComponent(rawHash)
    if (!ids.get(target)?.has(id)) return { error: `missing anchor #${id}` }
  }
  return {}
}

let checked = 0
const broken = []
for (const f of pages) {
  const html = stripScripts(fs.readFileSync(f, 'utf8'))
  for (const m of html.matchAll(/\s(?:href|src)="([^"]+)"/g)) {
    const href = m[1].replace(/&amp;/g, '&')
    if (/^(https?:|mailto:|data:|javascript:|\/\/)/.test(href)) continue
    checked++
    const r = resolve(f, href)
    if (r.error) broken.push(`${path.relative(dist, f)} → ${href} (${r.error})`)
  }
}

const byLocale = {}
for (const f of pages) {
  const rel = path.relative(dist, f)
  if (rel === '404.html') continue
  const loc = ['zh', 'ko', 'ja'].find((l) => rel.startsWith(l + path.sep)) ?? 'en'
  byLocale[loc] = (byLocale[loc] ?? 0) + 1
}
console.log(`pages per locale: ${JSON.stringify(byLocale)}`)
console.log(`internal links checked: ${checked}, broken: ${broken.length}`)
for (const b of broken) console.log(`  ${b}`)
process.exit(broken.length ? 1 : 0)
