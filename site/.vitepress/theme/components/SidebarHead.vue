<script setup lang="ts">
// Sidebar header in the style of the Spring reference docs: project name and a version badge.
import { computed } from 'vue'
import { useData, withBase } from 'vitepress'
import { data } from '../../data/facts.data'

const { localeIndex } = useData()
const home = computed(() => withBase(localeIndex.value === 'root' ? '/' : `/${localeIndex.value}/`))
</script>

<template>
  <div class="uf-sidebar-head">
    <a :href="home" class="uf-sidebar-project">spring-ultrafast</a>
    <span class="uf-version-badge" title="workspace version (Cargo.toml) on main">{{ data.version }}</span>
  </div>
</template>
