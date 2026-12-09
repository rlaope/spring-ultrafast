<script setup lang="ts">
import { computed } from 'vue'
import { useData } from 'vitepress'
import { data } from '../../data/facts.data'
import { langOf, num, t } from '../i18n'

const { lang } = useData()
const L = computed(() => langOf(lang.value))
const short = (s: string) => s.replace('https://github.com/', '')
</script>

<template>
  <table class="uf-table">
    <thead>
      <tr>
        <th>{{ t(L, 'app') }}</th>
        <th>{{ t(L, 'boot') }}</th>
        <th>{{ t(L, 'build') }}</th>
        <th>{{ t(L, 'status') }}</th>
        <th class="r">{{ t(L, 'sources') }}</th>
        <th class="r">{{ t(L, 'resolved') }}</th>
        <th>{{ t(L, 'smoke') }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="a in data.corpus.apps" :key="a.id">
        <td><a :href="`${a.repo}/tree/${a.commit}`" :title="short(a.repo)" target="_blank" rel="noreferrer">{{ a.id }}</a></td>
        <td>{{ a.boot }}</td>
        <td>{{ a.build === 'gradle' ? 'Gradle' : 'Maven' }}</td>
        <td><code>{{ a.status }}</code></td>
        <td class="r">{{ num(a.sources) }}</td>
        <td class="r">{{ a.resolved == null ? '—' : num(a.resolved) }}</td>
        <td><code>{{ a.smoke }}</code></td>
      </tr>
    </tbody>
  </table>
</template>
