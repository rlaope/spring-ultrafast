<script setup lang="ts">
import { computed } from 'vue'
import { useData } from 'vitepress'
import { data } from '../../data/facts.data'
import { langOf, num } from '../i18n'

const { lang } = useData()
const L = computed(() => langOf(lang.value))
const H = {
  en: ['Gap notes', 'Unported upstream tests listed', 'Table rows (areas, partial assertions)'],
  zh: ['差异说明', '列出的未移植上游测试', '表格条目（功能领域、部分断言）'],
  ko: ['공백 문서', '포팅하지 못한 업스트림 테스트 항목', '표 항목 (영역, 일부만 검증한 assertion)'],
  ja: ['ギャップの記録', '未移植として挙げた上流テスト', '表の行（領域、一部のみ検証したアサーション）']
} as const
const base = 'https://github.com/rlaope/spring-ultrafast/blob/main/'
</script>

<template>
  <table class="uf-table">
    <thead>
      <tr>
        <th>{{ H[L][0] }}</th>
        <th class="r">{{ H[L][1] }}</th>
        <th class="r">{{ H[L][2] }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="g in data.gaps" :key="g.file">
        <td><a :href="base + g.file" target="_blank" rel="noreferrer"><code>{{ g.module }}</code></a></td>
        <td class="r">{{ num(g.tests) }}</td>
        <td class="r">{{ num(g.rows) }}</td>
      </tr>
    </tbody>
  </table>
</template>
