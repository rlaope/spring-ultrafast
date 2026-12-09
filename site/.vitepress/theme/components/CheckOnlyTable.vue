<script setup lang="ts">
import { computed } from 'vue'
import { useData } from 'vitepress'
import { data } from '../../data/facts.data'
import { langOf, num, t } from '../i18n'

const { lang } = useData()
const L = computed(() => langOf(lang.value))
const rows = computed(() => [
  { name: 'PetClinic', rev: '1a87d2987d', r: data.checkOnly.petclinic },
  { name: 'RealWorld', rev: 'c3db51391d', r: data.checkOnly.realworld }
])
const base = 'https://github.com/rlaope/spring-ultrafast/blob/main/'
</script>

<template>
  <table class="uf-table">
    <thead>
      <tr>
        <th>{{ t(L, 'project') }}</th>
        <th class="r">{{ t(L, 'release') }}</th>
        <th class="r">{{ t(L, 'sources') }}</th>
        <th class="r">{{ t(L, 'resolved') }}</th>
        <th class="r">{{ t(L, 'unresolved') }}</th>
        <th class="r">{{ t(L, 'constructs') }}</th>
        <th class="r">{{ t(L, 'unmapped') }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="x in rows" :key="x.name">
        <td><a :href="base + x.r.file" target="_blank" rel="noreferrer">{{ x.name }}</a> <code>{{ x.rev }}</code></td>
        <td class="r">{{ x.r.javaRelease }}</td>
        <td class="r">{{ num(x.r.sourceFiles) }}</td>
        <td class="r">{{ num(x.r.resolved) }}</td>
        <td class="r">{{ num(x.r.unresolved) }}</td>
        <td class="r">{{ num(x.r.constructs) }}</td>
        <td class="r">{{ num(x.r.unmapped) }}</td>
      </tr>
    </tbody>
  </table>
</template>
