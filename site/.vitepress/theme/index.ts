import DefaultTheme from 'vitepress/theme'
import { h } from 'vue'
import type { Theme } from 'vitepress'
import Fact from './components/Fact.vue'
import LedgerTable from './components/LedgerTable.vue'
import CorpusTable from './components/CorpusTable.vue'
import BenchTable from './components/BenchTable.vue'
import CheckOnlyTable from './components/CheckOnlyTable.vue'
import GapsTable from './components/GapsTable.vue'
import SidebarHead from './components/SidebarHead.vue'
import './spring.css'

export default {
  extends: DefaultTheme,
  Layout: () => h(DefaultTheme.Layout, null, { 'sidebar-nav-before': () => h(SidebarHead) }),
  enhanceApp({ app }) {
    app.component('Fact', Fact)
    app.component('LedgerTable', LedgerTable)
    app.component('CorpusTable', CorpusTable)
    app.component('BenchTable', BenchTable)
    app.component('CheckOnlyTable', CheckOnlyTable)
    app.component('GapsTable', GapsTable)
  }
} satisfies Theme
