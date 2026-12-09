// Build-time facts for every locale. All numbers shown on the site come from the
// repository files read here; pages and components never hard-code them.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..')
const read = (p: string) => fs.readFileSync(path.join(ROOT, p), 'utf8')
const json = (p: string) => JSON.parse(read(p))

// The 22 Spring Framework modules (compat/README.md); the other ledger rows come from
// Spring Boot, Spring Security, Spring Data and Thymeleaf.
const FRAMEWORK = [
  'spring-aop', 'spring-aspects', 'spring-beans', 'spring-context', 'spring-context-indexer',
  'spring-context-support', 'spring-core', 'spring-core-test', 'spring-expression',
  'spring-instrument', 'spring-jdbc', 'spring-jms', 'spring-messaging', 'spring-orm',
  'spring-oxm', 'spring-r2dbc', 'spring-test', 'spring-tx', 'spring-web', 'spring-webflux',
  'spring-webmvc', 'spring-websocket'
]

const BENCH_RUNS = {
  hand: 'bench/results/2026-12-08-apple-m4-pro-14c',
  starter: 'bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707'
}
const TARGET_ORDER = ['jvm', 'vt', 'native', 'ultrafast', 'starter']

function median(values: number[]) {
  const s = [...values].sort((a, b) => a - b)
  const m = Math.floor(s.length / 2)
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2
}

function metric(doc: any, target: string, pick: (r: any) => number | undefined, kb = false) {
  const values: number[] = []
  for (const run of doc.runs) {
    const r = run.results?.[target]
    const v = r ? pick(r) : undefined
    if (typeof v === 'number') values.push(kb ? v / 1024 : v)
  }
  if (!values.length) return null
  const med = median(values)
  const spread = med ? ((Math.max(...values) - Math.min(...values)) / med) * 100 : 0
  return { median: med, values, spread, flagged: values.length > 1 && spread > 5 }
}

function bench(stem: string) {
  const doc = json(`${stem}.json`)
  const targets = TARGET_ORDER.filter((t) => doc.targets[t])
  let phases = 0
  let noisy = 0
  for (const run of doc.runs)
    for (const t of Object.keys(run.results))
      for (const key of ['quiet_before_startup', 'quiet_before_load']) {
        const q = run.results[t][key]
        if (q) {
          phases++
          if (!q.quiet) noisy++
        }
      }
  const rows: Record<string, any> = {}
  for (const t of targets) {
    const art = doc.targets[t].artifact ?? {}
    rows[t] = {
      startup: metric(doc, t, (r) => r.startup?.median_ms),
      rssIdle: metric(doc, t, (r) => r.rss_idle_kb, true),
      rssLoad: metric(doc, t, (r) => r.rss_after_load_kb, true),
      artifactMb: art.bytes ? art.bytes / 1e6 : null,
      staticMb: art.static_dir_bytes ? art.static_dir_bytes / 1e6 : null,
      artifactKind: art.kind ?? null,
      throughput: Object.fromEntries(
        doc.config.endpoints.map((e: any) => [
          e.name,
          metric(doc, t, (r) => r.load?.[e.name]?.max?.rps)
        ])
      )
    }
  }
  const h = doc.host
  return {
    stem,
    file: `${stem}.json`,
    summary: `${stem}.md`,
    started: doc.started,
    date: String(doc.started).slice(0, 10),
    host: `${h.cpu}, ${h.ncpu} cores, ${Math.round(h.memsize_bytes / 2 ** 30)} GiB RAM, ${h.os}`,
    rustc: String(doc.tools.rustc).split(' (')[0],
    java: (String(doc.tools.java).match(/"([^"]+)"/) ?? [])[1] ?? null,
    nativeImage: (String(doc.tools.native_image ?? doc.tools['native-image'] ?? '').match(/native-image (\S+)/) ?? [])[1] ?? null,
    commit: String(doc.sources.repo_commit).slice(0, 10),
    petclinicCommit: String(doc.sources.petclinic_ref_commit).slice(0, 10),
    repeats: doc.config.repeats,
    startupRuns: doc.config.startup_runs,
    durationS: doc.config.duration_s,
    warmupS: doc.config.warmup_s_per_endpoint,
    connections: doc.config.connections,
    fixedRps: doc.config.fixed_rps,
    poolSize: doc.config.pool_size,
    endpoints: doc.config.endpoints.map((e: any) => ({ name: e.name, path: e.path, desc: e.desc })),
    phases,
    noisy,
    targets,
    rows
  }
}

function countCases(dir: string) {
  let n = 0
  for (const f of fs.readdirSync(path.join(ROOT, dir)).filter((f) => f.endsWith('.yaml')))
    n += (read(`${dir}/${f}`).match(/^\s*- name:/gm) ?? []).length
  return n
}

function checkReport(file: string) {
  const r = json(file)
  const groups = Object.fromEntries(
    Object.entries(r.unsupported_symbols).map(([k, v]) => [k, (v as any[]).length])
  )
  return {
    file,
    javaRelease: r.java_release,
    sourceFiles: r.source_files,
    resolved: r.resolved_references,
    unresolved: r.unresolved_references,
    constructs: r.unsupported_constructs.length,
    unmapped: Object.values(groups).reduce((a: number, b) => a + (b as number), 0),
    groups
  }
}

export default {
  watch: [
    '../../../compat/*.json',
    '../../../corpus/dashboard.json',
    '../../../bench/results/*.json',
    '../../../crates/ultrafast-translate/tests/reports/*.json',
    '../../../difftest/**/*.yaml'
  ],
  load() {
    const compat = json('compat/compat.json')
    const modules = Object.entries(compat).map(([name, v]: [string, any]) => ({
      name,
      framework: FRAMEWORK.includes(name),
      total: v.total,
      passing: v.ported_passing,
      failing: v.ported_failing,
      na: v.not_applicable,
      pct: v.total ? (v.ported_passing / v.total) * 100 : null
    }))
    const sum = (rows: typeof modules) => {
      const total = rows.reduce((a, r) => a + r.total, 0)
      const passing = rows.reduce((a, r) => a + r.passing, 0)
      return {
        modules: rows.length,
        total,
        passing,
        failing: rows.reduce((a, r) => a + r.failing, 0),
        na: rows.reduce((a, r) => a + r.na, 0),
        pct: total ? (passing / total) * 100 : 0
      }
    }
    const fw = modules.filter((m) => m.framework)
    const other = modules.filter((m) => !m.framework)

    const corpus = json('corpus/dashboard.json')
    const status: Record<string, number> = {}
    for (const a of corpus.apps) status[a.status] = (status[a.status] ?? 0) + 1
    const smokeMatched = corpus.apps.filter((a: any) => a.smoke?.status === 'matched').length

    // Entries in docs/compat/gaps-*.md: list items or table rows that name an upstream test or area.
    const gaps = fs
      .readdirSync(path.join(ROOT, 'docs/compat'))
      .filter((f) => /^gaps-.*\.md$/.test(f))
      .sort()
      .map((f: string) => {
        const lines = read(`docs/compat/${f}`).split('\n')
        const sep = (l: string | undefined) => !!l && /^\|\s*:?-{3,}/.test(l)
        // Bullet entries that name an upstream test (`pkg.Class#method`).
        const tests = lines.filter((l) => /^- `[^`]+#[^`]+`/.test(l)).length
        // Body rows of Markdown tables (header rows sit directly above a separator row).
        const rows = lines.filter((l, i) => l.startsWith('|') && !sep(l) && !sep(lines[i + 1])).length
        return { module: f.replace(/^gaps-/, '').replace(/\.md$/, ''), file: `docs/compat/${f}`, tests, rows }
      })

    const version = (read('Cargo.toml').match(/\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/) ?? [])[1]

    return {
      version,
      ledger: {
        modules,
        framework: sum(fw),
        other: sum(other),
        all: sum(modules),
        frameworkNames: FRAMEWORK
      },
      corpus: {
        apps: corpus.apps.map((a: any) => ({
          id: a.id,
          repo: a.repo,
          commit: a.commit,
          boot: a.boot,
          build: a.build_tool,
          java: a.java,
          status: a.status,
          sources: a.sources,
          resolved: a.resolved_references,
          smoke: a.smoke?.status ?? 'not_run'
        })),
        total: corpus.apps.length,
        status,
        frontendResolved: status.frontend_resolved ?? 0,
        frontendError: status.frontend_error ?? 0,
        nativePassed: status.native_check_passed ?? 0,
        smokeMatched
      },
      gaps,
      difftest: {
        petclinic: countCases('difftest/petclinic/cases'),
        hello: countCases('difftest/cases/hello')
      },
      checkOnly: {
        petclinic: checkReport('crates/ultrafast-translate/tests/reports/petclinic-unsupported.json'),
        realworld: checkReport('crates/ultrafast-translate/tests/reports/realworld-unsupported.json')
      },
      bench: {
        hand: bench(BENCH_RUNS.hand),
        starter: bench(BENCH_RUNS.starter)
      }
    }
  }
}
