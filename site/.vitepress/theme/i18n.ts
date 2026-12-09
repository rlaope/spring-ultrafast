// Shared UI strings for the data components. Page text lives in the Markdown files.
export type Lang = 'en' | 'zh' | 'ko' | 'ja'

export function langOf(code: string | undefined): Lang {
  const c = (code ?? 'en').toLowerCase()
  if (c.startsWith('zh')) return 'zh'
  if (c.startsWith('ko')) return 'ko'
  if (c.startsWith('ja')) return 'ja'
  return 'en'
}

// Round like Python's f"{v:,.Nf}" (round-half-even on the binary value), which is what
// bench/report.py prints, so the site never disagrees with the committed summaries.
function pyRound(v: number, digits: number) {
  const s = v.toFixed(20)
  const [int, frac = ''] = s.split('.')
  const keep = frac.slice(0, digits)
  const rest = frac.slice(digits)
  let n = BigInt((int.startsWith('-') ? '-' : '') + (int.replace('-', '') + keep || '0'))
  const half = '5' + '0'.repeat(rest.length - 1)
  const neg = v < 0
  const last = Number((neg ? -n : n) % 10n)
  if (rest > half || (rest === half && last % 2 === 1)) n += neg ? -1n : 1n
  const abs = (neg ? -n : n).toString().padStart(digits + 1, '0')
  const i = abs.slice(0, abs.length - digits)
  const f = abs.slice(abs.length - digits)
  return { neg: neg && n !== 0n, i, f }
}

export function num(v: number | null | undefined, digits = 0) {
  if (v === null || v === undefined || Number.isNaN(v)) return 'n/a'
  const { neg, i, f } = pyRound(v, digits)
  const grouped = i.replace(/\B(?=(\d{3})+(?!\d))/g, ',')
  return (neg ? '-' : '') + grouped + (digits ? '.' + f : '')
}

// The benchmark summary (bench/report.py) prints ms below 100 with two decimals.
export function ms(v: number | null | undefined) {
  if (v === null || v === undefined) return 'n/a'
  return v >= 100 ? num(v, 0) : num(v, 2)
}

const T = {
  en: {
    module: 'Spring module',
    crate: 'Rust crate',
    tests: 'Upstream tests',
    passing: 'Ported, passing',
    failing: 'Ported, failing',
    na: 'Not applicable',
    pct: 'Ported',
    total: 'Total',
    framework: 'Spring Framework (22 modules)',
    other: 'Spring Boot, Data, Security, Thymeleaf',
    all: 'All ledger rows',
    absorbed: 'absorbed',
    app: 'App',
    boot: 'Boot',
    build: 'Build',
    status: 'Status',
    sources: 'Java files',
    resolved: 'Resolved references',
    smoke: 'Smoke',
    metric: 'Metric',
    startup: 'Startup to first HTTP 200 (ms)',
    rssIdle: 'RSS idle after startup (MB)',
    rssLoad: 'RSS after load (MB)',
    artifact: 'Deployable artifact (MB)',
    staticDir: 'plus static/ on disk',
    spread: 'spread',
    jvm: 'Spring Boot JVM',
    vt: 'JVM + virtual threads',
    native: 'GraalVM native',
    ultrafast: 'spring-ultrafast (hand port)',
    starter: 'JVM + Ultrafast starter',
    project: 'Pinned project',
    release: 'Java release',
    unresolved: 'Unresolved references',
    constructs: 'UF0002 constructs',
    unmapped: 'UF0001 external keys',
    rps: 'Max-rate throughput (req/s)',
    oneRun: 'single run'
  },
  zh: {
    module: 'Spring 模块',
    crate: 'Rust crate',
    tests: '上游测试',
    passing: '已移植并通过',
    failing: '已移植但失败',
    na: '不适用',
    pct: '移植比例',
    total: '合计',
    framework: 'Spring Framework（22 个模块）',
    other: 'Spring Boot、Data、Security、Thymeleaf',
    all: '账本全部条目',
    absorbed: '已吸收',
    app: '应用',
    boot: 'Boot',
    build: '构建工具',
    status: '状态',
    sources: 'Java 文件',
    resolved: '已解析引用',
    smoke: '冒烟测试',
    metric: '指标',
    startup: '启动到首个 HTTP 200（ms）',
    rssIdle: '启动后空闲 RSS（MB）',
    rssLoad: '负载后 RSS（MB）',
    artifact: '可部署产物（MB）',
    staticDir: '另有磁盘上的 static/',
    spread: '离散度',
    jvm: 'Spring Boot JVM',
    vt: 'JVM + 虚拟线程',
    native: 'GraalVM native',
    ultrafast: 'spring-ultrafast（手工移植）',
    starter: 'JVM + Ultrafast starter',
    project: '固定版本的项目',
    release: 'Java 版本',
    unresolved: '未解析引用',
    constructs: 'UF0002 语法结构',
    unmapped: 'UF0001 外部符号',
    rps: '最大吞吐量（req/s）',
    oneRun: '仅一次运行'
  },
  ko: {
    module: 'Spring 모듈',
    crate: 'Rust 크레이트',
    tests: '업스트림 테스트',
    passing: '포팅·통과',
    failing: '포팅·실패',
    na: '해당 없음',
    pct: '포팅 비율',
    total: '합계',
    framework: 'Spring Framework (22개 모듈)',
    other: 'Spring Boot, Data, Security, Thymeleaf',
    all: '장부 전체',
    absorbed: '흡수됨',
    app: '앱',
    boot: 'Boot',
    build: '빌드 도구',
    status: '상태',
    sources: 'Java 파일',
    resolved: '해석된 참조',
    smoke: '스모크',
    metric: '지표',
    startup: '첫 HTTP 200까지 기동 시간 (ms)',
    rssIdle: '기동 직후 유휴 RSS (MB)',
    rssLoad: '부하 후 RSS (MB)',
    artifact: '배포 산출물 (MB)',
    staticDir: '디스크의 static/ 별도',
    spread: '편차',
    jvm: 'Spring Boot JVM',
    vt: 'JVM + 가상 스레드',
    native: 'GraalVM native',
    ultrafast: 'spring-ultrafast (수동 포팅)',
    starter: 'JVM + Ultrafast 스타터',
    project: '고정된 프로젝트',
    release: 'Java 릴리스',
    unresolved: '미해석 참조',
    constructs: 'UF0002 구문',
    unmapped: 'UF0001 외부 심볼',
    rps: '최대 처리량 (req/s)',
    oneRun: '1회 측정'
  },
  ja: {
    module: 'Spring モジュール',
    crate: 'Rust クレート',
    tests: 'アップストリームのテスト',
    passing: '移植済み・成功',
    failing: '移植済み・失敗',
    na: '対象外',
    pct: '移植率',
    total: '合計',
    framework: 'Spring Framework（22 モジュール）',
    other: 'Spring Boot、Data、Security、Thymeleaf',
    all: '台帳の全行',
    absorbed: '吸収済み',
    app: 'アプリ',
    boot: 'Boot',
    build: 'ビルドツール',
    status: '状態',
    sources: 'Java ファイル',
    resolved: '解決済み参照',
    smoke: 'スモーク',
    metric: '指標',
    startup: '最初の HTTP 200 までの起動時間（ms）',
    rssIdle: '起動直後のアイドル RSS（MB）',
    rssLoad: '負荷後の RSS（MB）',
    artifact: 'デプロイ成果物（MB）',
    staticDir: 'ほかにディスク上の static/',
    spread: 'ばらつき',
    jvm: 'Spring Boot JVM',
    vt: 'JVM + 仮想スレッド',
    native: 'GraalVM native',
    ultrafast: 'spring-ultrafast（手作業の移植）',
    starter: 'JVM + Ultrafast スターター',
    project: '固定したプロジェクト',
    release: 'Java リリース',
    unresolved: '未解決の参照',
    constructs: 'UF0002 構文',
    unmapped: 'UF0001 外部シンボル',
    rps: '最大スループット（req/s）',
    oneRun: '1 回のみ'
  }
} as const

export type Key = keyof (typeof T)['en']
export function t(lang: Lang, key: Key): string {
  return T[lang][key]
}
