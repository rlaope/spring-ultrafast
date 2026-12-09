import { defineConfig, type DefaultTheme } from 'vitepress'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const cargo = fs.readFileSync(path.resolve(here, '../../Cargo.toml'), 'utf8')
const VERSION =
  (cargo.match(/\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/) ?? [])[1] ?? 'main'

const REPO = 'https://github.com/rlaope/spring-ultrafast'

type Locale = 'root' | 'zh' | 'ko' | 'ja'

// Page order is shared by every locale; only labels change.
const PAGES = {
  overview: '',
  how: 'how-it-works',
  modules: 'module-map',
  starter: 'getting-started/jvm-starter',
  rust: 'getting-started/rust-framework',
  cli: 'getting-started/cli',
  compat: 'compatibility',
  bench: 'benchmarks',
  contrib: 'contributing'
} as const

interface Strings {
  label: string
  lang: string
  description: string
  groups: { intro: string; start: string; status: string; community: string }
  pages: Record<keyof typeof PAGES, string>
  outline: string
  prev: string
  next: string
  edit: string
  lastUpdated: string
  langMenu: string
  returnToTop: string
  sidebarMenu: string
  darkMode: string
  lightMode: string
  darkModeSwitch: string
  version: { main: string; history: string }
  notFound: { title: string; quote: string; link: string }
  search: any
}

const S: Record<Locale, Strings> = {
  root: {
    label: 'English',
    lang: 'en-US',
    description:
      'Reference documentation for spring-ultrafast: unchanged Spring Boot apps built as native Rust binaries.',
    groups: { intro: 'Introduction', start: 'Getting Started', status: 'Project Status', community: 'Community' },
    pages: {
      overview: 'Overview',
      how: 'How It Works',
      modules: 'Module Map',
      starter: 'JVM Starter',
      rust: 'Rust Framework',
      cli: 'The ultrafast CLI',
      compat: 'Compatibility',
      bench: 'Benchmarks',
      contrib: 'Contributing'
    },
    outline: 'On this page',
    prev: 'Prev',
    next: 'Next',
    edit: 'Edit this page',
    lastUpdated: 'Last updated',
    langMenu: 'Change language',
    returnToTop: 'Return to top',
    sidebarMenu: 'Menu',
    darkMode: 'Switch to dark theme',
    lightMode: 'Switch to light theme',
    darkModeSwitch: 'Appearance',
    version: { main: 'main (current)', history: 'Commit history' },
    notFound: { title: 'Page not found', quote: 'This page does not exist in this version of the documentation.', link: 'Go to the overview' },
    search: {
      button: { buttonText: 'Search', buttonAriaLabel: 'Search' },
      modal: {
        displayDetails: 'Display detailed list',
        resetButtonTitle: 'Reset search',
        backButtonTitle: 'Close search',
        noResultsText: 'No results for',
        footer: { selectText: 'to select', navigateText: 'to navigate', closeText: 'to close' }
      }
    }
  },
  zh: {
    label: '简体中文',
    lang: 'zh-CN',
    description: 'spring-ultrafast 参考文档：将未经修改的 Spring Boot 应用构建为原生 Rust 二进制文件。',
    groups: { intro: '简介', start: '快速入门', status: '项目状态', community: '社区' },
    pages: {
      overview: '概述',
      how: '工作原理',
      modules: '模块对照',
      starter: 'JVM Starter',
      rust: 'Rust 框架',
      cli: 'ultrafast 命令行工具',
      compat: '兼容性',
      bench: '基准测试',
      contrib: '参与贡献'
    },
    outline: '本页内容',
    prev: '上一页',
    next: '下一页',
    edit: '编辑此页',
    lastUpdated: '最后更新',
    langMenu: '切换语言',
    returnToTop: '返回顶部',
    sidebarMenu: '菜单',
    darkMode: '切换到深色主题',
    lightMode: '切换到浅色主题',
    darkModeSwitch: '外观',
    version: { main: 'main（当前）', history: '提交历史' },
    notFound: { title: '页面不存在', quote: '当前版本的文档中没有这个页面。', link: '返回概述' },
    search: {
      button: { buttonText: '搜索', buttonAriaLabel: '搜索' },
      modal: {
        displayDetails: '显示详细列表',
        resetButtonTitle: '清除查询',
        backButtonTitle: '关闭搜索',
        noResultsText: '没有找到相关结果',
        footer: { selectText: '选择', navigateText: '切换', closeText: '关闭' }
      }
    }
  },
  ko: {
    label: '한국어',
    lang: 'ko-KR',
    description: 'spring-ultrafast 레퍼런스 문서: 코드를 바꾸지 않은 Spring Boot 앱을 네이티브 Rust 바이너리로 빌드합니다.',
    groups: { intro: '소개', start: '시작하기', status: '프로젝트 현황', community: '커뮤니티' },
    pages: {
      overview: '개요',
      how: '동작 원리',
      modules: '모듈 대응표',
      starter: 'JVM 스타터',
      rust: 'Rust 프레임워크',
      cli: 'ultrafast CLI',
      compat: '호환성',
      bench: '벤치마크',
      contrib: '기여하기'
    },
    outline: '이 페이지의 내용',
    prev: '이전',
    next: '다음',
    edit: '이 페이지 편집',
    lastUpdated: '마지막 수정',
    langMenu: '언어 변경',
    returnToTop: '맨 위로',
    sidebarMenu: '메뉴',
    darkMode: '어두운 테마로 전환',
    lightMode: '밝은 테마로 전환',
    darkModeSwitch: '화면 모드',
    version: { main: 'main (현재)', history: '커밋 기록' },
    notFound: { title: '페이지를 찾을 수 없습니다', quote: '이 버전의 문서에는 해당 페이지가 없습니다.', link: '개요로 이동' },
    search: {
      button: { buttonText: '검색', buttonAriaLabel: '검색' },
      modal: {
        displayDetails: '자세히 보기',
        resetButtonTitle: '검색어 지우기',
        backButtonTitle: '검색 닫기',
        noResultsText: '검색 결과가 없습니다',
        footer: { selectText: '선택', navigateText: '이동', closeText: '닫기' }
      }
    }
  },
  ja: {
    label: '日本語',
    lang: 'ja-JP',
    description: 'spring-ultrafast リファレンスドキュメント：変更していない Spring Boot アプリをネイティブ Rust バイナリとしてビルドします。',
    groups: { intro: 'はじめに', start: '入門', status: 'プロジェクトの状況', community: 'コミュニティ' },
    pages: {
      overview: '概要',
      how: '仕組み',
      modules: 'モジュール対応表',
      starter: 'JVM スターター',
      rust: 'Rust フレームワーク',
      cli: 'ultrafast CLI',
      compat: '互換性',
      bench: 'ベンチマーク',
      contrib: 'コントリビューション'
    },
    outline: 'このページの内容',
    prev: '前へ',
    next: '次へ',
    edit: 'このページを編集',
    lastUpdated: '最終更新',
    langMenu: '言語を変更',
    returnToTop: 'トップに戻る',
    sidebarMenu: 'メニュー',
    darkMode: 'ダークテーマに切り替え',
    lightMode: 'ライトテーマに切り替え',
    darkModeSwitch: '外観',
    version: { main: 'main（現在）', history: 'コミット履歴' },
    notFound: { title: 'ページが見つかりません', quote: 'このバージョンのドキュメントにはこのページがありません。', link: '概要へ戻る' },
    search: {
      button: { buttonText: '検索', buttonAriaLabel: '検索' },
      modal: {
        displayDetails: '詳細を表示',
        resetButtonTitle: '検索をリセット',
        backButtonTitle: '検索を閉じる',
        noResultsText: '一致する結果はありません',
        footer: { selectText: '選択', navigateText: '移動', closeText: '閉じる' }
      }
    }
  }
}

function prefix(locale: Locale) {
  return locale === 'root' ? '/' : `/${locale}/`
}

function link(locale: Locale, page: keyof typeof PAGES) {
  return prefix(locale) + PAGES[page]
}

function sidebar(locale: Locale): DefaultTheme.SidebarItem[] {
  const s = S[locale]
  const item = (p: keyof typeof PAGES) => ({ text: s.pages[p], link: link(locale, p) })
  return [
    { text: s.groups.intro, items: [item('overview'), item('how'), item('modules')] },
    { text: s.groups.start, items: [item('starter'), item('rust'), item('cli')] },
    { text: s.groups.status, items: [item('compat'), item('bench')] },
    { text: s.groups.community, items: [item('contrib')] }
  ]
}

function themeConfig(locale: Locale): DefaultTheme.Config {
  const s = S[locale]
  return {
    nav: [
      {
        text: VERSION,
        items: [
          { text: `${s.version.main} · ${VERSION}`, link: prefix(locale) },
          { text: s.version.history, link: `${REPO}/commits/main` }
        ]
      }
    ],
    sidebar: { [prefix(locale)]: sidebar(locale) },
    outline: { level: [2, 3], label: s.outline },
    docFooter: { prev: s.prev, next: s.next },
    editLink: {
      pattern: `${REPO}/edit/main/site/src/:path`,
      text: s.edit
    },
    lastUpdated: { text: s.lastUpdated },
    langMenuLabel: s.langMenu,
    returnToTopLabel: s.returnToTop,
    sidebarMenuLabel: s.sidebarMenu,
    darkModeSwitchLabel: s.darkModeSwitch,
    darkModeSwitchTitle: s.darkMode,
    lightModeSwitchTitle: s.lightMode,
    notFound: {
      title: s.notFound.title,
      quote: s.notFound.quote,
      linkLabel: s.notFound.link,
      linkText: s.notFound.link,
      code: '404'
    }
  }
}

const locales = Object.fromEntries(
  (Object.keys(S) as Locale[]).map((l) => [
    l,
    {
      label: S[l].label,
      lang: S[l].lang,
      link: prefix(l),
      description: S[l].description,
      themeConfig: themeConfig(l)
    }
  ])
)

export default defineConfig({
  title: 'spring-ultrafast',
  base: '/spring-ultrafast/',
  srcDir: 'src',
  lastUpdated: true,
  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/spring-ultrafast/logo.svg' }],
    ['meta', { name: 'theme-color', content: '#6db33f' }]
  ],
  sitemap: { hostname: 'https://rlaope.github.io/spring-ultrafast/' },
  markdown: {
    theme: { light: 'github-light', dark: 'github-dark' }
  },
  locales,
  themeConfig: {
    logo: { src: '/logo.svg', alt: 'spring-ultrafast' },
    siteTitle: 'spring-ultrafast',
    socialLinks: [{ icon: 'github', link: REPO }],
    search: {
      provider: 'local',
      options: {
        miniSearch: {
          options: {
            // CJK text has no spaces between words, so the default whitespace tokenizer would
            // index a whole sentence as one term. Index CJK runs as characters and bigrams.
            // Keep this function self-contained: VitePress serializes it into the client bundle.
            tokenize: (text: string) => {
              const out: string[] = []
              const cjk = /[\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff\uac00-\ud7af\uf900-\ufaff]/
              for (const word of text.split(/[\s\p{P}\p{S}]+/u)) {
                if (!word) continue
                if (!cjk.test(word)) {
                  out.push(word)
                  continue
                }
                let run = ''
                const flush = () => {
                  if (!run) return
                  if (cjk.test(run[0])) {
                    const chars = Array.from(run)
                    for (let i = 0; i < chars.length; i++) {
                      out.push(chars[i])
                      if (i + 1 < chars.length) out.push(chars[i] + chars[i + 1])
                    }
                  } else out.push(run)
                  run = ''
                }
                for (const ch of Array.from(word)) {
                  if (run && cjk.test(ch) !== cjk.test(run[0])) flush()
                  run += ch
                }
                flush()
              }
              return out
            }
          },
          searchOptions: { fuzzy: 0.15, prefix: true }
        },
        locales: {
          root: { translations: S.root.search },
          zh: { translations: S.zh.search },
          ko: { translations: S.ko.search },
          ja: { translations: S.ja.search }
        }
      }
    }
  }
})
