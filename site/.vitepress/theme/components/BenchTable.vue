<script setup lang="ts">
// Medians computed from the committed bench/results/*.json, the same inputs bench/report.py uses.
import { computed } from 'vue'
import { useData, withBase } from 'vitepress'
import { data } from '../../data/facts.data'
import { langOf, ms, num, t, type Key } from '../i18n'

const props = defineProps<{ run: 'hand' | 'starter'; throughput?: boolean }>()
const { lang } = useData()
const L = computed(() => langOf(lang.value))
const b = computed(() => (data.bench as any)[props.run])

function cell(m: any, fmt: (v: number) => string) {
  if (!m) return 'n/a'
  const base = fmt(m.median)
  return m.flagged ? `${base} ⚠ ${num(m.spread, 0)}%` : base
}
const mb = (v: number) => num(v, 1)
const rows = computed(() => {
  const r = b.value.rows
  const out: { label: string; cells: string[] }[] = [
    { label: t(L.value, 'startup'), cells: b.value.targets.map((x: string) => cell(r[x].startup, ms)) },
    { label: t(L.value, 'rssIdle'), cells: b.value.targets.map((x: string) => cell(r[x].rssIdle, mb)) },
    { label: t(L.value, 'rssLoad'), cells: b.value.targets.map((x: string) => cell(r[x].rssLoad, mb)) },
    {
      label: t(L.value, 'artifact'),
      cells: b.value.targets.map((x: string) =>
        r[x].artifactMb == null
          ? 'n/a'
          : num(r[x].artifactMb, 1) + (r[x].staticMb ? ` (+ ${num(r[x].staticMb, 1)} ${t(L.value, 'staticDir')})` : '')
      )
    }
  ]
  if (props.throughput)
    for (const e of b.value.endpoints)
      out.push({
        label: `${e.path} — ${t(L.value, 'rps')}`,
        cells: b.value.targets.map((x: string) => cell(r[x].throughput[e.name], (v) => num(v, 0)))
      })
  return out
})
</script>

<template>
  <table class="uf-table">
    <thead>
      <tr>
        <th>{{ t(L, 'metric') }}</th>
        <th v-for="x in b.targets" :key="x" class="r">{{ t(L, x as Key) }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="row in rows" :key="row.label">
        <td>{{ row.label }}</td>
        <td v-for="(c, i) in row.cells" :key="i" class="r">{{ c }}</td>
      </tr>
    </tbody>
  </table>
  <p class="uf-source">
    <a :href="`https://github.com/rlaope/spring-ultrafast/blob/main/${b.summary}`" target="_blank" rel="noreferrer">{{ b.summary }}</a>
    · <a :href="`https://github.com/rlaope/spring-ultrafast/blob/main/${b.file}`" target="_blank" rel="noreferrer">{{ b.file.split('/').pop() }}</a>
  </p>
</template>
