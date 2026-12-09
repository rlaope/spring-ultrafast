<script setup lang="ts">
// One value from the shared facts file, so every locale shows the same number.
// `k` is a dotted path into the data; `module.<name>.<field>` looks up a ledger row.
import { computed } from 'vue'
import { data } from '../../data/facts.data'
import { ms, num } from '../i18n'

const props = defineProps<{ k: string; digits?: number; ms?: boolean }>()

const value = computed(() => {
  const d: any = data
  let v: any
  const m = props.k.match(/^module\.([^.]+)\.(\w+)$/)
  if (m) v = d.ledger.modules.find((x: any) => x.name === m[1])?.[m[2]]
  else v = props.k.split('.').reduce((o: any, key) => (o == null ? o : o[key]), d)
  if (typeof v === 'number') {
    if (props.ms) return ms(v)
    return num(v, props.digits ?? (Number.isInteger(v) ? 0 : 1))
  }
  if (v == null) throw new Error(`Unknown fact: ${props.k}`)
  return String(v)
})
</script>

<template><span class="uf-fact">{{ value }}</span></template>
