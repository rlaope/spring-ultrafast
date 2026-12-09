<script setup lang="ts">
import { computed } from 'vue'
import { useData } from 'vitepress'
import { data } from '../../data/facts.data'
import { langOf, num, t } from '../i18n'

const { lang } = useData()
const L = computed(() => langOf(lang.value))

// Rust crates that stand in for each ledger row (README module map, crate manifests).
const CRATE: Record<string, string> = {
  'spring-aop': 'ultrafast-aop',
  'spring-aspects': 'ultrafast-aspects',
  'spring-beans': 'ultrafast-beans',
  'spring-boot': 'ultrafast-boot',
  'spring-boot-actuator': 'ultrafast-actuator',
  'spring-boot-autoconfigure': 'ultrafast-boot',
  'spring-context': 'ultrafast-context',
  'spring-context-indexer': '',
  'spring-context-support': 'ultrafast-context-support',
  'spring-core': 'ultrafast-core',
  'spring-core-test': 'ultrafast-core-test',
  'spring-data-commons': 'ultrafast-data-jpa',
  'spring-data-jpa': 'ultrafast-data-jpa',
  'spring-expression': 'ultrafast-expression',
  'spring-instrument': '',
  'spring-jdbc': 'ultrafast-jdbc',
  'spring-jms': 'ultrafast-jms',
  'spring-messaging': 'ultrafast-messaging',
  'spring-orm': 'ultrafast-orm',
  'spring-oxm': 'ultrafast-oxm',
  'spring-r2dbc': 'ultrafast-r2dbc',
  'spring-security-config': 'ultrafast-security',
  'spring-security-core': 'ultrafast-security',
  'spring-security-web': 'ultrafast-security',
  'spring-test': 'ultrafast-test',
  'spring-tx': 'ultrafast-tx',
  'spring-web': 'ultrafast-web',
  'spring-webflux': 'ultrafast-webflux',
  'spring-webmvc': 'ultrafast-webmvc',
  'spring-websocket': 'ultrafast-websocket',
  thymeleaf: 'ultrafast-thymeleaf'
}

const groups = computed(() => [
  { title: t(L.value, 'framework'), rows: data.ledger.modules.filter((m: any) => m.framework), sum: data.ledger.framework },
  { title: t(L.value, 'other'), rows: data.ledger.modules.filter((m: any) => !m.framework), sum: data.ledger.other }
])
const pct = (v: number | null) => (v === null ? 'n/a' : `${num(v, 1)}%`)
</script>

<template>
  <div v-for="g in groups" :key="g.title" class="uf-table-block">
    <p class="uf-table-title">{{ g.title }}</p>
    <table class="uf-table">
      <thead>
        <tr>
          <th>{{ t(L, 'module') }}</th>
          <th>{{ t(L, 'crate') }}</th>
          <th class="r">{{ t(L, 'tests') }}</th>
          <th class="r">{{ t(L, 'passing') }}</th>
          <th class="r">{{ t(L, 'failing') }}</th>
          <th class="r">{{ t(L, 'na') }}</th>
          <th class="r">{{ t(L, 'pct') }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="m in g.rows" :key="m.name">
          <td><code>{{ m.name }}</code></td>
          <td>
            <code v-if="CRATE[m.name]">{{ CRATE[m.name] }}</code>
            <span v-else class="uf-muted">{{ t(L, 'absorbed') }}</span>
          </td>
          <td class="r">{{ num(m.total) }}</td>
          <td class="r">{{ num(m.passing) }}</td>
          <td class="r">{{ num(m.failing) }}</td>
          <td class="r">{{ num(m.na) }}</td>
          <td class="r">{{ pct(m.pct) }}</td>
        </tr>
        <tr class="uf-sum">
          <td colspan="2">{{ t(L, 'total') }}</td>
          <td class="r">{{ num(g.sum.total) }}</td>
          <td class="r">{{ num(g.sum.passing) }}</td>
          <td class="r">{{ num(g.sum.failing) }}</td>
          <td class="r">{{ num(g.sum.na) }}</td>
          <td class="r">{{ pct(g.sum.pct) }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
