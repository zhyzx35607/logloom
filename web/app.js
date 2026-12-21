(() => {
  const PAGE_SIZE = 50;
  const RECENT_KEY = 'logloom:recent';
  const initialParams = new URLSearchParams(window.location.search);
  const startFollowing = initialParams.get('follow') === '1';
  const startOnBookmarks = initialParams.get('bookmarks') === '1';
  const startOnCompare = initialParams.get('compare') === '1';
  const startOnEventTimeline = initialParams.get('event_timeline') === '1';
  const startOnErrorTimeline = initialParams.get('error_timeline') === '1';
  const startOnTimeWindowContext = initialParams.get('time_window_context') === '1';
  const initialErrorGroup = initialParams.has('error_level') && initialParams.has('error_message')
    ? { level: initialParams.get('error_level') || '', message: initialParams.get('error_message') || '' }
    : null;
  const state = {
    meta: null,
    results: [],
    total: 0,
    offset: 0,
    emptyResultsMessage: '',
    exceptionSummaries: [],
    exceptionSummary: initialErrorGroup ? '' : (initialParams.get('summary') || ''),
    exceptionSummaryVersion: 0,
    errorGroups: [],
    errorMessageRankings: [],
    errorMessageRankingVersion: 0,
    errorMessageRankingTotalEntries: 0,
    expandedErrorMessageRankings: new Set(),
    errorGroup: initialErrorGroup,
    errorGroupVersion: 0,
    errorGroupFilters: {
      service: initialParams.get('group_service') || '',
      level: initialParams.get('group_level') || '',
      from: initialParams.get('group_from') || '',
      to: initialParams.get('group_to') || '',
    },
    errorGroupParams: '',
    errorGroupTotalGroups: 0,
    errorGroupTotalEntries: 0,
    errorGroupLoading: false,
    errorGroupLoaded: false,
    errorGroupExporting: false,
    expandedErrorGroups: new Set(),
    errorGroupContextVersion: 0,
    errorGroupContextReturn: null,
    errorWindowCompareVersion: 0,
    errorWindowCompareReport: null,
    errorWindowCompareRows: [],
    errorWindowCompareCounts: null,
    expandedErrorWindowRows: new Set(),
    expanded: new Set(),
    eventContextVersions: new Map(),
    contextRanges: new Map(),
    contextVersions: new Map(),
    tailing: false,
    tailPaused: false,
    tailPending: [],
    tailCount: 0,
    tailTimer: null,
    lastTailId: -1,
    tailStatusMessage: '',
    tailStatusMessageUntil: 0,
    tailAckGeneration: 0,
    requestVersion: 0,
    searching: false,
    resultsMatchFilters: false,
    view: 'logs',
    bookmarks: [],
    bookmarksLoaded: false,
    savedSearches: [],
    expandedBookmarkContexts: new Set(),
    bookmarkContextRanges: new Map(),
    bookmarkContextVersions: new Map(),
    bookmarkContexts: new Map(),
    compareResults: [],
    compareCounts: { added: 0, removed: 0, increased: 0, decreased: 0, unchanged: 0 },
    compareExpanded: new Set(),
    timelineBuckets: [],
    timelineSelection: null,
    timelineRangeSnapshot: null,
    timelineVersion: 0,
    timelineActualGranularity: null,
    timelineTimestampedCount: 0,
    timelineUntimestampedCount: 0,
    timelineMissingTimestampCount: 0,
    timelineInvalidTimestampCount: 0,
    untimestampedOnly: false,
    levelInsights: null,
    insightsVersion: 0,
    fieldStatsVersion: 0,
    fieldStats: null,
    requestTrailVersion: 0,
    requestTrail: null,
    requestTrailQuery: null,
    requestContextVersion: 0,
    requestContextReturnState: null,
    requestContext: null,
    eventTimelineReport: null,
    eventTimelineVersion: 0,
    eventTimelineParams: '',
    eventTimelineHits: [],
    eventTimelineDirty: false,
    eventTimelineLoading: false,
    eventTimelineRefreshTimer: null,
    errorTimelineReport: null,
    errorTimelineVersion: 0,
    errorTimelineParams: '',
    errorTimelineDirty: false,
    errorTimelineRefreshTimer: null,
    timeWindowContextReport: null,
    timeWindowContextVersion: 0,
    timeWindowContextParams: '',
  };
  let resultScrollAnchorVersion = 0;
  let resultScrollAnchorStyle = null;

  const elements = {
    sources: document.querySelector('#source-list'),
    sourceTotal: document.querySelector('#source-total'),
    keywords: document.querySelector('#keyword-list'),
    recent: document.querySelector('#recent-list'),
    clearRecent: document.querySelector('#clear-recent'),
    subtitle: document.querySelector('#workspace-subtitle'),
    updatedAt: document.querySelector('#updated-at'),
    searchForm: document.querySelector('#search-form'),
    query: document.querySelector('#query-input'),
    level: document.querySelector('#level-filter'),
    from: document.querySelector('#from-filter'),
    to: document.querySelector('#to-filter'),
    field: document.querySelector('#field-filter'),
    value: document.querySelector('#value-filter'),
    exportBefore: document.querySelector('#export-before'),
    exportAfter: document.querySelector('#export-after'),
    reset: document.querySelector('#reset-button'),
    saveSearch: document.querySelector('#save-search-button'),
    savedSearchList: document.querySelector('#saved-search-list'),
    savedSearchStatus: document.querySelector('#saved-search-status'),
    export: document.querySelector('#export-button'),
    exportJsonl: document.querySelector('#export-jsonl-button'),
    exportCsv: document.querySelector('#export-csv-button'),
    tail: document.querySelector('#tail-button'),
    tailPause: document.querySelector('#tail-pause-button'),
    followLatest: document.querySelector('#follow-latest'),
    tailNewCount: document.querySelector('#tail-new-count'),
    source: document.querySelector('#source-filter'),
    count: document.querySelector('#result-count'),
    resultCaption: document.querySelector('#result-caption'),
    range: document.querySelector('#result-range'),
    exceptionSummaryList: document.querySelector('#exception-summary-list'),
    clearExceptionFilter: document.querySelector('#clear-exception-filter'),
    errorGroupList: document.querySelector('#error-group-list'),
    errorMessageRankingList: document.querySelector('#error-message-ranking-list'),
    errorMessageRankingStatus: document.querySelector('#error-message-ranking-status'),
    errorGroupForm: document.querySelector('#error-group-form'),
    errorGroupService: document.querySelector('#error-group-service'),
    errorGroupLevel: document.querySelector('#error-group-level'),
    errorGroupFrom: document.querySelector('#error-group-from'),
    errorGroupTo: document.querySelector('#error-group-to'),
    errorGroupReset: document.querySelector('#error-group-reset'),
    errorGroupExportJson: document.querySelector('#error-group-export-json'),
    errorGroupExportHtml: document.querySelector('#error-group-export-html'),
    errorGroupFilterSummary: document.querySelector('#error-group-filter-summary'),
    errorGroupStatus: document.querySelector('#error-group-status'),
    clearErrorGroupFilter: document.querySelector('#clear-error-group-filter'),
    errorGroupContext: document.querySelector('#error-group-context'),
    errorWindowCompareForm: document.querySelector('#error-window-compare-form'),
    errorWindowBeforeFrom: document.querySelector('#error-window-before-from'),
    errorWindowBeforeTo: document.querySelector('#error-window-before-to'),
    errorWindowAfterFrom: document.querySelector('#error-window-after-from'),
    errorWindowAfterTo: document.querySelector('#error-window-after-to'),
    compareErrorWindowsButton: document.querySelector('#compare-error-windows-button'),
    errorWindowCompareStatus: document.querySelector('#error-window-compare-status'),
    errorWindowCompareResults: document.querySelector('#error-window-compare-results'),
    list: document.querySelector('#results-list'),
    more: document.querySelector('#load-more'),
    error: document.querySelector('#error-banner'),
    indexStatus: document.querySelector('#index-status'),
    searchPanel: document.querySelector('#search-panel'),
    timelinePanel: document.querySelector('#timeline-panel'),
    insightsPanel: document.querySelector('#level-insights-panel'),
    timelineGranularity: document.querySelector('#timeline-granularity'),
    timelineChart: document.querySelector('#timeline-chart'),
    timelineUntimestamped: document.querySelector('#timeline-untimestamped'),
    timelineUntimestampedCount: document.querySelector('#timeline-untimestamped-count'),
    timelineSummary: document.querySelector('#timeline-summary'),
    timelineStatus: document.querySelector('#timeline-status'),
    timelineStart: document.querySelector('#timeline-start'),
    timelineEnd: document.querySelector('#timeline-end'),
    timelineReset: document.querySelector('#timeline-reset'),
    insightsSummary: document.querySelector('#insights-summary'),
    insightsLive: document.querySelector('#insights-live'),
    levelCounts: document.querySelector('#level-counts'),
    levelPeaks: document.querySelector('#level-peaks'),
    fieldStatsSummary: document.querySelector('#field-stats-summary'),
    fieldStatsStatus: document.querySelector('#field-stats-status'),
    fieldStatsValues: document.querySelector('#field-stats-values'),
    fieldStatsExportJson: document.querySelector('#field-stats-export-json'),
    fieldStatsExportCsv: document.querySelector('#field-stats-export-csv'),
    resultsSection: document.querySelector('#results-section'),
    bookmarksView: document.querySelector('#bookmarks-view'),
    compareView: document.querySelector('#compare-view'),
    bookmarksButton: document.querySelector('#bookmarks-button'),
    compareButton: document.querySelector('#compare-button'),
    logsNav: document.querySelector('#logs-nav'),
    bookmarksNav: document.querySelector('#bookmarks-nav'),
    compareNav: document.querySelector('#compare-nav'),
    eventTimelineNav: document.querySelector('#event-timeline-nav'),
    eventTimelineButton: document.querySelector('#event-timeline-button'),
    eventTimelineView: document.querySelector('#event-timeline-view'),
    eventTimelineForm: document.querySelector('#event-timeline-form'),
    eventTimelineQuery: document.querySelector('#event-timeline-query'),
    eventTimelineWindow: document.querySelector('#event-timeline-window'),
    eventTimelineLevel: document.querySelector('#event-timeline-level'),
    eventTimelineFrom: document.querySelector('#event-timeline-from'),
    eventTimelineTo: document.querySelector('#event-timeline-to'),
    eventTimelineReset: document.querySelector('#event-timeline-reset'),
    eventTimelineStatus: document.querySelector('#event-timeline-status'),
    eventTimelineEvents: document.querySelector('#event-timeline-events'),
    eventTimelineExportMarkdown: document.querySelector('#event-timeline-export-markdown'),
    eventTimelineExportJson: document.querySelector('#event-timeline-export-json'),
    errorTimelineNav: document.querySelector('#error-timeline-nav'),
    errorTimelineButton: document.querySelector('#error-timeline-button'),
    errorTimelineView: document.querySelector('#error-timeline-view'),
    errorTimelineForm: document.querySelector('#error-timeline-form'),
    errorTimelineWindow: document.querySelector('#error-timeline-window'),
    errorTimelineFrom: document.querySelector('#error-timeline-from'),
    errorTimelineTo: document.querySelector('#error-timeline-to'),
    errorTimelineReset: document.querySelector('#error-timeline-reset'),
    errorTimelineStatus: document.querySelector('#error-timeline-status'),
    errorTimelineBuckets: document.querySelector('#error-timeline-buckets'),
    timeWindowContextNav: document.querySelector('#time-window-context-nav'),
    timeWindowContextView: document.querySelector('#time-window-context-view'),
    timeWindowContextForm: document.querySelector('#time-window-context-form'),
    timeWindowContextFrom: document.querySelector('#time-window-context-from'),
    timeWindowContextTo: document.querySelector('#time-window-context-to'),
    timeWindowContextBefore: document.querySelector('#time-window-context-before'),
    timeWindowContextAfter: document.querySelector('#time-window-context-after'),
    timeWindowContextReset: document.querySelector('#time-window-context-reset'),
    timeWindowContextStatus: document.querySelector('#time-window-context-status'),
    timeWindowContextEntries: document.querySelector('#time-window-context-entries'),
    timeWindowContextExport: document.querySelector('#time-window-context-export'),
    bookmarkTotal: document.querySelector('#bookmark-total'),
    bookmarkQuery: document.querySelector('#bookmark-query'),
    bookmarkSource: document.querySelector('#bookmark-source'),
    bookmarkLevel: document.querySelector('#bookmark-level'),
    bookmarkReset: document.querySelector('#bookmark-reset'),
    bookmarkCount: document.querySelector('#bookmark-count'),
    bookmarkUpdated: document.querySelector('#bookmark-updated'),
    bookmarksList: document.querySelector('#bookmarks-list'),
    bookmarksExport: document.querySelector('#bookmarks-export-button'),
    compareBaseline: document.querySelector('#compare-baseline'),
    compareCandidate: document.querySelector('#compare-candidate'),
    compareBaselineFile: document.querySelector('#compare-baseline-file'),
    compareCandidateFile: document.querySelector('#compare-candidate-file'),
    compareRun: document.querySelector('#compare-run'),
    compareNormalize: document.querySelector('#compare-normalize'),
    compareKindFilter: document.querySelector('#compare-kind-filter'),
    compareLevelFilter: document.querySelector('#compare-level-filter'),
    compareExport: document.querySelector('#compare-export'),
    compareStatus: document.querySelector('#compare-status'),
    compareResults: document.querySelector('#compare-results'),
    requestTrailTools: document.querySelector('#request-trail-tools'),
    requestTrailForm: document.querySelector('#request-trail-form'),
    requestTrailId: document.querySelector('#request-trail-id'),
    requestTrailKind: document.querySelector('#request-trail-kind'),
    requestTrailField: document.querySelector('#request-trail-field'),
    requestTrailPattern: document.querySelector('#request-trail-pattern'),
    requestTrailStatus: document.querySelector('#request-trail-status'),
    requestTrailEvents: document.querySelector('#request-trail-events'),
    requestTrailExport: document.querySelector('#request-trail-export'),
  };

  const requestContextView = document.createElement('section');
  requestContextView.className = 'request-context-view';
  requestContextView.dataset.testid = 'request-context-view';
  requestContextView.setAttribute('aria-label', '请求上下文');
  requestContextView.hidden = true;
  elements.resultsSection.prepend(requestContextView);
  elements.requestContextView = requestContextView;

  function escapeHtml(value) {
    return String(value ?? '').replace(/[&<>"']/g, (character) => ({
      '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
    })[character]);
  }

  function asArray(value) {
    return Array.isArray(value) ? value : [];
  }

  function number(value) {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : 0;
  }

  function formatCount(value) {
    return number(value).toLocaleString('zh-CN');
  }

  function localTimeToUtc(value, isEnd = false) {
    if (!value) return '';
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return '';
    if (value.length <= 16 && isEnd) date.setSeconds(59, 999);
    return date.toISOString();
  }

  function localDateTime(value) {
    const date = new Date(value * 1000);
    const two = (part) => String(part).padStart(2, '0');
    return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}T${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}.${String(date.getMilliseconds()).padStart(3, '0')}`;
  }

  function displayTimelineTime(value) {
    if (!Number.isFinite(Number(value))) return '';
    return new Date(Number(value) * 1000).toLocaleString('zh-CN', {
      year: 'numeric', month: '2-digit', day: '2-digit',
      hour: '2-digit', minute: '2-digit', second: '2-digit',
    });
  }

  function timelineInterval(start, end, endInclusive = false) {
    return `${displayTimelineTime(start)} 至 ${displayTimelineTime(end)}（含起点、${endInclusive ? '含' : '不含'}终点）`;
  }

  function previousFloat(value) {
    if (value === 0) return -Number.MIN_VALUE;
    const buffer = new ArrayBuffer(8);
    const view = new DataView(buffer);
    view.setFloat64(0, value);
    let high = view.getUint32(0);
    let low = view.getUint32(4);
    if (value > 0) {
      if (low === 0) { high -= 1; low = 0xffffffff; } else low -= 1;
    } else if (low === 0xffffffff) { high += 1; low = 0; } else low += 1;
    view.setUint32(0, high);
    view.setUint32(4, low);
    return view.getFloat64(0);
  }

  async function api(path, options = {}) {
    const response = await fetch(path, {
      ...options,
      headers: { Accept: 'application/json', ...(options.headers || {}) },
    });
    if (!response.ok) {
      const body = await response.text();
      throw new Error(body || `请求失败（${response.status}）`);
    }
    return response.json();
  }

  function setSavedSearchStatus(message, isError = false) {
    elements.savedSearchStatus.textContent = message;
    elements.savedSearchStatus.classList.toggle('error', isError);
  }

  function renderSavedSearches() {
    elements.savedSearchList.innerHTML = state.savedSearches.length
      ? state.savedSearches.map((savedSearch) => {
        const description = [
          savedSearch.query || savedSearch.q || '不限关键词',
          savedSearch.level || '全部级别',
          savedSearch.source || '全部文件',
          savedSearch.from ? `始于 ${savedSearch.from}` : '',
          savedSearch.to ? `止于 ${savedSearch.to}` : '',
          savedSearch.field ? `${savedSearch.field}${savedSearch.value ? `=${savedSearch.value}` : ''}` : '',
        ].filter(Boolean).join(' · ');
        return `<article class="saved-search-item" data-id="${escapeHtml(savedSearch.id)}">
          <button type="button" class="saved-search-run" data-action="run" title="${escapeHtml(description)}"><span>${escapeHtml(savedSearch.name)}</span><small>${escapeHtml(description)}</small></button>
          <div class="saved-search-actions"><button type="button" class="saved-search-action" data-action="rename">重命名</button><button type="button" class="saved-search-action danger" data-action="delete">删除</button></div>
        </article>`;
      }).join('')
      : '<span class="saved-search-empty">还没有保存的搜索</span>';
  }

  async function loadSavedSearches() {
    const response = await api('/api/saved-searches');
    state.savedSearches = asArray(response.results ?? response.saved_searches ?? response);
    renderSavedSearches();
  }

  async function saveCurrentSearch() {
    const name = window.prompt('为当前搜索输入名称');
    if (!name?.trim()) return;
    const params = queryParams();
    const savedSearch = {
      name: name.trim(),
      query: params.get('q') || '',
      level: params.get('level') || '',
      source: params.get('source') || '',
      from: params.get('from') || '',
      to: params.get('to') || '',
      field: params.get('field') || '',
      value: params.get('value') || '',
    };
    try {
      await api('/api/saved-searches', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(savedSearch),
      });
      await loadSavedSearches();
      setSavedSearchStatus(`已保存“${savedSearch.name}”`);
    } catch (error) {
      setSavedSearchStatus(`保存失败：${error.message}`, true);
    }
  }

  async function renameSavedSearch(savedSearch) {
    const name = window.prompt('修改搜索名称', savedSearch.name);
    if (!name?.trim() || name.trim() === savedSearch.name) return;
    try {
      await api(`/api/saved-searches/${encodeURIComponent(savedSearch.id)}`, {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: name.trim() }),
      });
      await loadSavedSearches();
      setSavedSearchStatus(`已重命名为“${name.trim()}”`);
    } catch (error) {
      setSavedSearchStatus(`重命名失败：${error.message}`, true);
    }
  }

  async function deleteSavedSearch(savedSearch) {
    if (!window.confirm(`删除已保存的搜索“${savedSearch.name}”？`)) return;
    try {
      await api(`/api/saved-searches/${encodeURIComponent(savedSearch.id)}`, { method: 'DELETE' });
      await loadSavedSearches();
      setSavedSearchStatus(`已删除“${savedSearch.name}”`);
    } catch (error) {
      setSavedSearchStatus(`删除失败：${error.message}`, true);
    }
  }

  function selectOption(select, value, label) {
    if (value && ![...select.options].some((option) => option.value === value)) {
      const option = document.createElement('option');
      option.value = value;
      option.textContent = label;
      select.append(option);
    }
    select.value = value || '';
  }

  function savedTimeInputValue(value) {
    if (value === null || value === undefined || value === '') return '';
    const numeric = Number(value);
    const date = Number.isFinite(numeric) && String(value).trim() !== ''
      ? new Date(numeric * 1000)
      : new Date(value);
    return Number.isNaN(date.getTime()) ? '' : localDateTime(date.getTime() / 1000);
  }

  async function runSavedSearch(savedSearch) {
    window.clearTimeout(searchTimer);
    ++state.requestVersion;
    state.timelineVersion += 1;
    state.insightsVersion += 1;
    state.exceptionSummaryVersion += 1;
    state.errorGroupVersion += 1;
    invalidateErrorGroupContextReturn();
    elements.from.value = '';
    elements.to.value = '';
    elements.field.value = '';
    elements.value.value = '';
    elements.query.value = savedSearch.query ?? savedSearch.q ?? '';
    selectOption(elements.level, savedSearch.level || '', savedSearch.level || '');
    selectOption(elements.source, savedSearch.source || '', savedSearch.source || '');
    elements.from.value = savedTimeInputValue(savedSearch.from);
    elements.to.value = savedTimeInputValue(savedSearch.to);
    elements.field.value = savedSearch.field || '';
    elements.value.value = savedSearch.value || '';
    state.untimestampedOnly = false;
    state.exceptionSummary = '';
    state.errorGroup = null;
    state.expanded.clear();
    state.resultsMatchFilters = false;
    state.searching = true;
    state.emptyResultsMessage = '';
    state.offset = 0;
    state.results = [];
    state.total = 0;
    const fromSeconds = Number(savedSearch.from);
    const toSeconds = Number(savedSearch.to);
    state.timelineSelection = savedSearch.from !== null && savedSearch.from !== undefined
      && savedSearch.to !== null && savedSearch.to !== undefined
      && String(savedSearch.from).trim() !== '' && String(savedSearch.to).trim() !== ''
      && Number.isFinite(fromSeconds) && Number.isFinite(toSeconds)
      ? { from: fromSeconds, to: toSeconds }
      : null;
    state.timelineRangeSnapshot = null;
    renderTimelineControls();
    renderTimeline();
    renderErrorGroups();
    renderExceptionSummaries();
    setView('logs');
    updateFilteredExportButtons();
    clearError();
    setSavedSearchStatus(`正在运行“${savedSearch.name}”…`);
    await search();
    const statusMessage = state.resultsMatchFilters
      ? state.total
        ? `已运行“${savedSearch.name}”，命中 ${formatCount(state.total)} 条日志`
        : `已运行“${savedSearch.name}”，没有匹配的日志`
      : `运行失败：${elements.error.textContent || '搜索失败'}`;
    setSavedSearchStatus(statusMessage, !state.resultsMatchFilters);
  }

  elements.saveSearch.addEventListener('click', saveCurrentSearch);
  elements.savedSearchList.addEventListener('click', (event) => {
    const action = event.target.closest('[data-action]')?.dataset.action;
    if (!action) return;
    const item = event.target.closest('.saved-search-item');
    const savedSearch = state.savedSearches.find((searchItem) => String(searchItem.id) === item?.dataset.id);
    if (!savedSearch) return;
    if (action === 'run') runSavedSearch(savedSearch);
    if (action === 'rename') renameSavedSearch(savedSearch);
    if (action === 'delete') deleteSavedSearch(savedSearch);
  });

  function showError(message) {
    elements.error.textContent = message;
    elements.error.hidden = false;
  }

  function clearError() {
    elements.error.hidden = true;
    elements.error.textContent = '';
  }

  function readRecent() {
    try {
      const recent = JSON.parse(localStorage.getItem(RECENT_KEY) || '[]');
      return Array.isArray(recent) ? recent.filter((item) => typeof item === 'string') : [];
    } catch {
      return [];
    }
  }

  function writeRecent(name) {
    if (!name) return;
    const recent = [name, ...readRecent().filter((item) => item !== name)].slice(0, 5);
    try { localStorage.setItem(RECENT_KEY, JSON.stringify(recent)); } catch { /* Storage can be unavailable in private browsing. */ }
    renderRecent();
  }

  function renderRecent() {
    const recent = readRecent();
    elements.recent.innerHTML = recent.length
      ? recent.map((name) => `<li class="recent-item" title="${escapeHtml(name)}">${escapeHtml(name)}</li>`).join('')
      : '<li class="side-empty">还没有最近记录</li>';
  }

  function renderMeta(meta) {
    state.meta = meta;
    const sources = asArray(meta.sources);
    const total = number(meta.count);
    refreshCompareSources(sources);
    const selectedSource = elements.source.value;
    elements.source.innerHTML = '<option value="">全部来源</option>' + sources.map((source, index) => {
      const name = typeof source === 'string' ? source : (source.name || `日志 ${index + 1}`);
      return `<option value="${escapeHtml(name)}">${escapeHtml(name)}</option>`;
    }).join('');
    if (sources.some((source, index) => (typeof source === 'string' ? source : (source.name || `日志 ${index + 1}`)) === selectedSource)) {
      elements.source.value = selectedSource;
    }
    elements.sourceTotal.textContent = formatCount(sources.length);
    elements.sources.innerHTML = sources.length
      ? sources.map((source, index) => {
        const name = typeof source === 'string' ? source : (source.name || `日志 ${index + 1}`);
        const count = typeof source === 'string' ? 0 : source.count;
        return `<li class="source-item${index === 0 ? ' active' : ''}" title="${escapeHtml(name)}"><span class="source-glyph">▤</span><span class="source-name">${escapeHtml(name)}</span><span class="source-count">${formatCount(count)}</span></li>`;
      }).join('')
      : '<li class="side-empty">未找到日志文件</li>';

    const levels = Array.isArray(meta.levels)
      ? meta.levels
      : Object.entries(meta.levels || {}).map(([level, count]) => ({ level, count }));
    const selectedLevel = elements.level.value;
    elements.level.innerHTML = '<option value="">全部级别</option>' + levels.map((item) => {
      const level = typeof item === 'string' ? item : item.level;
      const count = typeof item === 'string' ? '' : ` (${formatCount(item.count)})`;
      return `<option value="${escapeHtml(level)}">${escapeHtml(level)}${count}</option>`;
    }).join('');
    if (levels.some((item) => (typeof item === 'string' ? item : item.level) === selectedLevel)) {
      elements.level.value = selectedLevel;
    }
    const selectedEventTimelineLevel = elements.eventTimelineLevel.value;
    elements.eventTimelineLevel.innerHTML = elements.level.innerHTML;
    if (levels.some((item) => (typeof item === 'string' ? item : item.level) === selectedEventTimelineLevel)) {
      elements.eventTimelineLevel.value = selectedEventTimelineLevel;
    }

    const keywords = Array.isArray(meta.keywords)
      ? meta.keywords
      : Object.entries(meta.keywords || {}).map(([keyword, count]) => ({ keyword, count }));
    elements.keywords.innerHTML = keywords.length
      ? keywords.map((item) => {
        const keyword = typeof item === 'string' ? item : item.keyword;
        const count = typeof item === 'string' ? '' : item.count;
        return `<button type="button" class="keyword-chip" data-keyword="${escapeHtml(keyword)}">${escapeHtml(keyword)}${count === '' ? '' : `<span class="chip-count">${formatCount(count)}</span>`}</button>`;
      }).join('')
      : '<span class="side-empty">未发现异常关键词</span>';
    elements.subtitle.textContent = sources.length
      ? `已载入 ${formatCount(total)} 条日志，覆盖 ${sources.length} 个文件`
      : '搜索、筛选并追踪当前日志中的异常';
    elements.indexStatus.textContent = `${formatCount(total)} 条日志已建立索引`;
    for (const source of sources) {
      writeRecent(typeof source === 'string' ? source : source.name);
    }
    if (total > 0) state.lastTailId = Math.max(state.lastTailId, total - 1);
  }

  function refreshCompareSources(sources = asArray(state.meta?.sources)) {
    for (const select of [elements.compareBaseline, elements.compareCandidate]) {
      if (!select) continue;
      const selected = select.value;
      select.innerHTML = '<option value="">选择已载入日志</option>' + asArray(sources).map((source, index) => {
        const name = typeof source === 'string' ? source : (source.name || `日志 ${index + 1}`);
        return `<option value="${escapeHtml(name)}">${escapeHtml(name)}</option>`;
      }).join('');
      if (asArray(sources).some((source, index) => (typeof source === 'string' ? source : (source.name || `日志 ${index + 1}`)) === selected)) {
        select.value = selected;
      }
    }
  }

  function queryParams() {
    const params = new URLSearchParams();
    const values = {
      q: elements.query.value.trim(),
      level: elements.level.value,
      from: state.untimestampedOnly ? '' : state.timelineSelection ? String(state.timelineSelection.from) : localTimeToUtc(elements.from.value),
      to: state.untimestampedOnly ? '' : state.timelineSelection ? String(state.timelineSelection.to) : localTimeToUtc(elements.to.value, true),
      field: elements.field.value.trim(),
      value: elements.value.value.trim(),
      source: elements.source.value,
      untimestamped: state.untimestampedOnly ? '1' : '',
    };
    for (const [key, value] of Object.entries(values)) {
      if (value) params.set(key, value);
    }
    if (state.exceptionSummary) params.set('summary', state.exceptionSummary);
    if (state.errorGroup) {
      params.set('error_level', state.errorGroup.level);
      params.set('error_message', state.errorGroup.message);
    }
    return params;
  }

  function updateFilteredExportButtons() {
    const disabled = state.view !== 'logs' || state.searching || !state.resultsMatchFilters || state.total === 0;
    elements.exportJsonl.disabled = disabled;
    elements.exportCsv.disabled = disabled;
  }

  function exportFilteredResults(format) {
    if (state.view !== 'logs' || state.searching || !state.resultsMatchFilters || state.total === 0) return;
    const params = queryParams();
    params.set('format', format);
    window.location.href = `/api/export?${params}`;
  }

  function timelineParams() {
    const params = new URLSearchParams();
    const values = {
      q: elements.query.value.trim(),
      level: elements.level.value,
      field: elements.field.value.trim(),
      value: elements.value.value.trim(),
      source: elements.source.value,
    };
    if (elements.timelineGranularity.value !== 'auto') {
      values.granularity = elements.timelineGranularity.value;
    }
    for (const [key, value] of Object.entries(values)) {
      if (value) params.set(key, value);
    }
    return params;
  }

  function renderTimelineControls() {
    elements.timelineUntimestampedCount.textContent = formatCount(state.timelineUntimestampedCount);
    elements.timelineUntimestamped.disabled = !state.timelineUntimestampedCount && !state.untimestampedOnly;
    elements.timelineUntimestamped.setAttribute('aria-pressed', String(state.untimestampedOnly));
    elements.timelineUntimestamped.classList.toggle('active', state.untimestampedOnly);
    elements.from.disabled = state.untimestampedOnly;
    elements.to.disabled = state.untimestampedOnly;
  }

  function renderExceptionSummaries() {
    const summaries = state.exceptionSummaries;
    elements.clearExceptionFilter.hidden = !state.exceptionSummary;
    elements.exceptionSummaryList.innerHTML = summaries.length
      ? summaries.map((item) => {
        const summary = String(item.summary || '未命名异常');
        const errorType = String(item.error_type || '异常');
        const active = summary === state.exceptionSummary;
        return `<button class="exception-summary-chip${active ? ' selected' : ''}" type="button" data-exception-summary="${escapeHtml(summary)}" aria-pressed="${active}" title="筛选 ${escapeHtml(summary)}">
          <span class="exception-summary-type">${escapeHtml(errorType)}</span><span class="exception-summary-text">${escapeHtml(summary)}</span><span class="exception-summary-count">${formatCount(item.count)} 次</span>
        </button>`;
      }).join('')
      : '<span class="exception-summary-empty">当前日志中没有识别到 Python 或 Java 异常堆栈</span>';
  }

  async function loadExceptionSummaries() {
    const version = ++state.exceptionSummaryVersion;
    const params = new URLSearchParams();
    if (elements.source.value) params.set('source', elements.source.value);
    try {
      const response = await api(`/api/events?${params}`);
      if (version !== state.exceptionSummaryVersion) return;
      state.exceptionSummaries = asArray(response.summaries);
      renderExceptionSummaries();
    } catch (error) {
      if (version !== state.exceptionSummaryVersion) return;
      state.exceptionSummaries = [];
      elements.clearExceptionFilter.hidden = !state.exceptionSummary;
      elements.exceptionSummaryList.innerHTML = `<span class="exception-summary-empty">异常摘要暂不可用：${escapeHtml(error.message)}</span>`;
    }
  }

  function errorGroupQueryParams(searchParams = queryParams()) {
    const params = new URLSearchParams(searchParams);
    for (const key of ['summary', 'error_level', 'error_message', 'limit', 'offset']) params.delete(key);
    for (const [key, value] of Object.entries(state.errorGroupFilters)) {
      params.delete(`group_${key}`);
      if (value) params.set(`group_${key}`, value);
    }
    return params;
  }

  function updateErrorGroupExportButtons() {
    const disabled = state.errorGroupLoading || !state.errorGroupLoaded || state.errorGroupExporting;
    elements.errorGroupExportJson.disabled = disabled;
    elements.errorGroupExportHtml.disabled = disabled;
  }

  function renderErrorGroupFilterSummary() {
    const filters = state.errorGroupFilters;
    const conditions = [];
    if (filters.service) conditions.push(`服务：${filters.service}`);
    if (filters.level) conditions.push(`级别：${filters.level}`);
    if (filters.from) conditions.push(`开始：${savedTimeInputValue(filters.from).replace('T', ' ') || filters.from}`);
    if (filters.to) conditions.push(`结束：${savedTimeInputValue(filters.to).replace('T', ' ') || filters.to}`);
    elements.errorGroupFilterSummary.textContent = `当前分组条件：${conditions.join(' · ') || '不限服务、错误级别和时间'}；同时应用上方日志搜索条件。`;
    elements.errorGroupFilterSummary.classList.toggle('active', conditions.length > 0);
  }

  function applyErrorGroupFilters(event) {
    event?.preventDefault();
    const from = localTimeToUtc(elements.errorGroupFrom.value);
    const to = localTimeToUtc(elements.errorGroupTo.value, true);
    elements.errorGroupTo.setCustomValidity(from && to && new Date(from) > new Date(to) ? '结束时间不能早于开始时间' : '');
    if (!elements.errorGroupForm.reportValidity()) return;
    state.errorGroupFilters = {
      service: elements.errorGroupService.value.trim(),
      level: elements.errorGroupLevel.value,
      from,
      to,
    };
    const params = new URLSearchParams(window.location.search);
    for (const [key, value] of Object.entries(state.errorGroupFilters)) {
      params.delete(`group_${key}`);
      if (value) params.set(`group_${key}`, value);
    }
    const query = params.toString();
    window.history.replaceState(null, '', `/${query ? `?${query}` : ''}`);
    invalidateErrorGroupContextReturn();
    state.errorGroupContextVersion += 1;
    elements.errorGroupContext.hidden = true;
    elements.errorGroupList.hidden = false;
    elements.errorMessageRankingList.hidden = false;
    state.expandedErrorGroups.clear();
    state.expandedErrorMessageRankings.clear();
    loadErrorGroups();
  }

  function resetErrorGroupFilters() {
    elements.errorGroupService.value = '';
    elements.errorGroupLevel.value = '';
    elements.errorGroupFrom.value = '';
    elements.errorGroupTo.value = '';
    applyErrorGroupFilters();
  }

  async function exportErrorGroups(format) {
    if (state.errorGroupLoading || !state.errorGroupLoaded || state.errorGroupExporting) return;
    const version = state.errorGroupVersion;
    const totalGroups = state.errorGroupTotalGroups;
    const totalEntries = state.errorGroupTotalEntries;
    const params = new URLSearchParams(state.errorGroupParams);
    params.set('format', format);
    state.errorGroupExporting = true;
    updateErrorGroupExportButtons();
    elements.errorGroupStatus.classList.remove('error');
    elements.errorGroupStatus.textContent = `正在生成 ${format.toUpperCase()} 错误分组报告…`;
    try {
      const response = await fetch(`/api/error-groups/report?${params}`, { headers: { Accept: format === 'html' ? 'text/html' : 'application/json' } });
      if (!response.ok) throw new Error((await response.text()) || `请求失败（${response.status}）`);
      const url = URL.createObjectURL(await response.blob());
      const link = document.createElement('a');
      link.href = url;
      link.download = `logloom-error-groups.${format}`;
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 0);
      if (version === state.errorGroupVersion) {
        elements.errorGroupStatus.textContent = `已下载 ${format.toUpperCase()} 报告 · 命中 ${formatCount(totalGroups)} 组、${formatCount(totalEntries)} 条错误日志`;
      }
    } catch (error) {
      if (version === state.errorGroupVersion) {
        elements.errorGroupStatus.classList.add('error');
        elements.errorGroupStatus.textContent = `报告下载失败：${error.message}`;
      }
    } finally {
      state.errorGroupExporting = false;
      updateErrorGroupExportButtons();
    }
  }

  function renderErrorGroups() {
    elements.clearErrorGroupFilter.hidden = !state.errorGroup;
    elements.errorGroupList.innerHTML = state.errorGroups.length
      ? state.errorGroups.map((item, groupIndex) => {
        const level = String(item.level || 'ERROR');
        const message = String(item.message || item.normalized_message || '空消息');
        const normalizedMessage = String(item.normalized_message || '');
        const groupKey = JSON.stringify([level, normalizedMessage]);
        const expanded = state.expandedErrorGroups.has(groupKey);
        const active = state.errorGroup?.level === level && state.errorGroup?.message === normalizedMessage;
        const entries = asArray(item.entries);
        const locations = [['first', '首次出现'], ['last', '最近出现']].map(([prefix, label]) => {
          const location = `${item[`${prefix}_source`] || '日志'} · 第 ${item[`${prefix}_line_number`] ?? '未知'} 行`;
          return `<div class="error-group-location error-group-${prefix}-location"><span>${label}</span><strong title="${escapeHtml(location)}">${escapeHtml(location)}</strong><time>${escapeHtml(formatTimestamp(item[`${prefix}_timestamp`]) || '时间未知')}</time></div>`;
        }).join('');
        const entryList = entries.length
          ? entries.map((entry, entryIndex) => {
            const raw = entry.raw || entry.message || '';
            return `<article class="error-group-entry">
              <div class="error-group-entry-meta"><span>${escapeHtml(entry.source || '日志')}</span><span>第 ${escapeHtml(entry.line_number ?? '未知')} 行</span><span>${escapeHtml(formatTimestamp(entry.timestamp))}</span></div>
              <code>${escapeHtml(raw) || '&#8203;'}</code>
              <button class="quiet-action" type="button" data-error-group-context="${groupIndex}" data-error-group-entry="${entryIndex}">查看前后原文</button>
            </article>`;
          }).join('')
          : '<span class="exception-summary-empty">该分组没有可展示的原始记录</span>';
        return `<article class="error-group-card${active ? ' selected' : ''}">
          <div class="error-group-card-heading">
            <button class="error-group-toggle" type="button" data-error-group-toggle="${escapeHtml(groupKey)}" aria-expanded="${expanded}">
              <span class="exception-summary-type">${escapeHtml(level)}</span><span class="error-group-message">${escapeHtml(message)}</span><span class="exception-summary-count">${formatCount(item.count)} 次</span><span class="error-group-chevron" aria-hidden="true">⌄</span>
            </button>
            <button class="quiet-action error-group-filter${active ? ' selected' : ''}" type="button" data-error-group-filter="${groupIndex}" data-error-group-level="${escapeHtml(level)}" data-error-group-message="${escapeHtml(normalizedMessage)}" aria-pressed="${active}">${active ? '清除组筛选' : '筛选此组'}</button>
          </div>
          ${locations}
          ${expanded ? `<div class="error-group-entries">${entryList}</div>` : ''}
        </article>`;
      }).join('')
      : '<span class="exception-summary-empty">没有匹配当前条件的错误日志。请调整服务、级别或时间范围，或重置分组条件；同时检查上方日志搜索条件。</span>';
  }

  function renderErrorMessageRankings() {
    elements.errorMessageRankingList.innerHTML = state.errorMessageRankings.length
      ? state.errorMessageRankings.map((item, rankingIndex) => {
        const message = String(item.message || '空消息');
        const expanded = state.expandedErrorMessageRankings.has(message);
        const entries = asArray(item.entries);
        const firstTimestamp = formatTimestamp(item.first_timestamp) || '未解析';
        const lastTimestamp = formatTimestamp(item.last_timestamp) || '未解析';
        const entryList = entries.length
          ? entries.map((entry, entryIndex) => {
            const raw = entry.raw || entry.message || '';
            return `<article class="error-group-entry">
              <div class="error-group-entry-meta"><span>${escapeHtml(entry.level || 'ERROR')}</span><span>${escapeHtml(entry.source || '日志')}</span><span>第 ${escapeHtml(entry.line_number ?? '未知')} 行</span><span>${escapeHtml(formatTimestamp(entry.timestamp) || '未解析')}</span></div>
              <code>${escapeHtml(raw) || '&#8203;'}</code>
              <button class="quiet-action" type="button" data-error-message-ranking-context="${rankingIndex}" data-error-message-ranking-entry="${entryIndex}">查看前后原文</button>
            </article>`;
          }).join('')
          : '<span class="exception-summary-empty">该消息没有可展示的原始记录</span>';
        return `<article class="error-message-ranking-card">
          <button class="error-message-ranking-toggle" type="button" data-error-message-ranking-toggle="${escapeHtml(message)}" aria-expanded="${expanded}">
            <span class="error-message-ranking-position">第 ${rankingIndex + 1} 名</span><span class="error-message-ranking-message">${escapeHtml(message)}</span><span class="exception-summary-count">${formatCount(item.count)} 次</span><span class="error-group-chevron" aria-hidden="true">⌄</span>
          </button>
          <div class="error-message-ranking-time-range"><span>首次出现：${escapeHtml(firstTimestamp)}</span><span>最近出现：${escapeHtml(lastTimestamp)}</span></div>
          ${expanded ? `<div class="error-group-entries">${entryList}</div>` : ''}
        </article>`;
      }).join('')
      : '<span class="exception-summary-empty">没有匹配当前条件的完整错误消息。</span>';
  }

  async function loadErrorMessageRankings(searchParams) {
    const version = ++state.errorMessageRankingVersion;
    const params = errorGroupQueryParams(searchParams);
    elements.errorMessageRankingList.setAttribute('aria-busy', 'true');
    elements.errorMessageRankingStatus.classList.remove('error');
    elements.errorMessageRankingStatus.textContent = '正在汇总完整错误消息…';
    try {
      const response = await api(`/api/error-message-rankings?${params}`);
      if (version !== state.errorMessageRankingVersion) return;
      state.errorMessageRankings = asArray(response.rankings);
      state.errorMessageRankingTotalEntries = number(response.total_entries);
      elements.errorMessageRankingStatus.textContent = `命中 ${formatCount(state.errorMessageRankings.length)} 条完整消息、${formatCount(state.errorMessageRankingTotalEntries)} 条错误日志`;
      renderErrorMessageRankings();
    } catch (error) {
      if (version !== state.errorMessageRankingVersion) return;
      state.errorMessageRankings = [];
      state.errorMessageRankingTotalEntries = 0;
      elements.errorMessageRankingStatus.classList.add('error');
      elements.errorMessageRankingStatus.textContent = `完整错误消息排行加载失败：${error.message}`;
      elements.errorMessageRankingList.innerHTML = `<span class="exception-summary-empty">完整错误消息排行暂不可用：${escapeHtml(error.message)}</span>`;
    } finally {
      if (version === state.errorMessageRankingVersion) elements.errorMessageRankingList.setAttribute('aria-busy', 'false');
    }
  }

  async function loadErrorGroups(searchParams) {
    const version = ++state.errorGroupVersion;
    const params = errorGroupQueryParams(searchParams);
    loadErrorMessageRankings(searchParams);
    state.errorGroupLoading = true;
    elements.errorGroupList.setAttribute('aria-busy', 'true');
    elements.errorGroupStatus.classList.remove('error');
    elements.errorGroupStatus.textContent = '正在汇总错误日志…';
    renderErrorGroupFilterSummary();
    updateErrorGroupExportButtons();
    try {
      const response = await api(`/api/error-groups?${params}`);
      if (version !== state.errorGroupVersion) return;
      state.errorGroups = asArray(response.groups);
      state.errorGroupParams = params.toString();
      state.errorGroupTotalGroups = number(response.total_groups ?? response.total ?? state.errorGroups.length);
      state.errorGroupTotalEntries = number(response.total_entries ?? state.errorGroups.reduce((total, group) => total + number(group.count), 0));
      state.errorGroupLoaded = true;
      elements.errorGroupStatus.textContent = `命中 ${formatCount(state.errorGroupTotalGroups)} 组、${formatCount(state.errorGroupTotalEntries)} 条错误日志`;
      renderErrorGroups();
    } catch (error) {
      if (version !== state.errorGroupVersion) return;
      state.errorGroups = [];
      state.errorGroupLoaded = false;
      elements.clearErrorGroupFilter.hidden = !state.errorGroup;
      elements.errorGroupStatus.classList.add('error');
      elements.errorGroupStatus.textContent = `错误日志分组加载失败：${error.message}`;
      elements.errorGroupList.innerHTML = `<span class="exception-summary-empty">错误日志分组暂不可用：${escapeHtml(error.message)}</span>`;
    } finally {
      if (version === state.errorGroupVersion) {
        state.errorGroupLoading = false;
        elements.errorGroupList.setAttribute('aria-busy', 'false');
        updateErrorGroupExportButtons();
      }
    }
  }

  function errorWindowKindLabel(kind) {
    return ({
      added: '新增',
      removed: '消失',
      increased: '增多',
      decreased: '减少',
      unchanged: '未变化',
    })[kind] || '变化';
  }

  function renderErrorWindowEntries(group, side) {
    const entries = asArray(group?.entries);
    if (!entries.length) return '<span class="error-window-empty-entries">该侧没有可展示的原始日志</span>';
    return entries.map((entry) => {
      const raw = entry.raw || entry.message || '';
      const location = `${entry.source || '日志'} · 第 ${entry.line_number ?? '未知'} 行`;
      const timestamp = formatTimestamp(entry.timestamp);
      return `<article class="error-window-entry" data-error-window-entry-side="${side}">
        <div class="error-window-entry-location">${escapeHtml(location)}${timestamp ? ` · ${escapeHtml(timestamp)}` : ''}</div>
        <code class="error-window-entry-raw">${escapeHtml(raw) || '&#8203;'}</code>
      </article>`;
    }).join('');
  }

  function renderErrorWindowComparison(response) {
    state.errorWindowCompareReport = response;
    const rows = asArray(response.rows);
    state.errorWindowCompareRows = rows;
    state.errorWindowCompareCounts = response.counts || {};
    const counts = state.errorWindowCompareCounts;
    const summary = [
      ['新增', counts.added],
      ['消失', counts.removed],
      ['增多', counts.increased],
      ['减少', counts.decreased],
      ['未变化', counts.unchanged],
    ].map(([label, count]) => `<span class="error-window-count"><strong>${escapeHtml(formatCount(count))}</strong>${label}</span>`).join('');
    const rowList = rows.length
      ? rows.map((row, index) => {
        const expanded = state.expandedErrorWindowRows.has(index);
        const level = String(row.level || row.left?.level || row.right?.level || 'ERROR');
        const fingerprint = String(row.left?.message || row.right?.message || row.left?.normalized_message || row.right?.normalized_message || row.normalized_key || '空消息');
        const identity = String(row.normalized_key || fingerprint);
        return `<article class="error-window-row" data-error-window-row="${index}">
          <button class="error-window-row-toggle" type="button" data-error-window-toggle="${index}" aria-expanded="${expanded}">
            <span class="exception-summary-type">${escapeHtml(level)}</span>
            <span class="error-window-kind kind-${escapeHtml(row.kind || 'unchanged')}">${escapeHtml(errorWindowKindLabel(row.kind))}</span>
            <span class="error-window-fingerprint" title="${escapeHtml(identity)}">${escapeHtml(fingerprint)}</span>
            <span class="error-window-side-counts">左 ${formatCount(row.left_count)} 次 · 右 ${formatCount(row.right_count)} 次</span>
            <span class="error-group-chevron" aria-hidden="true">⌄</span>
          </button>
          ${expanded ? `<div class="error-window-sides">
            <section class="error-window-side" data-error-window-side="left"><h4>左侧 · ${formatCount(row.left_count)} 次</h4>${renderErrorWindowEntries(row.left, 'left')}</section>
            <section class="error-window-side" data-error-window-side="right"><h4>右侧 · ${formatCount(row.right_count)} 次</h4>${renderErrorWindowEntries(row.right, 'right')}</section>
          </div>` : ''}
        </article>`;
      }).join('')
      : '<span class="exception-summary-empty">两个时间段中未发现可比较的错误分组。</span>';
    const leftTotal = number(response.left_total_errors);
    const rightTotal = number(response.right_total_errors);
    const emptyMessage = leftTotal === 0 && rightTotal === 0
      ? '两个时间段内都没有可比较的错误日志。'
      : [
        leftTotal === 0 ? '左侧时间段未发现有效时间戳的错误日志。' : '',
        rightTotal === 0 ? '右侧时间段未发现有效时间戳的错误日志。' : '',
      ].filter(Boolean).join(' ');
    const sourceLabel = response.source || elements.source.value;
    const sourceMessage = sourceLabel ? `来源：${sourceLabel}。` : '来源：全部日志。';
    elements.errorWindowCompareStatus.classList.remove('error');
    elements.errorWindowCompareStatus.textContent = [
      `左侧 ${formatCount(leftTotal)} 条错误日志，右侧 ${formatCount(rightTotal)} 条错误日志。`,
      emptyMessage,
      sourceMessage,
    ].filter(Boolean).join(' ');
    elements.errorWindowCompareResults.innerHTML = `<div class="error-window-counts" aria-label="错误指纹变化统计">${summary}</div><div class="error-window-rows">${rowList}</div>`;
  }

  async function compareErrorWindows(event) {
    event.preventDefault();
    const beforeFrom = localTimeToUtc(elements.errorWindowBeforeFrom.value);
    const beforeTo = localTimeToUtc(elements.errorWindowBeforeTo.value, true);
    const afterFrom = localTimeToUtc(elements.errorWindowAfterFrom.value);
    const afterTo = localTimeToUtc(elements.errorWindowAfterTo.value, true);
    const ranges = [
      ['左侧', elements.errorWindowBeforeFrom.value, elements.errorWindowBeforeTo.value, beforeFrom, beforeTo],
      ['右侧', elements.errorWindowAfterFrom.value, elements.errorWindowAfterTo.value, afterFrom, afterTo],
    ];
    const invalidRange = ranges.find(([, fromValue, toValue, from, to]) => !fromValue || !toValue || !from || !to || new Date(from) > new Date(to));
    const version = ++state.errorWindowCompareVersion;
    if (invalidRange) {
      elements.compareErrorWindowsButton.disabled = false;
      elements.errorWindowCompareStatus.classList.add('error');
      elements.errorWindowCompareStatus.textContent = `${invalidRange[0]}时间段的开始时间必须早于或等于结束时间。`;
      elements.errorWindowCompareResults.replaceChildren();
      state.errorWindowCompareRows = [];
      state.errorWindowCompareCounts = null;
      state.errorWindowCompareReport = null;
      return;
    }
    const params = new URLSearchParams({
      before_from: beforeFrom,
      before_to: beforeTo,
      after_from: afterFrom,
      after_to: afterTo,
    });
    if (elements.source.value) params.set('source', elements.source.value);
    elements.compareErrorWindowsButton.disabled = true;
    elements.errorWindowCompareStatus.classList.remove('error');
    elements.errorWindowCompareStatus.textContent = '正在比较两个时间段…';
    elements.errorWindowCompareResults.innerHTML = '<div class="loading-state"><span class="spinner"></span><span>正在汇总错误指纹…</span></div>';
    try {
      const response = await api(`/api/error-window-compare?${params}`);
      if (version !== state.errorWindowCompareVersion) return;
      state.expandedErrorWindowRows.clear();
      renderErrorWindowComparison(response);
    } catch (error) {
      if (version !== state.errorWindowCompareVersion) return;
      state.errorWindowCompareRows = [];
      state.errorWindowCompareCounts = null;
      state.errorWindowCompareReport = null;
      elements.errorWindowCompareStatus.classList.add('error');
      elements.errorWindowCompareStatus.textContent = `错误日志比较暂不可用：${error.message}`;
      elements.errorWindowCompareResults.replaceChildren();
    } finally {
      if (version === state.errorWindowCompareVersion) elements.compareErrorWindowsButton.disabled = false;
    }
  }

  function renderErrorGroupContext(entry, context, errorMessage = '') {
    const returnLabel = state.errorGroupContextReturn?.origin === 'rankings' ? '错误消息排行' : '错误分组';
    elements.errorGroupContext.innerHTML = `<div class="error-group-context-heading">
      <button class="button button-secondary" type="button" data-error-group-context-back>← 返回${returnLabel}</button>
      <div><strong>${escapeHtml(entry.level || 'ERROR')} · 原始日志上下文</strong><span>${escapeHtml(entry.source || '日志')} · 第 ${escapeHtml(entry.line_number ?? '未知')} 行 · ${escapeHtml(formatTimestamp(entry.timestamp))}</span></div>
    </div>
    ${errorMessage ? `<div class="error-group-context-error">上下文载入失败：${escapeHtml(errorMessage)}</div>` : ''}
    <div class="error-group-context-lines">${renderContext(context, entry)}</div>`;
  }

  function errorGroupContextFilters() {
    return {
      query: elements.query.value,
      level: elements.level.value,
      from: elements.from.value,
      to: elements.to.value,
      field: elements.field.value,
      value: elements.value.value,
      source: elements.source.value,
      exceptionSummary: state.exceptionSummary,
      errorGroup: state.errorGroup ? { ...state.errorGroup } : null,
      errorGroupFilters: { ...state.errorGroupFilters },
      timelineSelection: state.timelineSelection ? { ...state.timelineSelection } : null,
      untimestampedOnly: state.untimestampedOnly,
    };
  }

  function invalidateErrorGroupContextReturn() {
    state.errorGroupContextReturn = null;
  }

  async function openErrorGroupContext(entry, origin, targetKey) {
    state.errorGroupContextReturn = {
      origin,
      targetKey,
      filters: errorGroupContextFilters(),
      expandedGroups: [...state.expandedErrorGroups],
      expandedRankings: [...state.expandedErrorMessageRankings],
      scrollY: window.scrollY,
    };
    const version = ++state.errorGroupContextVersion;
    elements.errorGroupList.hidden = true;
    elements.errorMessageRankingList.hidden = true;
    elements.errorGroupContext.hidden = false;
    const returnLabel = origin === 'rankings' ? '错误消息排行' : '错误分组';
    elements.errorGroupContext.innerHTML = `<div class="error-group-context-heading">
      <button class="button button-secondary" type="button" data-error-group-context-back>← 返回${returnLabel}</button>
      <div><strong>${escapeHtml(entry.level || 'ERROR')} · 原始日志上下文</strong><span>${escapeHtml(entry.source || '日志')} · 第 ${escapeHtml(entry.line_number ?? '未知')} 行 · ${escapeHtml(formatTimestamp(entry.timestamp))}</span></div>
    </div><div class="loading-state"><span class="spinner"></span><span>正在载入前后原文…</span></div>`;
    try {
      const params = new URLSearchParams({ id: String(entry.id), before: '5', after: '5' });
      const response = await api(`/api/context?${params}`);
      if (version !== state.errorGroupContextVersion || elements.errorGroupContext.hidden) return;
      renderErrorGroupContext(entry, response.results);
    } catch (error) {
      if (version !== state.errorGroupContextVersion || elements.errorGroupContext.hidden) return;
      renderErrorGroupContext(entry, [], error.message);
    }
  }

  function closeErrorGroupContext() {
    const returnState = state.errorGroupContextReturn;
    state.errorGroupContextReturn = null;
    state.errorGroupContextVersion += 1;
    elements.errorGroupContext.hidden = true;
    elements.errorGroupList.hidden = false;
    elements.errorMessageRankingList.hidden = false;
    const targetSelector = returnState?.origin === 'rankings' ? '[data-error-message-ranking-toggle]' : '[data-error-group-toggle]';
    const targetList = returnState?.origin === 'rankings' ? elements.errorMessageRankingList : elements.errorGroupList;
    const targetExists = !returnState?.targetKey || [...targetList.querySelectorAll(targetSelector)]
      .some((button) => button.dataset.errorGroupToggle === returnState.targetKey || button.dataset.errorMessageRankingToggle === returnState.targetKey);
    const filtersUnchanged = returnState && JSON.stringify(returnState.filters) === JSON.stringify(errorGroupContextFilters());
    if (returnState && filtersUnchanged && targetExists) {
      state.expandedErrorGroups = new Set(returnState.expandedGroups);
      state.expandedErrorMessageRankings = new Set(returnState.expandedRankings);
      renderErrorGroups();
      renderErrorMessageRankings();
      renderExceptionSummaries();
      window.scrollTo(0, returnState.scrollY);
    } else {
      targetList.scrollIntoView({ block: 'start' });
    }
  }

  function setErrorGroup(group, { runSearch = true } = {}) {
    invalidateErrorGroupContextReturn();
    state.errorGroup = group;
    state.exceptionSummary = '';
    renderErrorGroups();
    renderExceptionSummaries();
    const params = new URLSearchParams(window.location.search);
    params.delete('summary');
    if (group) {
      params.set('error_level', group.level);
      params.set('error_message', group.message);
    } else {
      params.delete('error_level');
      params.delete('error_message');
    }
    const query = params.toString();
    window.history.replaceState(null, '', `/${query ? `?${query}` : ''}`);
    if (runSearch) search();
  }

  function setExceptionSummary(summary, { runSearch = true } = {}) {
    invalidateErrorGroupContextReturn();
    state.exceptionSummary = summary;
    state.errorGroup = null;
    renderErrorGroups();
    renderExceptionSummaries();
    const params = new URLSearchParams(window.location.search);
    params.delete('error_level');
    params.delete('error_message');
    if (summary) params.set('summary', summary);
    else params.delete('summary');
    const query = params.toString();
    window.history.replaceState(null, '', `/${query ? `?${query}` : ''}`);
    if (runSearch) search();
  }

  function eventLines(event) {
    const lines = asArray(event.lines);
    if (lines.length) return lines;
    return String(event.raw || '').split(/\r?\n/).map((raw, index) => ({
      line_number: number(event.start_line) + index,
      raw,
    }));
  }

  function renderEventStack(event) {
    return eventLines(event).map((line, index) => {
      const lineNumber = line.line_number ?? (number(event.start_line) + index);
      const raw = line.raw ?? line.text ?? '';
      return `<div class="event-stack-line"><span class="context-number">${escapeHtml(lineNumber)}</span><code class="event-stack-raw">${escapeHtml(raw) || '&#8203;'}</code></div>`;
    }).join('');
  }

  function renderEventNeighbors(event) {
    return `<div class="event-neighbors">
      <section class="event-neighbor"><strong>事件之前的原始日志</strong><div class="event-context-before"><div class="loading-state"><span class="spinner"></span><span>正在载入…</span></div></div></section>
      <section class="event-neighbor"><strong>事件之后的原始日志</strong><div class="event-context-after"><div class="loading-state"><span class="spinner"></span><span>正在载入…</span></div></div></section>
    </div>`;
  }

  function clearTimelineSelection({ clearRange = false, restoreRange = false } = {}) {
    if (!state.timelineSelection && !clearRange) return;
    invalidateErrorGroupContextReturn();
    state.timelineSelection = null;
    if (restoreRange && state.timelineRangeSnapshot) {
      elements.from.value = state.timelineRangeSnapshot.from;
      elements.to.value = state.timelineRangeSnapshot.to;
      if (state.timelineRangeSnapshot.level !== undefined) elements.level.value = state.timelineRangeSnapshot.level;
    } else if (clearRange) {
      elements.from.value = '';
      elements.to.value = '';
    }
    state.timelineRangeSnapshot = null;
    renderTimeline();
  }

  function renderTimelineStatus() {
    if (state.timelineSelection) {
      elements.timelineStatus.textContent = state.timelineSelection.status;
      return;
    }
    elements.timelineStatus.textContent = state.timelineBuckets.length
      ? state.untimestampedOnly
        ? '当前正在查看未识别时间戳日志；点击柱状区间可切换到对应的有时间戳日志。'
        : '点击任一有日志的柱状区间，可在保留其他筛选的同时查看该时段日志并跳转到异常上下文。'
      : state.timelineUntimestampedCount
        ? `当前筛选下没有可绘制的时间戳，另有 ${formatCount(state.timelineUntimestampedCount)} 条未识别时间戳日志。`
        : '当前筛选下没有可用于时间轴的时间戳。';
  }

  function renderTimeline() {
    const buckets = state.timelineBuckets;
    renderTimelineControls();
    renderTimelineStatus();
    elements.timelineReset.hidden = !state.timelineSelection;
    const granularity = state.timelineActualGranularity === 'hour' ? '小时' : state.timelineActualGranularity === 'minute' ? '分钟' : '待统计';
    const automatic = elements.timelineGranularity.value === 'auto' ? '（自动）' : '';
    const errors = buckets.reduce((total, bucket) => total + number(bucket.errors), 0);
    const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    elements.timelineSummary.textContent = `实际粒度：${granularity}${automatic} · 有时间戳 ${formatCount(state.timelineTimestampedCount)} 条 · 异常 ${formatCount(errors)} 条 · 未识别 ${formatCount(state.timelineUntimestampedCount)} 条（无时间戳 ${formatCount(state.timelineMissingTimestampCount)} 条，解析失败 ${formatCount(state.timelineInvalidTimestampCount)} 条） · 本地时区：${timeZone}；时间桶含起点、不含终点`;
    if (!buckets.length) {
      elements.timelineChart.innerHTML = '<div class="timeline-empty">没有可识别的时间戳</div>';
      elements.timelineStart.textContent = '';
      elements.timelineEnd.textContent = '';
      return;
    }
    const maxCount = Math.max(1, ...buckets.map((bucket) => number(bucket.count)));
    elements.timelineStart.textContent = displayTimelineTime(buckets[0].start);
    elements.timelineEnd.textContent = displayTimelineTime(buckets[buckets.length - 1].end);
    elements.timelineChart.innerHTML = buckets.map((bucket) => {
      const count = number(bucket.count);
      const errors = number(bucket.errors);
      const height = count ? Math.max(3, count / maxCount * 100) : 0;
      const errorHeight = count ? errors / count * 100 : 0;
      const selected = Boolean(state.timelineSelection)
        && number(state.timelineSelection.to) >= number(bucket.start)
        && number(state.timelineSelection.from) < number(bucket.end);
      const label = `${timelineInterval(bucket.start, bucket.end)}：${formatCount(count)} 条日志，异常 ${formatCount(errors)} 条`;
      return `<button class="timeline-bucket${selected ? ' selected' : ''}${errors ? ' has-errors' : ''}" type="button" data-index="${number(bucket.index)}" aria-pressed="${selected}" aria-label="${escapeHtml(label)}" title="${escapeHtml(label)}"${count ? '' : ' disabled'}>
        <span class="timeline-bar-track"><span class="timeline-bar" style="height:${height}%"><span class="timeline-errors" style="height:${errorHeight}%"></span></span></span>
        <span class="timeline-bucket-label">总 ${formatCount(count)}</span>
        <span class="timeline-bucket-errors">异常 ${formatCount(errors)}</span>
      </button>`;
    }).join('');
  }

  function insightsParams() {
    const params = new URLSearchParams({ buckets: '12' });
    const source = elements.source.value;
    const from = state.timelineSelection
      ? String(state.timelineSelection.from)
      : localTimeToUtc(elements.from.value);
    const to = state.timelineSelection
      ? String(state.timelineSelection.to)
      : localTimeToUtc(elements.to.value, true);
    if (source) params.set('source', source);
    if (from) params.set('from', from);
    if (to) params.set('to', to);
    return params;
  }

  function updateLevelOptions(levels) {
    const selected = elements.level.value;
    const counts = new Map(asArray(levels).map((item) => [String(item.level), number(item.count)]));
    const known = new Set([...elements.level.options].map((option) => option.value).filter(Boolean));
    for (const item of asArray(levels)) {
      const level = String(item.level || '').toUpperCase();
      if (!level) continue;
      if (!known.has(level)) {
        elements.level.add(new Option(level, level));
        known.add(level);
      }
    }
    for (const option of [...elements.level.options]) {
      if (!option.value || !counts.has(option.value)) continue;
      option.textContent = `${option.value} (${formatCount(counts.get(option.value))})`;
    }
    if ([...elements.level.options].some((option) => option.value === selected)) elements.level.value = selected;
  }

  function renderLevelInsights(insights) {
    const levels = asArray(insights.levels);
    const peaks = asArray(insights.peaks);
    state.levelInsights = insights;
    updateLevelOptions(levels);
    elements.insightsSummary.textContent = `${formatCount(insights.total)} 条日志 · ${elements.source.value || '全部来源'} · 统计不受关键词、级别和字段筛选影响`;
    elements.levelCounts.innerHTML = levels.length
      ? levels.map((item) => {
        const level = String(item.level || 'UNKNOWN').toUpperCase();
        const selected = elements.level.value.toUpperCase() === level;
        return `<button class="level-count-card ${levelClass(level)}${selected ? ' selected' : ''}" type="button" data-insight-level="${escapeHtml(level)}" data-first-id="${number(item.first_id)}" aria-pressed="${selected}" title="筛选 ${escapeHtml(level)} 并跳转到首条日志">
          <span class="level-count-name">${escapeHtml(level)}</span><strong>${formatCount(item.count)}</strong><span class="level-count-caption">条日志 · 查看首条</span>
        </button>`;
      }).join('')
      : '<div class="insights-empty">当前范围内没有可识别级别的日志</div>';
    elements.levelPeaks.innerHTML = peaks.length
      ? peaks.slice(0, 6).map((peak, index) => {
        const dominant = String(peak.peak_level || 'UNKNOWN').toUpperCase();
        const distribution = Object.entries(peak.levels || {}).sort((left, right) => number(right[1]) - number(left[1]))
          .slice(0, 4).map(([level, count]) => `${escapeHtml(level)} ${formatCount(count)}`).join(' · ');
        const label = timelineInterval(peak.start, peak.end, peak.end_inclusive !== false);
        return `<button class="level-peak-card" type="button" data-insight-peak="${index}" aria-label="保留现有筛选，查看 ${escapeHtml(label)} 的峰值日志并展开上下文" title="${escapeHtml(label)}">
          <span class="peak-rank">峰值 ${index + 1}</span><span class="peak-interval">${escapeHtml(label)}</span>
          <span class="peak-volume"><strong>${formatCount(peak.count)}</strong> 条</span><span class="peak-level ${levelClass(dominant)}">${escapeHtml(dominant)}</span>
          <span class="peak-breakdown">${distribution || '没有已识别的级别'}</span><span class="peak-open">查看峰值上下文 ↗</span>
        </button>`;
      }).join('')
      : '<div class="insights-empty">当前范围内没有可分析的时间戳</div>';
  }

  async function loadLevelInsights() {
    const version = ++state.insightsVersion;
    try {
      const response = await api(`/api/level-insights?${insightsParams()}`);
      if (version !== state.insightsVersion) return;
      renderLevelInsights(response);
      elements.insightsLive.hidden = !state.tailing;
    } catch (error) {
      if (version !== state.insightsVersion) return;
      elements.levelCounts.innerHTML = '<div class="insights-empty">级别统计暂不可用</div>';
      elements.levelPeaks.innerHTML = `<div class="insights-empty">峰值分析暂不可用：${escapeHtml(error.message)}</div>`;
    }
  }

  function renderFieldStatsLoading(field) {
    state.fieldStats = null;
    elements.fieldStatsSummary.textContent = `${field} · 按当前来源和时间范围统计`;
    elements.fieldStatsStatus.textContent = '正在统计字段值…';
    elements.fieldStatsValues.innerHTML = '';
    setFieldStatsExportEnabled(false);
  }

  function setFieldStatsExportEnabled(enabled) {
    elements.fieldStatsExportJson.disabled = !enabled;
    elements.fieldStatsExportCsv.disabled = !enabled;
  }

  function formatFieldStatsPercentage(value, count, total) {
    const percentage = Number.isFinite(Number(value))
      ? Number(value)
      : (total ? number(count) * 100 / total : 0);
    return `${percentage.toLocaleString('zh-CN', { maximumFractionDigits: 2 })}%`;
  }

  function renderFieldStatsEntries(entries) {
    return asArray(entries).map((entry) => {
      const source = entry.source || '未知来源';
      const line = entry.line_number ?? '未知';
      const timestamp = formatTimestamp(entry.timestamp) || '时间未知';
      return `<article class="field-stat-entry">
        <div class="field-stat-entry-meta"><span>${escapeHtml(source)}</span><span>第 ${escapeHtml(line)} 行</span><time>${escapeHtml(timestamp)}</time></div>
        <pre>${escapeHtml(entry.raw || entry.message || '')}</pre>
      </article>`;
    }).join('');
  }

  function renderFieldStats(report, requestedField) {
    const values = asArray(report.values ?? report.groups);
    const recognized = typeof report.recognized === 'boolean'
      ? report.recognized
      : (typeof report.recognized_field === 'boolean' ? report.recognized_field : values.length > 0);
    const totalEntries = number(report.total_entries ?? values.reduce((total, item) => total + number(item.count), 0));
    state.fieldStats = report;
    elements.fieldStatsSummary.textContent = `${formatCount(totalEntries)} 条日志 · ${formatCount(values.length)} 个不同值 · 当前来源和时间范围`;

    if (!recognized) {
      elements.fieldStatsStatus.textContent = `未识别到字段“${requestedField}”。请检查字段名；支持 JSON 与 key=value 日志中的结构化字段。`;
      elements.fieldStatsValues.innerHTML = '';
      setFieldStatsExportEnabled(false);
      return;
    }
    if (!values.length) {
      elements.fieldStatsStatus.textContent = `字段“${requestedField}”已识别，但当前来源和时间范围内没有匹配日志。`;
      elements.fieldStatsValues.innerHTML = '';
      setFieldStatsExportEnabled(false);
      return;
    }

    elements.fieldStatsStatus.textContent = '点击一个字段值，可将其应用到当前字段筛选。';
    setFieldStatsExportEnabled(true);
    elements.fieldStatsValues.innerHTML = values.map((item, index) => {
      const value = String(item.value ?? '');
      const count = number(item.count);
      const percentage = formatFieldStatsPercentage(item.percentage, count, totalEntries);
      const firstTimestamp = formatTimestamp(item.first_timestamp) || '时间未知';
      const lastTimestamp = formatTimestamp(item.last_timestamp) || '时间未知';
      const timeRange = item.first_timestamp || item.last_timestamp
        ? `${firstTimestamp} – ${lastTimestamp}`
        : '时间未知';
      const entries = asArray(item.entries);
      const groupId = `field-stat-entries-${index}`;
      return `<article class="field-stat-group">
        <button class="field-stat-value" type="button" data-field-stat-value="${escapeHtml(value)}" aria-label="筛选字段值 ${escapeHtml(value || '空值')}，${formatCount(count)} 条日志，占 ${percentage}，时间范围 ${escapeHtml(timeRange)}">
          <span class="field-stat-value-main"><span class="field-stat-value-text">${escapeHtml(value) || '(空值)'}</span><strong>${formatCount(count)} 条 · ${percentage}</strong></span>
          <span class="field-stat-value-range">${escapeHtml(timeRange)}</span>
        </button>
        <details class="field-stat-entry-details">
          <summary aria-controls="${groupId}">展开原始日志（${formatCount(entries.length)}）</summary>
          <div id="${groupId}" class="field-stat-entries">${renderFieldStatsEntries(entries)}</div>
        </details>
      </article>`;
    }).join('');
  }

  function exportFieldStats(format) {
    const report = state.fieldStats;
    const groups = asArray(report?.values ?? report?.groups);
    if (!groups.length) return;

    let content;
    let mimeType;
    let extension;
    if (format === 'json') {
      content = `${JSON.stringify(report, null, 2)}\n`;
      mimeType = 'application/json;charset=utf-8';
      extension = 'json';
    } else {
      const columns = [
        'field', 'value', 'count', 'percentage', 'first_timestamp', 'last_timestamp',
        'first_source', 'first_line_number', 'last_source', 'last_line_number',
      ];
      const quote = (value) => `"${String(value ?? '').replace(/"/g, '""')}"`;
      const rows = groups.map((group) => [
        report.field,
        group.value,
        group.count,
        group.percentage,
        group.first_timestamp,
        group.last_timestamp,
        group.first_source,
        group.first_line_number,
        group.last_source,
        group.last_line_number,
      ]);
      content = `\uFEFF${[columns, ...rows].map((row) => row.map(quote).join(',')).join('\r\n')}\r\n`;
      mimeType = 'text/csv;charset=utf-8';
      extension = 'csv';
    }

    const fieldName = String(report.field || 'field').replace(/[\\/:*?"<>|\u0000-\u001f]/g, '_').slice(0, 80) || 'field';
    const url = URL.createObjectURL(new Blob([content], { type: mimeType }));
    const link = document.createElement('a');
    link.href = url;
    link.download = `字段统计-${fieldName}.${extension}`;
    document.body.append(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function loadFieldStats(searchParams) {
    const version = ++state.fieldStatsVersion;
    const field = elements.field.value.trim();
    if (!field) {
      state.fieldStats = null;
      elements.fieldStatsSummary.textContent = '统计不受关键词、级别和字段值筛选影响';
      elements.fieldStatsStatus.textContent = '输入结构化字段名称以查看值分布（支持 JSON 与 key=value）。';
      elements.fieldStatsValues.innerHTML = '';
      setFieldStatsExportEnabled(false);
      return;
    }

    renderFieldStatsLoading(field);
    const params = new URLSearchParams();
    params.set('field', field);
    for (const key of ['from', 'to', 'source']) {
      const value = searchParams.get(key);
      if (value) params.set(key, value);
    }
    try {
      const response = await api(`/api/field-stats?${params}`);
      if (version !== state.fieldStatsVersion) return;
      renderFieldStats(response, field);
    } catch (error) {
      if (version !== state.fieldStatsVersion) return;
      state.fieldStats = null;
      elements.fieldStatsStatus.textContent = `字段统计暂不可用：${error.message}`;
      elements.fieldStatsValues.innerHTML = '';
      setFieldStatsExportEnabled(false);
    }
  }

  async function loadInsightEntry(id) {
    if (id === undefined || id === null) return null;
    const version = state.requestVersion;
    let entry = state.results.find((item) => number(item.id) === number(id));
    if (!entry) {
      try {
        const params = queryParams();
        params.set('ids', String(id));
        params.set('limit', '1');
        const response = await api(`/api/search?${params}`);
        if (version !== state.requestVersion) return null;
        entry = asArray(response.results)[0];
        if (entry && !state.results.some((item) => number(item.id) === number(entry.id))) {
          state.results.push(entry);
          state.results.sort((left, right) => number(left.id) - number(right.id));
          renderResults();
        }
      } catch (error) {
        showError(`无法定位统计对应的日志：${error.message}`);
      }
    }
    return entry || null;
  }

  async function locateInsightEntry(id) {
    const entry = await loadInsightEntry(id);
    if (!entry) return false;
    const cardElement = elements.list.querySelector(`.log-card[data-id="${number(entry.id)}"]`);
    if (cardElement && !state.expanded.has(number(entry.id))) toggleContext(entry, cardElement);
    elements.list.querySelector(`.log-card[data-id="${number(entry.id)}"]`)?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    return true;
  }

  async function selectLevelInsight(level, firstId) {
    invalidateErrorGroupContextReturn();
    elements.level.value = level;
    elements.query.value = '';
    elements.field.value = '';
    elements.value.value = '';
    state.untimestampedOnly = false;
    renderTimelineControls();
    state.expanded.clear();
    setView('logs');
    await search();
    await locateInsightEntry(firstId);
  }

  async function selectPeakInsight(peak) {
    if (!peak) return;
    invalidateErrorGroupContextReturn();
    const level = String(peak.peak_level || '').toUpperCase();
    const to = peak.end_inclusive === false && number(peak.end) > number(peak.start)
      ? previousFloat(number(peak.end))
      : number(peak.end);
    if (!state.timelineSelection) {
      state.timelineRangeSnapshot = { from: elements.from.value, to: elements.to.value, level: elements.level.value };
    } else if (state.timelineRangeSnapshot && state.timelineRangeSnapshot.level === undefined) {
      state.timelineRangeSnapshot.level = elements.level.value;
    }
    if (!elements.level.value && level !== 'UNKNOWN') elements.level.value = level;
    const filteredLevel = elements.level.value || '全部级别';
    elements.from.value = localDateTime(peak.start);
    elements.to.value = localDateTime(peak.end);
    state.untimestampedOnly = false;
    renderTimelineControls();
    state.timelineSelection = {
      from: number(peak.start),
      to,
      focusId: peak.level_first_ids?.[elements.level.value] ?? peak.first_id,
      status: `正在筛选 ${timelineInterval(peak.start, peak.end, peak.end_inclusive !== false)} 的峰值日志…`,
    };
    const selection = state.timelineSelection;
    renderTimeline();
    state.expanded.clear();
    setView('logs');
    await search();
    if (state.timelineSelection !== selection) return;
    if (!elements.error.hidden) return;
    if (!state.total) {
      selection.status = `已选择 ${timelineInterval(peak.start, peak.end, peak.end_inclusive !== false)}；此时间段内没有符合当前关键词、${filteredLevel} 和其他筛选条件的日志。`;
      renderTimelineStatus();
      return;
    }
    let located = await locateInsightEntry(selection.focusId);
    if (state.timelineSelection !== selection || !elements.error.hidden) return;
    if (!located) located = await locateInsightEntry(state.results[0]?.id);
    if (state.timelineSelection !== selection || !elements.error.hidden) return;
    if (!located) {
      showError('无法定位峰值对应的原始日志行。');
      return;
    }
    selection.status = `已完成筛选：${timelineInterval(peak.start, peak.end, peak.end_inclusive !== false)}，共 ${formatCount(state.total)} 条 ${filteredLevel} 日志，已保留关键词和其他筛选，已定位到原始日志行。`;
    renderTimelineStatus();
  }

  async function loadTimeline() {
    const version = ++state.timelineVersion;
    try {
      const response = await api(`/api/timeline?${timelineParams()}`);
      if (version !== state.timelineVersion) return;
      state.timelineBuckets = asArray(response.buckets);
      state.timelineActualGranularity = response.granularity;
      state.timelineTimestampedCount = number(response.timestamped_count);
      state.timelineUntimestampedCount = number(response.untimestamped_count);
      state.timelineMissingTimestampCount = number(response.missing_timestamp_count);
      state.timelineInvalidTimestampCount = number(response.invalid_timestamp_count);
      renderTimeline();
    } catch (error) {
      if (version !== state.timelineVersion) return;
      elements.timelineChart.innerHTML = '<div class="timeline-empty">时间轴暂不可用</div>';
      elements.timelineStatus.textContent = `读取时间分布失败：${error.message}`;
    }
  }

  async function selectTimelineBucket(bucket) {
    if (!bucket || !number(bucket.count)) return;
    invalidateErrorGroupContextReturn();
    const end = bucket.end > bucket.start ? previousFloat(bucket.end) : bucket.end;
    const focusId = bucket.first_error_id ?? bucket.first_id;
    if (!state.timelineSelection) {
      state.timelineRangeSnapshot = { from: elements.from.value, to: elements.to.value };
    }
    state.untimestampedOnly = false;
    renderTimelineControls();
    state.timelineSelection = {
      index: bucket.index, from: bucket.start, to: end, focusId,
      status: `正在筛选 ${timelineInterval(bucket.start, bucket.end)} 的日志…`,
    };
    const selection = state.timelineSelection;
    state.expanded.clear();
    elements.from.value = localDateTime(bucket.start);
    elements.to.value = localDateTime(bucket.end);
    renderTimeline();
    setView('logs');
    await search();
    if (state.timelineSelection !== selection || !elements.error.hidden) return;
    let entry = await loadInsightEntry(focusId);
    if (state.timelineSelection !== selection || !elements.error.hidden) return;
    if (!entry) entry = await loadInsightEntry(state.results[0]?.id);
    if (state.timelineSelection !== selection || !elements.error.hidden) return;
    const cardElement = entry && elements.list.querySelector(`.log-card[data-id="${number(entry.id)}"]`);
    const located = Boolean(cardElement);
    if (cardElement) {
      if (!state.expanded.has(number(entry.id))) toggleContext(entry, cardElement);
      elements.list.querySelector(`.log-card[data-id="${number(entry.id)}"]`)?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
    selection.status = `已选择 ${timelineInterval(bucket.start, bucket.end)}，共 ${formatCount(state.total)} 条匹配日志；已保留关键词、级别和其他筛选${located ? '，已展开原始日志上下文' : ''}。`;
    renderTimelineStatus();
  }

  function levelClass(level) {
    return String(level || 'log').toLowerCase().replace(/[^a-z0-9_-]/g, '');
  }

  function formatTimestamp(value) {
    if (!value) return '';
    return String(value).replace('T', ' ').replace(/\.\d+(?=Z?$)/, '');
  }

  function highlight(text, query) {
    const escaped = escapeHtml(text);
    if (!query) return escaped;
    const terms = query.split(/\s+/).filter(Boolean).slice(0, 5);
    if (!terms.length) return escaped;
    const expression = new RegExp(`(${terms.map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'gi');
    return escaped.replace(expression, '<mark>$1</mark>');
  }

  function renderFields(fields) {
    if (!fields || typeof fields !== 'object' || Array.isArray(fields)) return '';
    const entries = Object.entries(fields).slice(0, 16);
    if (!entries.length) return '';
    return `<div class="field-list">${entries.map(([key, value]) => `<span class="field-pill"><b>${escapeHtml(key)}</b> ${escapeHtml(typeof value === 'object' ? JSON.stringify(value) : value)}</span>`).join('')}</div>`;
  }

  function requestIdentifierKind(key) {
    const name = String(key).split('.').pop().replace(/[^a-z0-9]/gi, '').toLowerCase();
    if (['requestid', 'request', 'reqid'].includes(name)) return 'request_id';
    if (['traceid', 'trace'].includes(name)) return 'trace_id';
    return '';
  }

  function isJsonRecord(raw) {
    if (!raw) return false;
    try {
      JSON.parse(raw);
      return true;
    } catch {
      return false;
    }
  }

  function requestIdentifiers(fields, rawText) {
    const identifiers = [];
    const seen = new Set();
    const add = (key, value) => {
      const name = requestIdentifierKind(key);
      if (!name || value === null || value === undefined) return;
      if (!['string', 'number'].includes(typeof value)) return;
      const normalized = String(value).trim();
      if (!normalized) return;
      const identity = `${name}\u0000${normalized}`;
      if (seen.has(identity)) return;
      seen.add(identity);
      identifiers.push({ key: name, value: normalized });
    };
    if (fields && typeof fields === 'object' && !Array.isArray(fields)) {
      for (const [key, value] of Object.entries(fields)) add(key, value);
    }
    if (rawText && !isJsonRecord(rawText)) {
      const expression = /(?:^|[\s,;\[\{])(?<key>request[_-]?id|requestid|request|req[_-]?id|reqid|trace[_-]?id|traceid|trace)\s*[:=]\s*(?:"(?<double>[^"]*)"|'(?<single>[^']*)'|(?<bare>[^\s,;\}\]]+))/gi;
      expression.lastIndex = 0;
      let match;
      while ((match = expression.exec(String(rawText))) !== null) {
        const value = match.groups.double ?? match.groups.single ?? match.groups.bare;
        add(match.groups.key, value);
      }
    }
    return identifiers;
  }

  function renderRequestIdentifierLinks(fields, rawText) {
    return requestIdentifiers(fields, rawText).map(({ key, value }) => `<button type="button" class="request-trail-link" data-request-trail="${escapeHtml(value)}" data-request-trail-kind="${escapeHtml(key)}" title="查看此编号的跨文件轨迹">${escapeHtml(key)}=${escapeHtml(value)}</button>`).join('');
  }

  function requestContextIdentifiers(fields, rawText) {
    const identifiers = requestIdentifiers(fields, rawText)
      .map(({ key, value }) => ({ kind: key, value }));
    const visit = (value) => {
      if (Array.isArray(value)) {
        value.forEach(visit);
      } else if (value && typeof value === 'object') {
        for (const [key, fieldValue] of Object.entries(value)) {
          const kind = key === 'request_id' ? 'request_id' : key === 'trace_id' ? 'trace_id' : '';
          if (kind && ['string', 'number'].includes(typeof fieldValue)) {
            const identifier = String(fieldValue);
            if (identifier.trim()) identifiers.push({ kind, value: identifier });
          }
          visit(fieldValue);
        }
      }
    };
    for (const line of String(rawText || '').split(/\r?\n/)) {
      try {
        visit(JSON.parse(line));
      } catch {
        continue;
      }
    }
    return [...new Map(identifiers.map((identifier) => [`${identifier.kind}\u0000${identifier.value}`, identifier])).values()];
  }

  function renderRequestContextLinks(fields, rawText) {
    return requestContextIdentifiers(fields, rawText).map(({ kind, value }) => `<button type="button" class="request-context-link" data-testid="request-context-link" data-request-context-id="${escapeHtml(value)}" data-request-context-kind="${escapeHtml(kind)}" aria-label="查看 ${escapeHtml(kind)}=${escapeHtml(value)} 的请求上下文" title="查看此编号的请求上下文">查看 ${escapeHtml(kind)}=${escapeHtml(value)} 上下文</button>`).join('');
  }

  function requestContextIsError(entry) {
    const level = String(entry.level || entry.fields?.level || '').toLowerCase();
    return ['error', 'fatal', 'critical', 'panic'].includes(level) || Boolean(entry.event);
  }

  function renderMissingRequestContextHint(entry) {
    if (!requestContextIsError(entry) || requestContextIdentifiers(entry.fields, entry.raw).length) return '';
    return '<span class="request-context-unavailable" data-testid="request-context-unavailable">此错误行未解析出 request_id 或 trace_id，无法打开请求上下文</span>';
  }

  function markdownEscape(value) {
    return String(value ?? '').replace(/([\\`*_{}\[\]()#+\-.!|>])/g, '\\$1');
  }

  function exportRequestContext(context) {
    if (!context) return;
    const identifier = context.identifier || {};
    const entries = asArray(context.entries);
    const orderDescription = context.sort_order === 'timestamp_then_source_line'
      ? '按日志时间排序；同一时间按来源和行号排列，无时间记录置后（仅使用可解析时间戳，不校正服务间时钟偏差）'
      : '按日志来源和原始行号排序';
    const lines = [
      '# 请求上下文',
      '',
      `- 标识字段：${markdownEscape(identifier.kind || '未知')}`,
      `- 标识值：${markdownEscape(identifier.value || '未知')}`,
      `- 排列方式：${markdownEscape(orderDescription)}`,
      `- 匹配记录：${entries.length}`,
      '',
    ];
    for (const [index, item] of entries.entries()) {
      const entry = item.entry || {};
      const raw = String(entry.raw ?? entry.message ?? '');
      const fence = '`'.repeat(Math.max(3, ...Array.from(raw.matchAll(/`+/g), ([run]) => run.length + 1)));
      lines.push(`## 记录 ${index + 1}`, '');
      lines.push(`- 时间：${entry.timestamp ? markdownEscape(entry.timestamp) : '无时间戳'}`);
      lines.push(`- 级别：${markdownEscape(entry.level || entry.fields?.level || 'LOG')}`);
      lines.push(`- 来源：${markdownEscape(entry.source || '日志')}`);
      lines.push(`- 原始行号：${markdownEscape(entry.line_number ?? '—')}`, '');
      lines.push(fence, raw, fence, '');
    }
    if (!entries.length) lines.push('（没有匹配记录）', '');
    const filenameValue = String(identifier.value || '请求')
      .replace(/[\\/:*?"<>|\u0000-\u001f]/g, '_')
      .slice(0, 80) || '请求';
    const url = URL.createObjectURL(new Blob([lines.join('\n')], { type: 'text/markdown;charset=utf-8' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = `请求上下文-${filenameValue}.md`;
    document.body.append(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function renderRequestContext(context) {
    const identifier = context.identifier || {};
    const entries = asArray(context.entries);
    const orderDescription = context.sort_order === 'timestamp_then_source_line'
      ? '按日志时间排序；同一时间按来源和行号排列，无时间记录置后（仅使用可解析时间戳，不校正服务间时钟偏差）'
      : '按日志来源和原始行号排序';
    const content = entries.length
      ? entries.map((item, index) => {
        const entry = item.entry || {};
        const level = entry.level || entry.fields?.level || 'LOG';
        const line = entry.line_number ?? '—';
        const source = entry.source || '日志';
        const raw = entry.raw ?? entry.message ?? '';
        const errorClass = requestContextIsError(entry) ? ' is-error-source' : '';
        return `<article class="request-context-entry${errorClass}" data-testid="request-context-entry">
          <div class="request-context-entry-meta"><span class="request-context-position">记录 ${formatCount(index + 1)}</span><span class="level-badge ${levelClass(level)}">${escapeHtml(level)}</span><span class="request-context-location">${escapeHtml(source)} · 第 ${escapeHtml(line)} 行</span><time class="request-context-time">${escapeHtml(formatTimestamp(entry.timestamp))}</time></div>
          <pre class="request-context-raw">${escapeHtml(raw)}</pre>
        </article>`;
      }).join('')
      : '<div class="empty-state"><strong>没有找到匹配日志</strong><span>该编号在当前载入的日志中没有上下文记录</span></div>';
    return `<div class="request-context-heading"><div><span class="request-context-kicker">请求上下文</span><h2>${escapeHtml(identifier.kind || '')}=${escapeHtml(identifier.value || '')}</h2><p>${orderDescription} · 找到 ${formatCount(entries.length)} 条匹配记录</p></div><div class="request-context-actions"><button type="button" class="button button-secondary" data-testid="request-context-download">下载排障片段</button><button type="button" class="button button-secondary" data-testid="request-context-return">返回搜索结果</button></div></div><div class="request-context-entries">${content}</div>`;
  }

  async function openRequestContext(id, kind) {
    const value = String(id ?? '');
    if (!value.trim() || !['request_id', 'trace_id'].includes(kind)) return;
    window.clearTimeout(searchTimer);
    if (!state.requestContextReturnState) {
      const children = [...elements.resultsSection.children].filter((child) => child !== elements.requestContextView);
      state.requestContextReturnState = {
        scrollY: window.scrollY,
        children: children.map((child) => ({ child, hidden: child.hidden })),
      };
    }
    for (const { child } of state.requestContextReturnState.children) child.hidden = true;
    elements.requestContextView.hidden = false;
    state.requestContext = null;
    elements.requestContextView.innerHTML = `<div class="request-context-heading"><div><span class="request-context-kicker">请求上下文</span><h2>${escapeHtml(kind)}=${escapeHtml(value)}</h2></div><button type="button" class="button button-secondary" data-testid="request-context-return">返回搜索结果</button></div><div class="loading-state"><span class="spinner"></span><span>正在载入请求上下文…</span></div>`;
    elements.requestContextView.scrollIntoView({ block: 'start' });
    const version = ++state.requestContextVersion;
    const params = new URLSearchParams({ kind, id: value });
    try {
      const context = await api(`/api/request-context?${params}`);
      if (state.requestContextVersion !== version || !state.requestContextReturnState) return;
      state.requestContext = context;
      elements.requestContextView.innerHTML = renderRequestContext(context);
    } catch (error) {
      if (state.requestContextVersion !== version || !state.requestContextReturnState) return;
      state.requestContext = null;
      elements.requestContextView.innerHTML = `<div class="request-context-heading"><div><span class="request-context-kicker">请求上下文</span><h2>${escapeHtml(kind)}=${escapeHtml(value)}</h2></div><button type="button" class="button button-secondary" data-testid="request-context-return">返回搜索结果</button></div><div class="error-banner" role="alert">请求上下文载入失败：${escapeHtml(error.message)}</div>`;
    }
  }

  function returnFromRequestContext() {
    const saved = state.requestContextReturnState;
    if (!saved) return;
    state.requestContextVersion += 1;
    elements.requestContextView.hidden = true;
    state.requestContext = null;
    for (const { child, hidden } of saved.children) child.hidden = hidden;
    state.requestContextReturnState = null;
    window.scrollTo(0, saved.scrollY);
  }

  function formatRequestInterval(value) {
    const seconds = Number(value);
    if (!Number.isFinite(seconds)) return '—';
    if (seconds >= 60) {
      const minutes = Math.floor(seconds / 60);
      const remainder = seconds - minutes * 60;
      return `${minutes} 分 ${remainder.toFixed(1)} 秒`;
    }
    return `${seconds.toFixed(seconds < 10 ? 3 : 1)} 秒`;
  }

  function renderRequestTrailEvent(event, undated = false) {
    const level = event.level || '未知';
    const service = event.service || '未知服务';
    const location = `${event.source || '日志'} · 第 ${event.line_number ?? '—'} 行`;
    const time = undated ? '缺少可识别时间' : formatTimestamp(event.timestamp);
    const interval = undated
      ? '不参与时间排序'
      : event.interval_seconds === null || event.interval_seconds === undefined
        ? '首条可识别时间'
        : `距上一事件 ${formatRequestInterval(event.interval_seconds)}`;
    return `<article class="request-trail-event${undated ? ' undated' : ''}">
      <div class="request-trail-event-meta"><span class="level-badge ${levelClass(level)}">${escapeHtml(level)}</span><span class="request-trail-time">${escapeHtml(time)}</span><span class="request-trail-interval">${escapeHtml(interval)}</span><span class="request-trail-service">服务：${escapeHtml(service)}</span></div>
      <div class="request-trail-location">${escapeHtml(location)}</div>
      <details class="request-trail-raw-details">
        <summary>展开原始日志</summary>
        <pre class="request-trail-raw">${escapeHtml(event.raw || event.message || '')}</pre>
      </details>
      <button type="button" class="quiet-action request-trail-jump" data-trail-source="${escapeHtml(event.source || '')}" data-trail-line="${escapeHtml(event.line_number ?? '')}">查看原日志上下文</button>
    </article>`;
  }

  function renderRequestTrail(trail, query) {
    const events = asArray(trail.events);
    const undated = asArray(trail.undated_events);
    const total = events.length + undated.length;
    state.requestTrail = total ? trail : null;
    state.requestTrailQuery = total ? query : null;
    elements.requestTrailExport.hidden = total === 0;
    const queryLabel = query.field
      ? `字段 ${query.field}=${query.value}`
      : `编号 ${query.value}`;
    const observedSpan = trail.observed_time_span;
    const observedSpanSummary = observedSpan
      ? `<div class="request-trail-group"><h3>观测时间跨度：${escapeHtml(formatRequestInterval(observedSpan.duration_seconds))}</h3><span>从 ${escapeHtml(formatTimestamp(observedSpan.start))} 到 ${escapeHtml(formatTimestamp(observedSpan.end))}；仅表示首末可识别日志时间戳之间的范围，并非请求准确耗时。</span></div>`
      : '';
    elements.requestTrailStatus.textContent = total
      ? `${queryLabel}：找到 ${formatCount(total)} 条日志事件`
      : `${queryLabel}：没有找到匹配日志`;
    elements.requestTrailEvents.innerHTML = total
      ? `${observedSpanSummary}${events.length ? `<div class="request-trail-group"><h3>按可识别时间排列</h3>${events.map((event) => renderRequestTrailEvent(event)).join('')}</div>` : ''}${undated.length ? `<div class="request-trail-group"><h3>缺少可识别时间 · 未参与排序</h3>${undated.map((event) => renderRequestTrailEvent(event, true)).join('')}</div>` : ''}`
      : '<div class="empty-state"><strong>没有找到相关日志</strong><span>请检查编号、字段名、字段值或文本提取正则</span></div>';
  }

  async function loadRequestTrail(requestId = elements.requestTrailId.value.trim(), { usePattern = true, kind = elements.requestTrailKind.value, field = elements.requestTrailField.value } = {}) {
    const id = String(requestId || '').trim();
    if (!id) return;
    const selectedField = String(field || '').trim();
    const selectedKind = !selectedField && (kind === 'request_id' || kind === 'trace_id') ? kind : '';
    elements.requestTrailId.value = id;
    elements.requestTrailKind.value = selectedKind;
    elements.requestTrailField.value = selectedField;
    elements.requestTrailTools.open = true;
    elements.requestTrailStatus.textContent = '正在查询已载入日志…';
    elements.requestTrailEvents.innerHTML = '';
    state.requestTrail = null;
    state.requestTrailQuery = null;
    elements.requestTrailExport.hidden = true;
    const version = ++state.requestTrailVersion;
    const params = new URLSearchParams({ id });
    if (selectedField) {
      params.set('field', selectedField);
    } else if (selectedKind) {
      params.set('kind', selectedKind);
    } else if (usePattern && elements.requestTrailPattern.value.trim()) {
      params.set('pattern', elements.requestTrailPattern.value.trim());
    }
    try {
      const trail = await api(`/api/request-trail?${params}`);
      if (version !== state.requestTrailVersion) return;
      renderRequestTrail(trail, { field: selectedField, value: id });
    } catch (error) {
      if (version !== state.requestTrailVersion) return;
      elements.requestTrailStatus.textContent = `请求轨迹查询失败：${error.message}`;
    }
  }

  function exportRequestTrail() {
    const trail = state.requestTrail;
    if (!trail) return;
    const escapeMarkdown = (value) => String(value ?? '').replace(/([\\`*_{}\[\]()#+\-.!|>])/g, '\\$1');
    const query = state.requestTrailQuery || { field: '', value: trail.request_id };
    const title = query.field
      ? `字段查询轨迹：${query.field}=${query.value}`
      : `请求轨迹：${query.value}`;
    const lines = [`# ${escapeMarkdown(title)}`, '', `- 匹配事件：${asArray(trail.events).length + asArray(trail.undated_events).length}`, ''];
    const observedSpan = trail.observed_time_span;
    if (observedSpan) {
      lines.push('## 可识别时间跨度', '');
      lines.push(`- 时长：${formatRequestInterval(observedSpan.duration_seconds)}`);
      lines.push(`- 范围：${formatTimestamp(observedSpan.start)} 至 ${formatTimestamp(observedSpan.end)}`);
      lines.push('- 说明：仅表示首末可识别日志时间戳之间的范围，并非请求准确耗时。', '');
    }
    lines.push('## 按可识别时间排列', '');
    const events = asArray(trail.events);
    if (!events.length) lines.push('（没有可识别时间的事件）', '');
    for (const [index, event] of events.entries()) {
      const interval = event.interval_seconds === null || event.interval_seconds === undefined
        ? '首条可识别时间'
        : `距上一事件 ${formatRequestInterval(event.interval_seconds)}`;
      const raw = String(event.raw || event.message || '');
      const fence = '`'.repeat(Math.max(3, ...Array.from(raw.matchAll(/`+/g), ([run]) => run.length + 1)));
      lines.push(`### ${index + 1}. ${escapeMarkdown(formatTimestamp(event.timestamp))}`, '');
      lines.push(`- 间隔：${escapeMarkdown(interval)}`);
      lines.push(`- 级别：${escapeMarkdown(event.level || '未知')}`);
      lines.push(`- 服务：${escapeMarkdown(event.service || '未知服务')}`);
      lines.push(`- 来源：${escapeMarkdown(event.source || '日志')} · 第 ${escapeMarkdown(event.line_number ?? '—')} 行`, '');
      lines.push(fence, raw, fence, '');
    }
    lines.push('## 缺少可识别时间的事件（未参与排序）', '');
    const undated = asArray(trail.undated_events);
    if (!undated.length) lines.push('（无）', '');
    for (const [index, event] of undated.entries()) {
      const raw = String(event.raw || event.message || '');
      const fence = '`'.repeat(Math.max(3, ...Array.from(raw.matchAll(/`+/g), ([run]) => run.length + 1)));
      lines.push(`### ${index + 1}. 无时间`, '');
      lines.push(`- 级别：${escapeMarkdown(event.level || '未知')}`);
      lines.push(`- 服务：${escapeMarkdown(event.service || '未知服务')}`);
      lines.push(`- 来源：${escapeMarkdown(event.source || '日志')} · 第 ${escapeMarkdown(event.line_number ?? '—')} 行`, '');
      lines.push(fence, raw, fence, '');
    }
    const filenameId = String(trail.request_id || '请求').replace(/[\\/:*?"<>|\u0000-\u001f]/g, '_').slice(0, 80);
    const url = URL.createObjectURL(new Blob([lines.join('\n')], { type: 'text/markdown;charset=utf-8' }));
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `请求轨迹-${filenameId || '请求'}.md`;
    document.body.append(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function jumpToRequestTrailEvent(button) {
    window.clearTimeout(searchTimer);
    const version = ++state.requestVersion;
    elements.followLatest.checked = false;
    const params = new URLSearchParams({
      source: button.dataset.trailSource || '',
      line_number: button.dataset.trailLine || '',
    });
    elements.requestTrailStatus.textContent = '正在定位原始日志行…';
    try {
      const response = await api(`/api/locate?${params}`);
      if (!response.entry) throw new Error('找不到对应日志行');
      if (version !== state.requestVersion) return;
      const entry = response.entry;
      setView('logs');
      state.untimestampedOnly = false;
      renderTimelineControls();
      state.expanded.add(number(entry.id));
      state.results = [entry];
      state.total = 1;
      state.offset = 1;
      state.resultsMatchFilters = false;
      state.searching = false;
      renderResults();
      const cardElement = elements.list.querySelector(`.log-card[data-id="${number(entry.id)}"]`);
      if (cardElement) {
        cardElement.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }
      elements.requestTrailStatus.textContent = '已定位到原始日志行，并载入前后上下文。';
    } catch (error) {
      elements.requestTrailStatus.textContent = `原日志定位失败：${error.message}`;
    }
  }

  function bookmarkEntryId(bookmark) {
    const id = bookmark?.entry_id ?? bookmark?.log_id;
    return id === undefined || id === null ? null : number(id);
  }

  function bookmarkStableId(bookmark) {
    return String(bookmark?.id ?? `${bookmark?.source || ''}::${bookmark?.line_number ?? ''}`);
  }

  function bookmarkFor(entry) {
    return state.bookmarks.find((bookmark) => bookmark.source === entry.source
      && number(bookmark.line_number) === number(entry.line_number));
  }

  function normalizeBookmark(value) {
    if (!value || typeof value !== 'object') return null;
    const nested = value.entry && typeof value.entry === 'object' ? value.entry : {};
    return {
      ...nested,
      ...value,
      entry_id: bookmarkEntryId(value) ?? (nested.id === undefined ? null : number(nested.id)),
      source: value.source ?? nested.source ?? '',
      line_number: value.line_number ?? nested.line_number,
      timestamp: value.timestamp ?? nested.timestamp,
      message: value.message ?? nested.message ?? value.raw ?? nested.raw ?? '',
      raw: value.raw ?? nested.raw ?? value.message ?? nested.message ?? '',
      note: value.note ?? '',
      context: value.context ?? nested.context ?? [],
    };
  }

  function renderBookmarkButton(entry) {
    const bookmark = bookmarkFor(entry);
    const marked = Boolean(bookmark);
    return `<div class="log-actions">
      <button type="button" class="bookmark-toggle${marked ? ' marked' : ''}" data-action="bookmark" data-id="${number(entry.id)}" aria-pressed="${marked}" title="${marked ? '取消收藏' : '收藏这行日志'}"><span aria-hidden="true">${marked ? '★' : '☆'}</span><span>${marked ? '已收藏' : '收藏'}</span></button>
      <button type="button" class="bookmark-note" data-action="note" data-id="${number(entry.id)}" title="${marked ? '编辑备注' : '收藏并添加备注'}">${marked ? '编辑备注' : '备注'}</button>
    </div>`;
  }

  function renderBookmarkNote(bookmark) {
    if (!bookmark || !bookmark.note) return '';
    return `<div class="bookmark-note-text"><span>备注</span><p>${escapeHtml(bookmark.note)}</p></div>`;
  }

  function renderContext(context, entry) {
    const lines = asArray(context);
    if (!lines.length) {
      return `<div class="context-line current"><span class="context-number">${escapeHtml(entry.line_number ?? '')}</span><span class="context-raw">${escapeHtml(entry.raw || entry.message || '')}</span></div>`;
    }
    return lines.map((line) => {
      const current = (line.line_number !== undefined && number(line.line_number) === number(entry.line_number))
        || (entry.id !== undefined && entry.id !== null && number(line.id) === number(entry.id))
        || line.current === true;
      return `<div class="context-line${current ? ' current' : ''}"><span class="context-number">${escapeHtml(line.line_number ?? '')}</span><span class="context-raw">${escapeHtml(line.raw || line.message || '')}</span></div>`;
    }).join('');
  }

  function renderResultContext(response, entry) {
    if (response?.available === false) {
      return `<div class="result-context-unavailable" role="status">${escapeHtml(response.message || '该日志位置已不可用，无法可靠读取上下文。')}</div>`;
    }

    const lines = asArray(response?.results);
    const source = entry.source || lines[0]?.source || '日志';
    const rows = lines.map((line) => {
      const matchesById = line.id !== undefined && line.id !== null
        && entry.id !== undefined && entry.id !== null
        && number(line.id) === number(entry.id);
      const matchesByLocation = line.source === source
        && line.line_number !== undefined && entry.line_number !== undefined
        && number(line.line_number) === number(entry.line_number);
      const isMatch = matchesById || matchesByLocation;
      return `<div class="result-context-line${isMatch ? ' is-match' : ''}"${isMatch ? ' aria-current="true"' : ''}>
        <span class="result-context-number">第 ${escapeHtml(line.line_number ?? '未知')} 行</span>
        ${isMatch ? '<span class="result-context-match">匹配结果</span>' : '<span class="result-context-spacer" aria-hidden="true"></span>'}
        <code class="result-context-raw">${escapeHtml(line.raw || line.message || '')}</code>
      </div>`;
    }).join('');

    return `<div class="result-context-heading">
      <div><strong>原始日志上下文</strong><span title="${escapeHtml(source)}">来源文件：${escapeHtml(source)}</span></div>
      <span class="result-context-location">匹配行：第 ${escapeHtml(entry.line_number ?? '未知')} 行</span>
    </div>
    <div class="result-context-lines">${rows || '<div class="result-context-empty">暂无可显示的上下文内容。</div>'}</div>`;
  }

  function contextRange(ranges, key) {
    return ranges.get(key) || { before: 5, after: 5 };
  }

  function updateResultWithoutScrollAnchoring(update) {
    const anchorBoundary = document.documentElement;
    if (!resultScrollAnchorStyle) {
      resultScrollAnchorStyle = {
        value: anchorBoundary.style.getPropertyValue('overflow-anchor'),
        priority: anchorBoundary.style.getPropertyPriority('overflow-anchor'),
      };
    }
    const version = ++resultScrollAnchorVersion;
    anchorBoundary.style.setProperty('overflow-anchor', 'none');
    update();
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        if (version !== resultScrollAnchorVersion) return;
        if (resultScrollAnchorStyle.value) {
          anchorBoundary.style.setProperty('overflow-anchor', resultScrollAnchorStyle.value, resultScrollAnchorStyle.priority);
        } else {
          anchorBoundary.style.removeProperty('overflow-anchor');
        }
        resultScrollAnchorStyle = null;
      });
    });
  }

  function renderContextControls(range, action, idAttribute) {
    const expandable = range.before < 100 || range.after < 100;
    return `<div class="context-toolbar"><span>前后各 ${formatCount(range.before)} 行</span>${expandable ? `<button type="button" class="quiet-action" data-action="${action}" ${idAttribute}>扩大查看范围</button>` : '<span class="context-range-limit">已显示最大范围</span>'}</div>`;
  }

  function bookmarkContextKey(bookmark) {
    return bookmarkStableId(bookmark);
  }

  function renderBookmarkContext(bookmark) {
    const key = bookmarkContextKey(bookmark);
    if (!state.expandedBookmarkContexts.has(key)) return '';
    const range = contextRange(state.bookmarkContextRanges, key);
    const cached = state.bookmarkContexts.get(key);
    const context = cached && cached.before === range.before && cached.after === range.after
      ? renderContext(cached.lines, bookmark)
      : '<div class="loading-state"><span class="spinner"></span><span>正在载入上下文…</span></div>';
    return `<div class="bookmark-context">${renderContextControls(range, 'expand-bookmark-context', `data-source="${escapeHtml(bookmark.source || '')}" data-line="${number(bookmark.line_number)}"`)}<div class="context-content">${context}</div></div>`;
  }

  function widerContext(range) {
    return {
      before: Math.min(100, range.before + 5),
      after: Math.min(100, range.after + 5),
    };
  }

  function renderResultDetails(entry) {
    const id = number(entry.id);
    const range = contextRange(state.contextRanges, id);
    return `<div class="log-details">${renderContextControls(range, 'expand-context', `data-id="${id}"`)}<div class="context-content"><div class="loading-state"><span class="spinner"></span><span>正在载入上下文…</span></div></div>${renderBookmarkNote(bookmarkFor(entry))}${renderFields(entry.fields)}</div>`;
  }

  function card(entry) {
    if (entry.event) return eventCard(entry);
    const expanded = state.expanded.has(number(entry.id));
    const level = entry.level || 'LOG';
    const rawMessage = entry.message || entry.raw || '';
    return `<article class="log-card${expanded ? ' expanded' : ''}" data-id="${number(entry.id)}">
      <div class="log-row" role="button" tabindex="0" aria-expanded="${expanded}" aria-label="${expanded ? '收起' : '查看'} ${escapeHtml(level)} 日志前后文">
        <span class="level-badge ${levelClass(level)}">${escapeHtml(level)}</span>
        <div class="log-content"><div class="log-message">${highlight(rawMessage, elements.query.value.trim())}</div>
          <div class="log-subline"><span class="log-time">${escapeHtml(formatTimestamp(entry.timestamp))}</span><span class="source-separator">·</span><span class="log-source" title="${escapeHtml(entry.source || '')}">${escapeHtml(entry.source || '日志')}</span><span class="log-line">#${escapeHtml(entry.line_number ?? '')}</span>${renderRequestIdentifierLinks(entry.fields, entry.raw)}${renderRequestContextLinks(entry.fields, entry.raw)}${renderMissingRequestContextHint(entry)}</div>
        </div>
        <div class="log-actions-wrap">${renderBookmarkButton(entry)}<button class="expand-hint" type="button" aria-label="${expanded ? '收起前后文' : '查看前后文'}"><span>${expanded ? '收起前后文' : '查看前后文'}</span><span class="chevron">⌄</span></button></div>
      </div>
      ${expanded ? renderResultDetails(entry) : ''}
    </article>`;
  }

  function eventCard(entry) {
    const event = entry.event;
    const id = number(entry.id);
    const expanded = state.expanded.has(id);
    const startLine = number(event.start_line ?? entry.line_number);
    const endLine = number(event.end_line ?? startLine);
    const count = number(event.occurrence_count ?? entry.occurrence_count) || 1;
    const lineCount = eventLines(event).length;
    const source = event.source || entry.source || '日志';
    const summary = event.summary || '未命名异常';
    return `<article class="log-card event-card${expanded ? ' expanded' : ''}" data-id="${id}">
      <div class="log-row" role="button" tabindex="0" aria-expanded="${expanded}" aria-label="${expanded ? '收起' : '展开'} ${escapeHtml(event.error_type || '异常堆栈')}，${escapeHtml(summary)}">
        <span class="level-badge exception">堆栈</span>
        <div class="log-content"><div class="event-summary"><span class="event-type">${escapeHtml(event.error_type || '异常')}</span><span>${highlight(summary, elements.query.value.trim())}</span></div>
          <div class="log-subline"><span class="log-time">${escapeHtml(formatTimestamp(entry.timestamp))}</span><span class="source-separator">·</span><span class="log-source" title="${escapeHtml(source)}">${escapeHtml(source)}</span><span class="log-line">#${escapeHtml(startLine)}–#${escapeHtml(endLine)}</span><span class="event-line-count">${formatCount(lineCount)} 行</span><span class="event-occurrence-count">${formatCount(count)} 次出现</span>${renderRequestContextLinks(entry.fields, entry.raw)}${renderMissingRequestContextHint(entry)}</div>
        </div>
        <div class="log-actions-wrap">${renderBookmarkButton(entry)}<button class="expand-hint" type="button" aria-label="${expanded ? '收起' : '展开'}堆栈"><span>${expanded ? '收起堆栈' : '展开堆栈'}</span><span class="chevron">⌄</span></button></div>
      </div>
      ${expanded ? `<div class="log-details event-details"><div class="context-label">完整异常堆栈 · 原始行号 ${escapeHtml(startLine)}–${escapeHtml(endLine)}</div><div class="event-stack">${renderEventStack(event)}</div>${renderEventNeighbors(event)}${renderBookmarkNote(bookmarkFor(entry))}</div>` : ''}
    </article>`;
  }

  function renderResults(append = false) {
    const results = state.results;
    updateFilteredExportButtons();
    elements.count.textContent = formatCount(state.total);
    elements.resultCaption.textContent = '条匹配日志';
    elements.range.textContent = results.length
      ? `显示 ${formatCount(1)}–${formatCount(results.length)} 条`
      : state.meta?.count ? '没有匹配项' : '没有已载入日志';
    elements.more.hidden = results.length >= state.total || state.total === 0;
    elements.list.setAttribute('aria-busy', 'false');
    if (!results.length) {
      elements.list.innerHTML = state.emptyResultsMessage
        ? `<div class="empty-state"><strong>${escapeHtml(state.emptyResultsMessage)}</strong><span>${state.meta?.count ? '尝试调整搜索词或筛选条件' : '向命令输入日志文件或通过 stdin 传入内容'}</span></div>`
        : `<div class="empty-state"><strong>${state.meta?.count ? '没有找到匹配的日志' : '当前没有日志内容'}</strong><span>${state.meta?.count ? '尝试调整搜索词或筛选条件' : '向命令输入日志文件或通过 stdin 传入内容'}</span></div>`;
      return;
    }
    const html = results.map(card).join('');
    if (append) elements.list.insertAdjacentHTML('beforeend', html);
    else elements.list.innerHTML = html;
    for (const entry of results) {
      if (!state.expanded.has(number(entry.id))) continue;
      const cardElement = elements.list.querySelector(`.log-card[data-id="${number(entry.id)}"]`);
      if (!cardElement) continue;
      if (entry.event) loadEventNeighbors(entry, cardElement);
      else loadContext(entry, cardElement);
    }
  }

  function bookmarkLevel(bookmark) {
    return String(bookmark.level || '').trim().toUpperCase() || '未标记';
  }

  function filteredBookmarks() {
    const query = elements.bookmarkQuery.value.trim().toLowerCase();
    const source = elements.bookmarkSource.value;
    const selectedLevel = elements.bookmarkLevel.value;
    const levels = [...new Set(state.bookmarks.map(bookmarkLevel))]
      .sort((left, right) => left.localeCompare(right, 'zh-CN'));
    elements.bookmarkLevel.innerHTML = '<option value="">全部级别</option>'
      + levels.map((level) => `<option value="${escapeHtml(level)}">${escapeHtml(level)}</option>`).join('');
    if (levels.includes(selectedLevel)) elements.bookmarkLevel.value = selectedLevel;
    const level = elements.bookmarkLevel.value;
    return state.bookmarks.filter((bookmark) => {
      const text = `${bookmark.note || ''} ${bookmark.message || ''} ${bookmark.raw || ''} ${bookmark.source || ''}`.toLowerCase();
      return (!source || bookmark.source === source)
        && (!level || bookmarkLevel(bookmark) === level)
        && (!query || text.includes(query));
    });
  }

  function renderBookmarks() {
    const query = elements.bookmarkQuery.value.trim().toLowerCase();
    const bookmarks = filteredBookmarks();
    elements.bookmarkCount.textContent = formatCount(bookmarks.length);
    elements.bookmarkTotal.textContent = formatCount(state.bookmarks.length);
    elements.bookmarksExport.disabled = bookmarks.length === 0;
    elements.bookmarkUpdated.textContent = state.bookmarksLoaded ? `更新于 ${new Date().toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' })}` : '';
    elements.bookmarksList.innerHTML = bookmarks.length
      ? bookmarks.map((bookmark) => `<article class="bookmark-card" data-id="${escapeHtml(bookmarkStableId(bookmark))}" data-source="${escapeHtml(bookmark.source || '')}" data-line="${number(bookmark.line_number)}">
          <div class="bookmark-card-top"><span class="bookmark-location">${escapeHtml(bookmark.source || '日志')} <span>·</span> 第 ${escapeHtml(bookmark.line_number ?? '—')} 行</span><span class="bookmark-time">${escapeHtml(formatTimestamp(bookmark.timestamp))}</span></div>
          <div class="bookmark-message">${highlight(bookmark.message || bookmark.raw || '', query)}</div>
          ${bookmark.note ? `<div class="bookmark-note-text"><span>备注</span><p>${escapeHtml(bookmark.note)}</p></div>` : ''}
          ${renderBookmarkContext(bookmark)}
          <div class="bookmark-card-actions"><button type="button" data-action="toggle-bookmark-context" class="button button-secondary" aria-expanded="${state.expandedBookmarkContexts.has(bookmarkContextKey(bookmark))}">${state.expandedBookmarkContexts.has(bookmarkContextKey(bookmark)) ? '收起上下文' : '查看前后上下文'}</button><button type="button" data-action="jump" class="button button-secondary">回到原日志位置</button><button type="button" data-action="note" class="quiet-action">编辑备注</button><button type="button" data-action="remove" class="quiet-action danger-action">取消收藏</button></div>
        </article>`).join('')
      : `<div class="empty-state"><strong>${state.bookmarks.length ? '没有符合条件的线索' : '还没有排查线索'}</strong><span>${state.bookmarks.length ? '调整关键词或文件筛选条件' : '在日志行上点击“收藏”，保存排查线索'}</span></div>`;
  }

  function exportBookmarksJson() {
    const bookmarks = filteredBookmarks();
    if (!bookmarks.length) {
      showError('当前筛选没有可导出的排查线索。');
      return;
    }
    clearError();
    try {
      const content = `${JSON.stringify(bookmarks, null, 2)}\n`;
      const url = URL.createObjectURL(new Blob([content], { type: 'application/json;charset=utf-8' }));
      const link = document.createElement('a');
      link.href = url;
      link.download = 'logloom-bookmarks.json';
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 0);
    } catch (error) {
      showError(`导出排查线索失败：${error.message}`);
    }
  }

  function compareEntries(item, side) {
    return asArray(item[`${side}_entries`]);
  }

  function compareLevel(item) {
    return String(item.level || compareEntries(item, 'left')[0]?.level
      || compareEntries(item, 'right')[0]?.level || '未标记').trim().toUpperCase();
  }

  function updateCompareLevelOptions(groups) {
    const selected = elements.compareLevelFilter.value;
    const levels = [...new Set(groups.map(compareLevel))].sort();
    elements.compareLevelFilter.innerHTML = '<option value="">全部级别</option>'
      + levels.map((level) => `<option value="${escapeHtml(level)}">${escapeHtml(level)}</option>`).join('');
    if (levels.includes(selected)) elements.compareLevelFilter.value = selected;
  }

  function filteredCompareRows() {
    const kindFilter = elements.compareKindFilter.value;
    const levelFilter = elements.compareLevelFilter.value;
    return state.compareResults.map((item, itemIndex) => ({ item, itemIndex })).filter(({ item }) => {
      if (kindFilter && item.kind !== kindFilter) return false;
      return !levelFilter || compareLevel(item) === levelFilter;
    });
  }

  function renderCompare() {
    const results = state.compareResults;
    const groups = [
      { kind: 'added', label: '新增消息', statusLabel: '新增' },
      { kind: 'removed', label: '消失消息', statusLabel: '消失' },
      { kind: 'increased', label: '次数增多', statusLabel: '增多' },
      { kind: 'decreased', label: '次数减少', statusLabel: '减少' },
      { kind: 'unchanged', label: '未变化', statusLabel: '未变' },
    ];
    if (!results.length) {
      elements.compareExport.disabled = true;
      elements.compareResults.innerHTML = '<div class="compare-empty"><strong>两份日志没有可比较的消息</strong><span>请检查所选文件是否包含日志内容。</span></div>';
      return;
    }
    const visibleRows = filteredCompareRows();
    elements.compareExport.disabled = visibleRows.length === 0;
    if (!visibleRows.length) {
      elements.compareResults.innerHTML = '<div class="compare-empty"><strong>没有符合筛选条件的对比行</strong><span>调整变化类型或级别筛选条件。</span></div>';
      return;
    }
    const baselineName = elements.compareBaseline.value;
    const candidateName = elements.compareCandidate.value;
    const counts = Object.fromEntries(groups.map(({ kind }) => [
      kind, visibleRows.filter(({ item }) => item.kind === kind).length,
    ]));
    const summary = `<div class="compare-summary"><span>新增组</span><strong>${formatCount(counts.added)}</strong><span>消失组</span><strong>${formatCount(counts.removed)}</strong><span>增多组</span><strong>${formatCount(counts.increased)}</strong><span>减少组</span><strong>${formatCount(counts.decreased)}</strong><span>未变组</span><strong>${formatCount(counts.unchanged)}</strong></div>`;
    const renderEntries = (item, side, sourceName, itemIndex) => {
      const entries = compareEntries(item, side);
      const sideLabel = side === 'left' ? '基准日志' : '对比日志';
      const list = entries.length
        ? `<div class="diff-raw-list">${entries.map((entry, entryIndex) => {
          const source = entry.source || sourceName;
          const location = `${source || sideLabel}:${entry.line_number ?? '未知行号'}`;
          return `<article class="diff-raw-entry"><span class="diff-raw-location">${escapeHtml(location)}</span><pre>${escapeHtml(entry.raw || entry.message || '')}</pre><button type="button" class="diff-filter-button" data-action="diff-search" data-index="${itemIndex}" data-side="${side}" data-entry-index="${entryIndex}">在日志中查看</button></article>`;
        }).join('')}</div>`
        : '<div class="diff-raw-empty">此侧没有对应日志</div>';
      return `<section class="diff-context-side"><div class="diff-context-heading">${sideLabel}<span>${formatCount(entries.length)} 条</span></div>${list}</section>`;
    };
    const renderedGroups = groups.map(({ kind, label, statusLabel }) => {
      const items = visibleRows.filter(({ item }) => item.kind === kind);
      if (!items.length) return '';
      const cards = items.map(({ item, itemIndex }) => {
        const expanded = state.compareExpanded.has(itemIndex);
        const leftCount = number(item.left_count);
        const rightCount = number(item.right_count);
        const groupMessage = item.normalized_message || item.message || '';
        const sample = item.message && item.message !== groupMessage
          ? `<span class="diff-message-sample">示例原文：${escapeHtml(item.message)}</span>` : '';
        const context = expanded
          ? `<div class="diff-context">${renderEntries(item, 'left', baselineName, itemIndex)}${renderEntries(item, 'right', candidateName, itemIndex)}</div>`
          : '';
        return `<article class="diff-card ${kind}${expanded ? ' expanded' : ''}" data-index="${itemIndex}">
          <button type="button" class="diff-trigger" data-action="toggle-diff" data-index="${itemIndex}" aria-expanded="${expanded}">
            <span class="diff-status">${statusLabel}</span><span class="diff-message"><span class="diff-group-message">${escapeHtml(groupMessage)}</span>${sample}<span class="diff-group-counts"><span>基准 <strong>${formatCount(leftCount)}</strong> 条</span><span>对比 <strong>${formatCount(rightCount)}</strong> 条</span></span></span>
            <span class="diff-counts">${escapeHtml(compareLevel(item))}</span>
          </button>${context}
        </article>`;
      }).join('');
      return `<section class="diff-group ${kind}"><h2 class="diff-group-heading">${label}<strong>${formatCount(items.length)}</strong></h2><div class="diff-group-list">${cards}</div></section>`;
    }).join('');
    elements.compareResults.innerHTML = summary + renderedGroups;
  }

  async function runCompare() {
    const baseline = elements.compareBaseline.value;
    const candidate = elements.compareCandidate.value;
    if (!baseline || !candidate) {
      elements.compareStatus.classList.add('error');
      elements.compareStatus.textContent = '请选择基准日志和对比日志。';
      return;
    }
    if (baseline === candidate) {
      elements.compareStatus.classList.add('error');
      elements.compareStatus.textContent = '请选择两份不同的日志。';
      return;
    }
    elements.compareStatus.classList.remove('error');
    elements.compareStatus.textContent = '正在比较日志消息…';
    elements.compareResults.setAttribute('aria-busy', 'true');
    elements.compareRun.disabled = true;
    try {
      const params = new URLSearchParams({
        baseline,
        candidate,
        normalize: elements.compareNormalize.checked ? '1' : '0',
      });
      const response = await api(`/api/compare?${params}`);
      state.compareResults = asArray(response.groups);
      state.compareCounts = {
        added: number(response.counts?.added),
        removed: number(response.counts?.removed),
        increased: number(response.counts?.increased),
        decreased: number(response.counts?.decreased),
        unchanged: number(response.counts?.unchanged),
      };
      state.compareExpanded.clear();
      elements.compareKindFilter.value = '';
      updateCompareLevelOptions(state.compareResults);
      renderCompare();
      const counts = state.compareCounts;
      elements.compareStatus.textContent = `对比完成：新增 ${formatCount(counts.added)} 组、消失 ${formatCount(counts.removed)} 组、增多 ${formatCount(counts.increased)} 组、减少 ${formatCount(counts.decreased)} 组、未变化 ${formatCount(counts.unchanged)} 组。`;
    } catch (error) {
      state.compareResults = [];
      elements.compareResults.innerHTML = '';
      elements.compareStatus.classList.add('error');
      elements.compareStatus.textContent = `对比失败：${error.message}`;
    } finally {
      elements.compareResults.setAttribute('aria-busy', 'false');
      elements.compareRun.disabled = false;
    }
  }

  function exportCompareMarkdown() {
    const kindLabels = { added: '新增', removed: '消失', increased: '增多', decreased: '减少', unchanged: '未变化' };
    const markdownText = (value) => String(value ?? '').replace(/\r/g, '');
    const rows = filteredCompareRows();
    const entryCount = rows.reduce((total, { item }) => total
      + compareEntries(item, 'left').length + compareEntries(item, 'right').length, 0);
    const checklist = rows.flatMap(({ item }) => {
      const leftEntries = compareEntries(item, 'left');
      const rightEntries = compareEntries(item, 'right');
      const groupLines = [
        `## ${kindLabels[item.kind] || item.kind} · ${compareLevel(item)}`,
        '',
        `消息：${markdownText(item.normalized_message || item.message)}`,
        `次数：基准 ${formatCount(item.left_count)}，对比 ${formatCount(item.right_count)}`,
      ];
      const appendEntries = (label, entries) => {
        groupLines.push('', `**${label}**`);
        if (!entries.length) {
          groupLines.push('- [ ] 此侧没有对应日志');
          return;
        }
        for (const entry of entries) {
          groupLines.push(`- [ ] ${markdownText(entry.source || '未知来源')}:${entry.line_number ?? '未知行号'}`);
          groupLines.push(...markdownText(entry.raw || entry.message || '').split('\n').map((line) => `  > ${line}`));
        }
      };
      appendEntries('基准日志原文', leftEntries);
      appendEntries('对比日志原文', rightEntries);
      return [...groupLines, ''];
    });
    const markdown = [
      '# 日志对比',
      '',
      `- 基准日志：${elements.compareBaseline.value}`,
      `- 对比日志：${elements.compareCandidate.value}`,
      `- 归一化常见动态字段：${elements.compareNormalize.checked ? '开启' : '关闭'}`,
      `- 当前结果：${rows.length} 个消息组，包含 ${formatCount(entryCount)} 条原始日志`,
      '',
      ...checklist,
      '',
    ].join('\n');
    const url = URL.createObjectURL(new Blob([markdown], { type: 'text/markdown;charset=utf-8' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = 'logloom-compare.md';
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 0);
  }

  async function importCompareFile(event, target) {
    const file = event.target.files?.[0];
    if (!file) return;
    elements.compareStatus.classList.remove('error');
    elements.compareStatus.textContent = `正在导入 ${file.name}…`;
    try {
      const response = await api('/api/import', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: file.name, content: await file.text() }),
      });
      const meta = await api('/api/meta');
      renderMeta(meta);
      scheduleErrorTimelineReload();
      target.value = response.source;
      state.compareResults = [];
      state.compareExpanded.clear();
      elements.compareExport.disabled = true;
      elements.compareResults.innerHTML = '';
      elements.compareStatus.textContent = `已导入 ${response.source}（${formatCount(response.count)} 条日志），选择另一份日志后开始对比。`;
      if (state.view === 'compare') setView('compare');
      else await search();
    } catch (error) {
      elements.compareStatus.classList.add('error');
      elements.compareStatus.textContent = `导入失败：${error.message}`;
    } finally {
      event.target.value = '';
    }
  }

  async function jumpToCompareEntry(entry, fallbackSource) {
    window.clearTimeout(searchTimer);
    const version = ++state.requestVersion;
    elements.followLatest.checked = false;
    const params = new URLSearchParams({
      source: entry.source || fallbackSource || '',
      line_number: String(entry.line_number ?? ''),
    });
    elements.compareStatus.textContent = '正在定位原始日志行…';
    try {
      const response = await api(`/api/locate?${params}`);
      if (!response.entry) throw new Error('找不到对应日志行');
      if (version !== state.requestVersion) return;
      setView('logs');
      state.untimestampedOnly = false;
      renderTimelineControls();
      state.expanded.clear();
      state.expanded.add(number(response.entry.id));
      state.results = [response.entry];
      state.total = 1;
      state.offset = 1;
      state.resultsMatchFilters = false;
      state.searching = false;
      renderResults();
      const cardElement = elements.list.querySelector(`.log-card[data-id="${number(response.entry.id)}"]`);
      if (cardElement) cardElement.scrollIntoView({ behavior: 'smooth', block: 'center' });
      elements.indexStatus.textContent = `已定位到 ${response.entry.source || '日志'} 第 ${response.entry.line_number} 行。`;
    } catch (error) {
      elements.compareStatus.classList.add('error');
      elements.compareStatus.textContent = `原日志定位失败：${error.message}`;
    }
  }

  async function loadBookmarks() {
    const response = await api('/api/bookmarks');
    state.bookmarks = asArray(response.results ?? response.bookmarks ?? response).map(normalizeBookmark).filter(Boolean);
    state.bookmarksLoaded = true;
    const selectedSource = elements.bookmarkSource.value;
    const sources = [...new Set(state.bookmarks.map((bookmark) => bookmark.source).filter(Boolean))].sort();
    elements.bookmarkSource.innerHTML = '<option value="">全部文件</option>' + sources.map((name) => `<option value="${escapeHtml(name)}">${escapeHtml(name)}</option>`).join('');
    if (sources.includes(selectedSource)) elements.bookmarkSource.value = selectedSource;
    renderBookmarks();
    if (state.view === 'logs') renderResults();
    if (state.view === 'event-timeline') scheduleEventTimelineReload();
  }

  function eventTimelineParams() {
    const params = new URLSearchParams();
    params.set('window_seconds', elements.eventTimelineWindow.value.trim() || '5m');
    const query = elements.eventTimelineQuery.value.trim();
    const level = elements.eventTimelineLevel.value;
    const from = localTimeToUtc(elements.eventTimelineFrom.value);
    const to = localTimeToUtc(elements.eventTimelineTo.value, true);
    if (query) params.set('q', query);
    if (level) params.set('level', level);
    if (from) params.set('from', from);
    if (to) params.set('to', to);
    return params;
  }

  function errorTimelineParams() {
    const params = new URLSearchParams();
    params.set('window', elements.errorTimelineWindow.value.trim() || '5m');
    const from = localTimeToUtc(elements.errorTimelineFrom.value);
    const to = localTimeToUtc(elements.errorTimelineTo.value, true);
    if (from) params.set('from', from);
    if (to) params.set('to', to);
    return params;
  }

  function renderErrorTimelineRecord(record) {
    const source = String(record?.source || '未知来源');
    const lineNumber = record?.line_number ?? '';
    const timestamp = record?.timestamp === null || record?.timestamp === undefined
      ? '无可解析时间戳'
      : displayTimelineTime(record.timestamp);
    const level = String(record?.level || 'ERROR');
    return `<article class="error-timeline-record"><div class="error-timeline-record-location">${escapeHtml(source)}:${escapeHtml(lineNumber)} · ${escapeHtml(timestamp)} · ${escapeHtml(level)}</div><pre>${escapeHtml(record?.raw || '')}</pre><div class="error-timeline-record-actions"><button class="quiet-button" type="button" data-action="error-timeline-locate" data-source="${escapeHtml(source)}" data-line-number="${escapeHtml(lineNumber)}">定位日志</button></div></article>`;
  }

  function renderErrorTimeline(report) {
    const buckets = asArray(report?.buckets);
    const untimestampedRecords = asArray(report?.untimestamped_records);
    const matched = number(report?.matched_count);
    const untimestampedCount = number(report?.untimestamped_count);
    const timestampedCount = number(report?.timestamped_count);
    elements.errorTimelineStatus.classList.remove('error');
    elements.errorTimelineStatus.textContent = `${formatCount(matched)} 条错误日志 · ${formatCount(buckets.length)} 个时间桶 · 有时间戳 ${formatCount(timestampedCount)} 条${untimestampedCount ? ` · 无时间戳 ${formatCount(untimestampedCount)} 条` : ''} · 窗口 ${formatCount(report?.window_seconds)} 秒`;
    const timestampedCards = buckets.map((bucket) => {
      const bucketRecords = asArray(bucket.records);
      const start = displayTimelineTime(bucket.bucket_start);
      const end = displayTimelineTime(bucket.bucket_end);
      return `<article class="error-timeline-card"><header class="error-timeline-card-header"><h2>${escapeHtml(start)} – ${escapeHtml(end)}</h2><span class="error-timeline-count">${formatCount(bucket.count)} 条错误</span></header>${bucketRecords.map(renderErrorTimelineRecord).join('')}</article>`;
    }).join('');
    const untimestampedCard = untimestampedRecords.length
      ? `<article class="error-timeline-card undated"><header class="error-timeline-card-header"><h2>无可解析时间戳</h2><span class="error-timeline-count">${formatCount(untimestampedRecords.length)} 条错误</span></header>${untimestampedRecords.map(renderErrorTimelineRecord).join('')}</article>`
      : '';
    elements.errorTimelineBuckets.innerHTML = timestampedCards + untimestampedCard
      || '<div class="empty-state"><strong>没有匹配的错误日志</strong><span>调整时间窗口或时间范围后重试</span></div>';
    state.errorTimelineReport = report;
    state.errorTimelineDirty = false;
  }

  async function loadErrorTimeline() {
    const params = errorTimelineParams();
    const query = params.toString();
    const version = ++state.errorTimelineVersion;
    state.errorTimelineParams = query;
    elements.errorTimelineStatus.classList.remove('error');
    elements.errorTimelineStatus.textContent = '正在汇总错误日志…';
    elements.errorTimelineBuckets.setAttribute('aria-busy', 'true');
    try {
      const report = await api(`/api/error-timeline?${query}`);
      if (version !== state.errorTimelineVersion) return;
      if (state.tailPaused) {
        state.errorTimelineDirty = true;
        return;
      }
      renderErrorTimeline(report);
    } catch (error) {
      if (version !== state.errorTimelineVersion) return;
      elements.errorTimelineStatus.classList.add('error');
      elements.errorTimelineStatus.textContent = `错误时间线加载失败：${error.message}`;
      elements.errorTimelineBuckets.innerHTML = '<div class="empty-state"><strong>无法汇总错误时间线</strong><span>请检查筛选条件后重试</span></div>';
      state.errorTimelineReport = null;
    } finally {
      if (version === state.errorTimelineVersion) elements.errorTimelineBuckets.setAttribute('aria-busy', 'false');
    }
  }

  function scheduleErrorTimelineReload() {
    state.errorTimelineDirty = true;
    if (state.view !== 'error-timeline' || state.tailPaused) return;
    if (state.errorTimelineRefreshTimer) window.clearTimeout(state.errorTimelineRefreshTimer);
    state.errorTimelineRefreshTimer = window.setTimeout(() => {
      state.errorTimelineRefreshTimer = null;
      if (state.view === 'error-timeline' && !state.tailPaused) loadErrorTimeline();
    }, 160);
  }

  async function actOnErrorTimelineRecord(button) {
    await jumpToBookmark({
      source: button.dataset.source || '',
      line_number: number(button.dataset.lineNumber),
    });
  }

  function renderEventTimelineHit(hit, bookmarked = Boolean(hit?.bookmarked)) {
    const source = String(hit?.source || '未知来源');
    const lineNumber = hit?.line_number ?? '';
    const raw = hit?.raw || '';
    const location = `${source}:${lineNumber}`;
    return `<article class="event-timeline-hit"><div class="event-timeline-hit-location">${escapeHtml(location)}${hit?.timestamp ? ` · ${escapeHtml(hit.timestamp)}` : ''}${hit?.level ? ` · ${escapeHtml(hit.level)}` : ''}</div><pre>${escapeHtml(raw)}</pre><div class="event-timeline-hit-actions"><button class="quiet-button" type="button" data-action="event-timeline-jump" data-source="${escapeHtml(source)}" data-line-number="${escapeHtml(lineNumber)}">定位日志</button><button class="quiet-button${bookmarked ? ' bookmarked' : ''}" type="button" data-action="event-timeline-bookmark" data-source="${escapeHtml(source)}" data-line-number="${escapeHtml(lineNumber)}">${bookmarked ? '取消收藏' : '收藏日志'}</button></div></article>`;
  }

  function renderEventTimeline(report) {
    const events = asArray(report?.events);
    const untimestampedCount = number(report?.untimestamped_hit_count);
    const matched = number(report?.matched_count);
    elements.eventTimelineStatus.classList.remove('error');
    elements.eventTimelineStatus.textContent = `${formatCount(matched)} 条命中 · ${formatCount(events.length)} 个时间桶${untimestampedCount ? ` · ${formatCount(untimestampedCount)} 条无时间戳` : ''} · 窗口 ${formatCount(report?.window_seconds)} 秒`;
    const timestampedCards = events.map((item) => {
      const bookmarkedHits = asArray(item.bookmarked_hits);
      const sourceCounts = Object.entries(item.source_counts || {}).map(([source, count]) => `<span>${escapeHtml(source)} · ${formatCount(count)}</span>`).join('');
      const savedHits = bookmarkedHits.length
        ? `<details class="event-timeline-bookmarks"><summary>本窗口收藏 ${formatCount(bookmarkedHits.length)} 条</summary>${bookmarkedHits.map((hit) => renderEventTimelineHit({ ...hit, bookmarked: true }, true)).join('')}</details>`
        : '';
      return `<article class="event-timeline-card"><header class="event-timeline-card-header"><h2>${escapeHtml(item.first_time || displayTimelineTime(item.bucket_start))} – ${escapeHtml(item.last_time || displayTimelineTime(item.bucket_end))}</h2><span class="event-timeline-count">${formatCount(item.hit_count)} 条日志</span></header><p class="event-timeline-meta">${escapeHtml(displayTimelineTime(item.bucket_start))} – ${escapeHtml(displayTimelineTime(item.bucket_end))}</p><div class="event-timeline-source-counts">${sourceCounts}</div>${renderEventTimelineHit(item.representative_hit)}${savedHits}</article>`;
    }).join('');
    const untimestampedBookmarks = asArray(report?.untimestamped_bookmarked_hits);
    const untimestampedHits = asArray(report?.untimestamped_representative_hits);
    const untimestampedSources = Object.entries(report?.untimestamped_source_counts || {}).map(([source, count]) => `<span>${escapeHtml(source)} · ${formatCount(count)}</span>`).join('');
    const untimestampedCard = untimestampedCount
      ? `<article class="event-timeline-card undated"><header class="event-timeline-card-header"><h2>无可解析时间戳</h2><span class="event-timeline-count">${formatCount(untimestampedCount)} 条日志</span></header><div class="event-timeline-source-counts">${untimestampedSources}</div>${untimestampedHits.map((hit) => renderEventTimelineHit(hit)).join('')}${untimestampedBookmarks.length ? `<details class="event-timeline-bookmarks"><summary>无时间戳收藏 ${formatCount(untimestampedBookmarks.length)} 条</summary>${untimestampedBookmarks.map((hit) => renderEventTimelineHit({ ...hit, bookmarked: true }, true)).join('')}</details>` : ''}</article>`
      : '';
    elements.eventTimelineEvents.innerHTML = timestampedCards + untimestampedCard
      || '<div class="empty-state"><strong>没有匹配的事件</strong><span>调整关键词、级别或时间范围后重试</span></div>';
    elements.eventTimelineExportMarkdown.disabled = false;
    elements.eventTimelineExportJson.disabled = false;
    state.eventTimelineReport = report;
    state.eventTimelineHits = [...events.map((item) => item.representative_hit), ...events.flatMap((item) => asArray(item.bookmarked_hits)), ...untimestampedHits, ...untimestampedBookmarks];
    state.eventTimelineDirty = false;
  }

  async function loadEventTimeline() {
    const params = eventTimelineParams();
    const query = params.toString();
    const version = ++state.eventTimelineVersion;
    state.eventTimelineParams = query;
    state.eventTimelineLoading = true;
    elements.eventTimelineStatus.classList.remove('error');
    elements.eventTimelineStatus.textContent = '正在汇总事件…';
    elements.eventTimelineExportMarkdown.disabled = true;
    elements.eventTimelineExportJson.disabled = true;
    elements.eventTimelineEvents.setAttribute('aria-busy', 'true');
    try {
      const report = await api(`/api/event-timeline?${query}`);
      if (version !== state.eventTimelineVersion) return;
      renderEventTimeline(report);
    } catch (error) {
      if (version !== state.eventTimelineVersion) return;
      elements.eventTimelineStatus.classList.add('error');
      elements.eventTimelineStatus.textContent = `事件时间线加载失败：${error.message}`;
      elements.eventTimelineEvents.innerHTML = '<div class="empty-state"><strong>无法汇总事件时间线</strong><span>请检查筛选条件后重试</span></div>';
      elements.eventTimelineExportMarkdown.disabled = true;
      elements.eventTimelineExportJson.disabled = true;
      state.eventTimelineReport = null;
    } finally {
      if (version === state.eventTimelineVersion) {
        state.eventTimelineLoading = false;
        elements.eventTimelineEvents.setAttribute('aria-busy', 'false');
      }
    }
  }

  function scheduleEventTimelineReload() {
    state.eventTimelineDirty = true;
    if (state.view !== 'event-timeline' || state.tailPaused) return;
    if (state.eventTimelineRefreshTimer) window.clearTimeout(state.eventTimelineRefreshTimer);
    state.eventTimelineRefreshTimer = window.setTimeout(() => {
      state.eventTimelineRefreshTimer = null;
      if (state.view === 'event-timeline' && !state.tailPaused) loadEventTimeline();
    }, 160);
  }

  async function exportEventTimeline(format) {
    const params = new URLSearchParams(state.eventTimelineParams);
    params.set('format', format);
    try {
      const response = await fetch(`/api/event-timeline?${params}`, { headers: { Accept: format === 'markdown' ? 'text/markdown' : 'application/json' } });
      if (!response.ok) throw new Error((await response.text()) || `请求失败（${response.status}）`);
      const content = format === 'markdown' ? await response.text() : JSON.stringify(await response.json(), null, 2);
      const blob = new Blob([content], { type: format === 'markdown' ? 'text/markdown;charset=utf-8' : 'application/json;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = `logloom-event-timeline.${format === 'markdown' ? 'md' : 'json'}`;
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 0);
    } catch (error) {
      elements.eventTimelineStatus.classList.add('error');
      elements.eventTimelineStatus.textContent = `导出失败：${error.message}`;
    }
  }

  function timeWindowContextParams() {
    const from = localTimeToUtc(elements.timeWindowContextFrom.value);
    const to = localTimeToUtc(elements.timeWindowContextTo.value, true);
    const before = Number(elements.timeWindowContextBefore.value);
    const after = Number(elements.timeWindowContextAfter.value);
    if (!from || !to || !Number.isInteger(before) || before < 0 || !Number.isInteger(after) || after < 0) return null;
    return new URLSearchParams({ from, to, before: String(before), after: String(after) });
  }

  function renderTimeWindowContext(report, query) {
    const entries = asArray(report.entries);
    elements.timeWindowContextStatus.classList.remove('error');
    elements.timeWindowContextStatus.textContent = `${formatCount(report.matched_count)} 条命中 · ${formatCount(entries.length)} 条日志（含前后文） · 前文 ${formatCount(report.before)} 行 / 后文 ${formatCount(report.after)} 行`;
    elements.timeWindowContextEntries.innerHTML = entries.length
      ? entries.map((entry) => {
        const matched = Boolean(entry.matched);
        return `<article class="time-window-context-entry${matched ? ' matched' : ''}">
          <div class="time-window-context-entry-meta"><time>${escapeHtml(entry.timestamp || '未知时间')}</time><span>${escapeHtml(entry.source || '未知来源')} · 第 ${formatCount(entry.line_number)} 行</span><strong class="time-window-context-kind${matched ? ' matched' : ''}">${matched ? '命中' : '上下文'}</strong></div>
          <pre>${escapeHtml(entry.raw)}</pre>
        </article>`;
      }).join('')
      : '<div class="empty-state"><strong>时间范围内没有匹配记录</strong><span>可以调整起止时间后重试</span></div>';
    state.timeWindowContextReport = report;
    state.timeWindowContextParams = query;
    elements.timeWindowContextExport.disabled = false;
  }

  async function loadTimeWindowContext() {
    const params = timeWindowContextParams();
    if (!params) {
      elements.timeWindowContextStatus.classList.add('error');
      elements.timeWindowContextStatus.textContent = '请填写有效的起止时间与非负整数上下文行数。';
      return;
    }
    const query = params.toString();
    const version = ++state.timeWindowContextVersion;
    elements.timeWindowContextStatus.classList.remove('error');
    elements.timeWindowContextStatus.textContent = '正在读取时间窗口及来源行上下文…';
    elements.timeWindowContextEntries.setAttribute('aria-busy', 'true');
    elements.timeWindowContextExport.disabled = true;
    try {
      const report = await api(`/api/time-window-context?${query}`);
      if (version !== state.timeWindowContextVersion) return;
      renderTimeWindowContext(report, query);
    } catch (error) {
      if (version !== state.timeWindowContextVersion) return;
      elements.timeWindowContextStatus.classList.add('error');
      elements.timeWindowContextStatus.textContent = `时间窗口查询失败：${error.message}`;
      elements.timeWindowContextEntries.innerHTML = '<div class="empty-state"><strong>无法加载时间窗口上下文</strong><span>请检查时间范围后重试</span></div>';
      state.timeWindowContextReport = null;
      state.timeWindowContextParams = '';
    } finally {
      if (version === state.timeWindowContextVersion) elements.timeWindowContextEntries.setAttribute('aria-busy', 'false');
    }
  }

  async function exportTimeWindowContext() {
    if (!state.timeWindowContextParams) return;
    const params = new URLSearchParams(state.timeWindowContextParams);
    params.set('format', 'markdown');
    try {
      const response = await fetch(`/api/time-window-context?${params}`, { headers: { Accept: 'text/markdown' } });
      if (!response.ok) throw new Error((await response.text()) || `请求失败（${response.status}）`);
      const blob = new Blob([await response.text()], { type: 'text/markdown;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = 'logloom-time-window-context.md';
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 0);
    } catch (error) {
      elements.timeWindowContextStatus.classList.add('error');
      elements.timeWindowContextStatus.textContent = `导出失败：${error.message}`;
    }
  }

  function invalidateTimeWindowContext() {
    state.timeWindowContextVersion += 1;
    state.timeWindowContextReport = null;
    state.timeWindowContextParams = '';
    elements.timeWindowContextExport.disabled = true;
    elements.timeWindowContextEntries.innerHTML = '';
    elements.timeWindowContextEntries.setAttribute('aria-busy', 'false');
    elements.timeWindowContextStatus.classList.remove('error');
    elements.timeWindowContextStatus.textContent = '筛选条件已更改，请重新查询。';
  }

  async function actOnEventTimelineHit(button) {
    const hit = { source: button.dataset.source || '', line_number: number(button.dataset.lineNumber) };
    const response = await api(`/api/locate?${new URLSearchParams({ source: hit.source, line_number: String(hit.line_number) })}`);
    if (!response.entry) throw new Error('原始日志行已不可用');
    if (button.dataset.action === 'event-timeline-bookmark') await toggleBookmark(response.entry);
    else await jumpToBookmark({ source: hit.source, line_number: hit.line_number });
  }

  function setView(view) {
    state.view = view;
    updateFilteredExportButtons();
    const showBookmarks = view === 'bookmarks';
    const showCompare = view === 'compare';
    const showEventTimeline = view === 'event-timeline';
    const showErrorTimeline = view === 'error-timeline';
    const showTimeWindowContext = view === 'time-window-context';
    elements.searchPanel.hidden = showBookmarks || showCompare || showEventTimeline || showErrorTimeline || showTimeWindowContext;
    elements.timelinePanel.hidden = showBookmarks || showCompare || showEventTimeline || showErrorTimeline || showTimeWindowContext;
    elements.insightsPanel.hidden = showBookmarks || showCompare || showEventTimeline || showErrorTimeline || showTimeWindowContext;
    elements.resultsSection.hidden = showBookmarks || showCompare || showEventTimeline || showErrorTimeline || showTimeWindowContext;
    elements.eventTimelineView.hidden = !showEventTimeline;
    elements.errorTimelineView.hidden = !showErrorTimeline;
    elements.timeWindowContextView.hidden = !showTimeWindowContext;
    elements.bookmarksView.hidden = !showBookmarks;
    elements.compareView.hidden = !showCompare;
    elements.logsNav.classList.toggle('active', view === 'logs');
    elements.bookmarksNav.classList.toggle('active', showBookmarks);
    elements.compareNav.classList.toggle('active', showCompare);
    elements.eventTimelineNav.classList.toggle('active', showEventTimeline);
    elements.errorTimelineNav.classList.toggle('active', showErrorTimeline);
    elements.timeWindowContextNav.classList.toggle('active', showTimeWindowContext);
    elements.bookmarksButton.setAttribute('aria-pressed', String(showBookmarks));
    elements.compareButton.setAttribute('aria-pressed', String(showCompare));
    elements.eventTimelineButton.setAttribute('aria-pressed', String(showEventTimeline));
    elements.errorTimelineButton.setAttribute('aria-pressed', String(showErrorTimeline));
    const title = showBookmarks ? '排查线索' : showCompare ? '日志对比' : showEventTimeline ? '事件时间线' : showErrorTimeline ? '错误时间线' : showTimeWindowContext ? '时间窗口上下文' : '日志分析';
    document.querySelector('.breadcrumbs strong').textContent = title;
    document.querySelector('.page-heading h1').textContent = title;
    elements.subtitle.textContent = showBookmarks
      ? '集中回看收藏的日志行、备注和上下文'
      : showCompare
        ? '按规范化消息比较两份日志中的新增、消失和数量变化'
        : showEventTimeline
          ? '按固定时间窗口聚合日志命中，保留来源、行号与收藏线索'
          : showErrorTimeline
            ? '按固定时间窗口查看错误日志，并定位到原始来源与行号'
            : showTimeWindowContext
              ? '按绝对时间范围查找命中日志，并保留同一来源的前后文'
              : (state.meta?.sources?.length ? `已载入 ${formatCount(state.meta.count)} 条日志，覆盖 ${state.meta.sources.length} 个文件` : '搜索、筛选并追踪当前日志中的异常');
    const params = new URLSearchParams(window.location.search);
    params.delete('bookmarks');
    params.delete('compare');
    params.delete('event_timeline');
    params.delete('error_timeline');
    params.delete('time_window_context');
    if (showBookmarks) params.set('bookmarks', '1');
    if (showCompare) params.set('compare', '1');
    if (showEventTimeline) params.set('event_timeline', '1');
    if (showErrorTimeline) params.set('error_timeline', '1');
    if (showTimeWindowContext) params.set('time_window_context', '1');
    const query = params.toString();
    window.history.replaceState(null, '', `/${query ? `?${query}` : ''}`);
    if (showBookmarks) {
      if (state.bookmarksLoaded) renderBookmarks();
      else loadBookmarks().catch((error) => showError(`读取排查线索失败：${error.message}`));
    }
    if (showEventTimeline && !state.tailPaused && (state.eventTimelineDirty || !state.eventTimelineReport)) loadEventTimeline();
    if (showErrorTimeline && !state.tailPaused && (state.errorTimelineDirty || !state.errorTimelineReport)) loadErrorTimeline();
    if (showTimeWindowContext && !state.timeWindowContextReport && elements.timeWindowContextFrom.value && elements.timeWindowContextTo.value) loadTimeWindowContext();
  }

  async function changeBookmark(entry, note) {
    const body = JSON.stringify({ id: number(entry.id), note });
    const result = await api('/api/bookmarks', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body,
    });
    const saved = normalizeBookmark(result.bookmark ?? result);
    const existing = bookmarkFor(entry);
    state.bookmarks = state.bookmarks.filter((bookmark) => bookmark !== existing);
    state.bookmarks.unshift(saved || normalizeBookmark({ ...entry, note }));
    state.bookmarksLoaded = true;
    renderBookmarks();
    renderResults();
    scheduleEventTimelineReload();
  }

  async function removeBookmark(bookmark) {
    const params = new URLSearchParams({ id: bookmarkStableId(bookmark) });
    await api(`/api/bookmarks?${params}`, { method: 'DELETE' });
    state.bookmarks = state.bookmarks.filter((item) => bookmark !== item);
    renderBookmarks();
    renderResults();
    scheduleEventTimelineReload();
  }

  async function editBookmark(entry, existing) {
    const note = window.prompt('添加一句排查备注', existing?.note || '');
    if (note === null) return;
    await changeBookmark(entry, note.trim());
  }

  async function toggleBookmark(entry) {
    const existing = bookmarkFor(entry);
    if (existing) {
      await removeBookmark(existing);
      return;
    }
    await changeBookmark(entry, '');
  }

  async function jumpToBookmark(bookmark) {
    window.clearTimeout(searchTimer);
    const version = ++state.requestVersion;
    elements.followLatest.checked = false;
    const entry = await locateBookmark(bookmark);
    if (version !== state.requestVersion) return;
    setView('logs');
    state.untimestampedOnly = false;
    renderTimelineControls();
    state.expanded.add(number(entry.id));
    state.results = [entry];
    state.total = 1;
    state.offset = 1;
    state.resultsMatchFilters = false;
    state.searching = false;
    renderResults();
    const cardElement = elements.list.querySelector(`.log-card[data-id="${number(entry.id)}"]`);
    if (cardElement) {
      cardElement.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  }

  async function loadBookmarkContext(bookmark) {
    const key = bookmarkContextKey(bookmark);
    const version = (state.bookmarkContextVersions.get(key) || 0) + 1;
    state.bookmarkContextVersions.set(key, version);
    const range = contextRange(state.bookmarkContextRanges, key);
    const params = new URLSearchParams({
      source: bookmark.source || '',
      line_number: String(bookmark.line_number ?? ''),
      before: String(range.before),
      after: String(range.after),
    });
    try {
      const response = await api(`/api/context?${params}`);
      if (state.bookmarkContextVersions.get(key) !== version
        || !state.expandedBookmarkContexts.has(key)) return;
      state.bookmarkContexts.set(key, {
        before: range.before,
        after: range.after,
        lines: asArray(response.results),
      });
      const cardElement = elements.bookmarksList.querySelector(`.bookmark-card[data-id="${CSS.escape(key)}"]`);
      const content = cardElement?.querySelector('.context-content');
      if (content) content.innerHTML = renderContext(response.results, bookmark);
    } catch (error) {
      if (state.bookmarkContextVersions.get(key) !== version) return;
      const cardElement = elements.bookmarksList.querySelector(`.bookmark-card[data-id="${CSS.escape(key)}"]`);
      const content = cardElement?.querySelector('.context-content');
      if (content) content.innerHTML = `<div class="error-banner">上下文载入失败：${escapeHtml(error.message)}</div>`;
    }
  }

  function toggleBookmarkContext(bookmark) {
    const key = bookmarkContextKey(bookmark);
    if (state.expandedBookmarkContexts.has(key)) {
      state.expandedBookmarkContexts.delete(key);
      state.bookmarkContextVersions.set(key, (state.bookmarkContextVersions.get(key) || 0) + 1);
    } else {
      state.expandedBookmarkContexts.add(key);
    }
    renderBookmarks();
    if (state.expandedBookmarkContexts.has(key)) loadBookmarkContext(bookmark);
  }

  function expandBookmarkContext(bookmark) {
    const key = bookmarkContextKey(bookmark);
    state.bookmarkContextRanges.set(key, widerContext(contextRange(state.bookmarkContextRanges, key)));
    state.bookmarkContexts.delete(key);
    renderBookmarks();
    loadBookmarkContext(bookmark);
  }

  async function locateBookmark(bookmark) {
    const params = new URLSearchParams({ source: bookmark.source || '', line_number: String(bookmark.line_number ?? '') });
    const response = await api(`/api/locate?${params}`);
    if (!response.entry) throw new Error('原日志行已不可用');
    return response.entry;
  }

  async function search({ append = false } = {}) {
    const version = ++state.requestVersion;
    state.searching = true;
    if (!append) state.resultsMatchFilters = false;
    if (!append) state.emptyResultsMessage = '';
    updateFilteredExportButtons();
    if (!append) state.timelineVersion += 1;
    clearError();
    if (!append) {
      state.offset = 0;
      state.results = [];
      elements.list.setAttribute('aria-busy', 'true');
      elements.list.innerHTML = '<div class="loading-state"><span class="spinner"></span><span>正在搜索索引…</span></div>';
    }
    const params = queryParams();
    if (!append) {
      loadErrorGroups(params);
      loadFieldStats(params);
    }
    params.set('limit', String(PAGE_SIZE));
    params.set('offset', String(append ? state.offset : 0));
    try {
      const response = await api(`/api/search?${params}`);
      if (version !== state.requestVersion) return;
      const found = asArray(response.results);
      state.total = number(response.total);
      state.searching = false;
      state.resultsMatchFilters = true;
      if (append) state.results.push(...found);
      else state.results = found;
      state.offset = state.results.length;
      if (found.length) {
        const maxId = Math.max(...found.map((entry) => number(entry.id)));
        state.lastTailId = Math.max(state.lastTailId, maxId);
      }
      renderResults();
      elements.updatedAt.textContent = `更新于 ${new Date().toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', second: '2-digit' })}`;
      if (!append) {
        loadLevelInsights();
        loadTimeline();
      }
    } catch (error) {
      if (version !== state.requestVersion) return;
      state.searching = false;
      if (!append) state.resultsMatchFilters = false;
      updateFilteredExportButtons();
      elements.list.setAttribute('aria-busy', 'false');
      showError(`搜索失败：${error.message}`);
      elements.list.innerHTML = '<div class="empty-state"><strong>无法读取搜索结果</strong><span>请检查本地服务是否仍在运行，然后重试</span></div>';
    }
  }

  async function loadContext(entry, cardElement) {
    const id = number(entry.id);
    const version = (state.contextVersions.get(id) || 0) + 1;
    state.contextVersions.set(id, version);
    const range = contextRange(state.contextRanges, id);
    const target = cardElement.querySelector('.context-content');
    if (!target) return;
    const params = new URLSearchParams({ before: String(range.before), after: String(range.after) });
    try {
      const response = await api(`/api/context?id=${encodeURIComponent(entry.id)}&${params}`);
      if (!state.expanded.has(id) || state.contextVersions.get(id) !== version) return;
      updateResultWithoutScrollAnchoring(() => {
        target.innerHTML = renderResultContext(response, entry);
      });
    } catch (error) {
      if (state.contextVersions.get(id) !== version) return;
      updateResultWithoutScrollAnchoring(() => {
        target.innerHTML = `<div class="result-context-unavailable" role="status">上下文载入失败：${escapeHtml(error.message)}</div>`;
      });
    }
  }

  function renderEventNeighborLines(lines, event, before) {
    const boundary = before ? number(event.start_line) : number(event.end_line);
    const neighbors = asArray(lines).filter((line) => before
      ? number(line.line_number) < boundary
      : number(line.line_number) > boundary);
    if (!neighbors.length) {
      return `<div class="event-neighbor-empty">${before ? '没有更早的原始日志' : '没有更晚的原始日志'}</div>`;
    }
    return neighbors.map((line) => {
      const raw = line.raw ?? line.message ?? '';
      return `<div class="event-context-line"><span class="context-number">${escapeHtml(line.line_number ?? '')}</span><div class="event-context-content"><code>${escapeHtml(raw) || '&#8203;'}</code>${renderRequestContextLinks(line.fields, raw)}</div></div>`;
    }).join('');
  }

  async function loadEventNeighbors(entry, cardElement) {
    const id = number(entry.id);
    const version = (state.eventContextVersions.get(id) || 0) + 1;
    state.eventContextVersions.set(id, version);
    const event = entry.event;
    const source = event.source || entry.source || '';
    const requestNeighbors = async (lineNumber, before, after) => {
      const params = new URLSearchParams({
        source,
        line_number: String(lineNumber),
        before: String(before),
        after: String(after),
      });
      const response = await api(`/api/context?${params}`);
      return asArray(response.results);
    };
    const beforeTarget = cardElement.querySelector('.event-context-before');
    const afterTarget = cardElement.querySelector('.event-context-after');
    const [beforeResult, afterResult] = await Promise.allSettled([
      requestNeighbors(number(event.start_line), 5, 0),
      requestNeighbors(number(event.end_line), 0, 5),
    ]);
    if (!state.expanded.has(id) || state.eventContextVersions.get(id) !== version
      || !elements.list.contains(cardElement)) return;
    if (beforeTarget && beforeResult.status === 'fulfilled') {
      beforeTarget.innerHTML = renderEventNeighborLines(beforeResult.value, event, true);
    } else if (beforeTarget) {
      beforeTarget.innerHTML = `<div class="event-neighbor-error">载入失败：${escapeHtml(beforeResult.reason?.message || '请求异常')}</div>`;
    }
    if (afterTarget && afterResult.status === 'fulfilled') {
      afterTarget.innerHTML = renderEventNeighborLines(afterResult.value, event, false);
    } else if (afterTarget) {
      afterTarget.innerHTML = `<div class="event-neighbor-error">载入失败：${escapeHtml(afterResult.reason?.message || '请求异常')}</div>`;
    }
  }

  function expandContext(entry, cardElement) {
    const id = number(entry.id);
    state.contextRanges.set(id, widerContext(contextRange(state.contextRanges, id)));
    const toolbar = cardElement.querySelector('.context-toolbar');
    if (toolbar) toolbar.outerHTML = renderContextControls(contextRange(state.contextRanges, id), 'expand-context', `data-id="${id}"`);
    const target = cardElement.querySelector('.context-content');
    if (target) {
      updateResultWithoutScrollAnchoring(() => {
        target.innerHTML = '<div class="loading-state"><span class="spinner"></span><span>正在载入上下文…</span></div>';
      });
    }
    loadContext(entry, cardElement);
  }

  function toggleContext(entry, cardElement) {
    const id = number(entry.id);
    if (state.expanded.has(id)) {
      state.expanded.delete(id);
      state.contextVersions.set(id, (state.contextVersions.get(id) || 0) + 1);
      cardElement.classList.remove('expanded');
      cardElement.querySelector('.log-details')?.remove();
      const row = cardElement.querySelector('.log-row');
      row.setAttribute('aria-expanded', 'false');
      row.setAttribute('aria-label', `查看 ${entry.level || 'LOG'} 日志前后文`);
      const button = cardElement.querySelector('.expand-hint');
      button.setAttribute('aria-label', '查看前后文');
      button.querySelector('span').textContent = '查看前后文';
      return;
    }
    state.expanded.add(id);
    const row = cardElement.querySelector('.log-row');
    const button = cardElement.querySelector('.expand-hint');
    updateResultWithoutScrollAnchoring(() => {
      cardElement.classList.add('expanded');
      row.setAttribute('aria-expanded', 'true');
      row.setAttribute('aria-label', `收起 ${entry.level || 'LOG'} 日志前后文`);
      button.setAttribute('aria-label', '收起前后文');
      button.querySelector('span').textContent = '收起前后文';
      cardElement.insertAdjacentHTML('beforeend', renderResultDetails(entry));
    });
    loadContext(entry, cardElement);
  }

  function toggleEvent(entry, cardElement) {
    const id = number(entry.id);
    if (state.expanded.has(id)) {
      state.expanded.delete(id);
      state.eventContextVersions.set(id, (state.eventContextVersions.get(id) || 0) + 1);
      cardElement.classList.remove('expanded');
      cardElement.querySelector('.log-details')?.remove();
      const row = cardElement.querySelector('.log-row');
      row.setAttribute('aria-expanded', 'false');
      row.setAttribute('aria-label', `展开 ${entry.event.error_type || '异常堆栈'}，${entry.event.summary || '未命名异常'}`);
      const button = cardElement.querySelector('.expand-hint');
      button.setAttribute('aria-label', '展开堆栈');
      button.querySelector('span').textContent = '展开堆栈';
      return;
    }
    state.expanded.add(id);
    cardElement.outerHTML = eventCard(entry);
    const updatedCard = elements.list.querySelector(`.log-card[data-id="${id}"]`);
    loadEventNeighbors(entry, updatedCard);
  }

  function tailStatusMessage(tailers) {
    const messages = asArray(tailers).flatMap((tailer) => {
      const source = String(tailer.source || '日志文件');
      const status = String(tailer.event?.status || tailer.status || 'watching');
      if (status === 'missing') return [`${source} 暂时无法读取，文件恢复后会继续读取新增日志`];
      if (status === 'unreadable' || status === 'read_error') return [`${source} 暂时无法读取，恢复访问后会继续读取新增日志`];
      if (status === 'replaced') return [`${source} 已轮转，正在继续读取新文件`];
      if (status === 'truncated') return [`${source} 已截断，正在从文件开头继续读取`];
      return [];
    });
    return messages.join('；');
  }

  async function pollTail() {
    if (!state.tailing) return;
    let nextDelay = 1200;
    try {
      const filterVersion = state.requestVersion;
      const filters = queryParams();
      const params = new URLSearchParams({ after: String(state.lastTailId), limit: '250' });
      if (state.tailAckGeneration) params.set('ack_generation', String(state.tailAckGeneration));
      const response = await api(`/api/tail?${params}`);
      if (!state.tailing) return;
      const scanned = asArray(response.results);
      if (scanned.length) {
        scheduleEventTimelineReload();
        scheduleErrorTimelineReload();
      }
      const scanEnd = Number(response.next_after);
      nextDelay = response.has_more ? 20 : 1200;

      const tailers = asArray(response.tailers);
      state.tailAckGeneration = Math.max(
        state.tailAckGeneration,
        ...tailers.map((tailer) => number(tailer.event?.generation)),
      );
      const tailStatus = tailStatusMessage(tailers);
      if (tailStatus) {
        state.tailStatusMessage = tailStatus;
        state.tailStatusMessageUntil = Date.now() + 5000;
      } else if (Date.now() >= state.tailStatusMessageUntil
        && tailers.every((tailer) => String(tailer.status || 'watching') === 'watching')) {
        state.tailStatusMessage = '';
      }

      if (!scanned.length) {
        if (Number.isFinite(scanEnd)) state.lastTailId = Math.max(state.lastTailId, scanEnd);
      } else if (filterVersion === state.requestVersion) {
        const matchingParams = new URLSearchParams(filters);
        matchingParams.set('ids', scanned.map((entry) => String(entry.id)).join(','));
        matchingParams.set('limit', '1000');
        matchingParams.set('offset', '0');
        const matches = await api(`/api/search?${matchingParams}`);
        if (!state.tailing) return;
        const incoming = asArray(matches.results);
        if (filterVersion !== state.requestVersion) {
          nextDelay = 20;
          return;
        }
        if (Number.isFinite(scanEnd)) state.lastTailId = Math.max(state.lastTailId, scanEnd);
        else state.lastTailId = Math.max(state.lastTailId, ...scanned.map((entry) => number(entry.id)));
        let changed = { added: [], updated: [] };
        if (state.tailPaused) {
          queueTailEntries(incoming);
        } else {
          changed = appendTailEntries(incoming);
          if (changed.updated.length || changed.added.length) {
            state.resultsMatchFilters = true;
            updateFilteredExportButtons();
            renderResults();
            if (changed.added.length && elements.followLatest.checked) scrollToLatest();
          }
        }
        if (changed.added.length) {
          recordTailAdded(changed.added);
          loadLevelInsights();
        }
      }
      updateTailStatus();
      clearError();
    } catch (error) {
      elements.updatedAt.textContent = '跟随连接中断';
      showError(`实时跟随暂时无法读取新日志：${error.message}`);
    } finally {
      if (state.tailing) state.tailTimer = window.setTimeout(pollTail, nextDelay);
    }
  }

  function appendTailEntries(entries) {
    const added = [];
    const updated = [];
    for (const entry of entries) {
      const existingIndex = state.results.findIndex((current) => number(current.id) === number(entry.id));
      if (existingIndex < 0) {
        state.results.push(entry);
        state.total += 1;
        added.push(entry);
      } else if (entry.event) {
        state.results[existingIndex] = entry;
        updated.push(entry);
      }
    }
    state.results.sort((left, right) => number(left.id) - number(right.id));
    if (state.results.length > 200) state.results.splice(0, state.results.length - 200);
    return { added, updated };
  }

  function recordTailAdded(entries) {
    if (!entries.length) return;
    state.tailCount += entries.length;
    elements.tailNewCount.hidden = false;
    elements.tailNewCount.querySelector('strong').textContent = formatCount(state.tailCount);
    elements.updatedAt.textContent = `刚刚更新 · ${new Date().toLocaleTimeString('zh-CN')}`;
  }

  function queueTailEntries(entries) {
    const pendingById = new Map(state.tailPending.map((entry) => [number(entry.id), entry]));
    for (const entry of entries) pendingById.set(number(entry.id), entry);
    state.tailPending = [...pendingById.values()].sort((left, right) => number(left.id) - number(right.id));
  }

  function updateTailStatus() {
    const status = state.tailPaused
      ? `实时追踪已暂停，已缓存 ${formatCount(state.tailPending.length)} 条匹配日志`
      : state.tailStatusMessage || '正在跟随新增日志';
    elements.indexStatus.textContent = status;
  }

  function scrollToLatest() {
    elements.list.lastElementChild?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }

  function toggleTailPause() {
    if (!state.tailing) return;
    state.tailPaused = !state.tailPaused;
    elements.tailPause.textContent = state.tailPaused ? '继续' : '暂停';
    if (!state.tailPaused && state.tailPending.length) {
      const pending = state.tailPending;
      state.tailPending = [];
      const changed = appendTailEntries(pending);
      if (changed.added.length || changed.updated.length) {
        renderResults();
        loadLevelInsights();
        if (changed.added.length && elements.followLatest.checked) scrollToLatest();
      }
      recordTailAdded(changed.added);
    }
    if (!state.tailPaused && state.eventTimelineDirty) scheduleEventTimelineReload();
    if (!state.tailPaused && state.errorTimelineDirty) scheduleErrorTimelineReload();
    updateTailStatus();
  }

  function toggleTail() {
    state.tailing = !state.tailing;
    elements.tail.setAttribute('aria-pressed', String(state.tailing));
    elements.tail.querySelector('span:last-child').textContent = state.tailing ? '停止实时追踪' : '开始实时追踪';
    elements.insightsLive.hidden = !state.tailing;
    if (state.tailing) loadLevelInsights();
    if (state.tailTimer) window.clearTimeout(state.tailTimer);
    if (state.tailing) {
      state.tailPaused = false;
      state.tailPending = [];
      state.tailCount = 0;
      elements.tailPause.disabled = false;
      elements.tailPause.textContent = '暂停';
      elements.tailNewCount.hidden = false;
      elements.tailNewCount.querySelector('strong').textContent = '0';
      elements.indexStatus.textContent = '正在跟随新增日志';
      pollTail();
    } else {
      if (state.tailPaused && state.tailPending.length) {
        const pending = state.tailPending;
        state.tailPending = [];
        const changed = appendTailEntries(pending);
        if (changed.added.length || changed.updated.length) {
          renderResults();
          loadLevelInsights();
          if (changed.added.length && elements.followLatest.checked) scrollToLatest();
        }
        recordTailAdded(changed.added);
      }
      state.tailPaused = false;
      elements.tailPause.disabled = true;
      elements.tailPause.textContent = '暂停';
      elements.indexStatus.textContent = '实时追踪已停止';
      if (state.eventTimelineDirty) scheduleEventTimelineReload();
      if (state.errorTimelineDirty) scheduleErrorTimelineReload();
    }
  }

  function exportResults() {
    if (!window.confirm('下载的诊断摘录保留原始日志（日志原文），未自动脱敏，可能包含敏感信息（密码、令牌、个人信息或内部路径）。请在分享前人工检查并按需脱敏。是否继续下载？')) return;
    const params = queryParams();
    for (const [key, input] of [['before', elements.exportBefore], ['after', elements.exportAfter]]) {
      const max = Number(input.max);
      const value = Number(input.value);
      const lines = Number.isFinite(value) ? Math.floor(Math.min(max, Math.max(0, value))) : 0;
      input.value = String(lines);
      params.set(key, String(lines));
    }
    window.location.href = `/api/diagnostic-export?${params}`;
  }

  let searchTimer;
  function scheduleSearch() {
    window.clearTimeout(searchTimer);
    searchTimer = window.setTimeout(() => search(), 180);
  }

  function handleFilterChange() {
    invalidateErrorGroupContextReturn();
    clearTimelineSelection();
    state.resultsMatchFilters = false;
    updateFilteredExportButtons();
    scheduleSearch();
  }

  elements.searchForm.addEventListener('submit', (event) => {
    event.preventDefault();
    invalidateErrorGroupContextReturn();
    clearTimelineSelection();
    search();
  });
  elements.requestTrailForm.addEventListener('submit', (event) => {
    event.preventDefault();
    loadRequestTrail(undefined, { kind: elements.requestTrailKind.value });
  });
  elements.requestTrailExport.addEventListener('click', exportRequestTrail);
  elements.requestContextView.addEventListener('click', (event) => {
    if (event.target.closest('[data-testid="request-context-return"]')) returnFromRequestContext();
    if (event.target.closest('[data-testid="request-context-download"]')) exportRequestContext(state.requestContext);
  });
  document.addEventListener('click', (event) => {
    const contextLink = event.target.closest('[data-testid="request-context-link"]');
    if (contextLink) {
      event.preventDefault();
      event.stopPropagation();
      openRequestContext(contextLink.dataset.requestContextId, contextLink.dataset.requestContextKind);
      return;
    }
    const link = event.target.closest('.request-trail-link');
    if (!link) return;
    event.preventDefault();
    event.stopPropagation();
    loadRequestTrail(link.dataset.requestTrail, { usePattern: false, kind: link.dataset.requestTrailKind, field: '' });
  }, true);
  elements.requestTrailEvents.addEventListener('click', (event) => {
    const button = event.target.closest('.request-trail-jump');
    if (!button) return;
    event.preventDefault();
    jumpToRequestTrailEvent(button);
  });
  for (const input of [elements.query, elements.level, elements.from, elements.to, elements.field, elements.value]) {
    input.addEventListener(input === elements.query || input === elements.field || input === elements.value ? 'input' : 'change', handleFilterChange);
    if (input === elements.field || input === elements.value) input.addEventListener('change', handleFilterChange);
  }
  elements.source.addEventListener('change', handleFilterChange);
  elements.source.addEventListener('change', loadExceptionSummaries);
  elements.exceptionSummaryList.addEventListener('click', (event) => {
    const button = event.target.closest('[data-exception-summary]');
    if (!button) return;
    const summary = button.dataset.exceptionSummary;
    setExceptionSummary(summary === state.exceptionSummary ? '' : summary);
  });
  elements.clearExceptionFilter.addEventListener('click', () => setExceptionSummary(''));
  elements.errorGroupList.addEventListener('click', (event) => {
    const contextButton = event.target.closest('[data-error-group-context]');
    if (contextButton) {
      const group = state.errorGroups[number(contextButton.dataset.errorGroupContext)];
      const entry = asArray(group?.entries)[number(contextButton.dataset.errorGroupEntry)];
      const targetGroupKey = contextButton.closest('.error-group-card')
        ?.querySelector('[data-error-group-toggle]')?.dataset.errorGroupToggle;
      if (entry) openErrorGroupContext(entry, 'groups', targetGroupKey);
      return;
    }
    const toggleButton = event.target.closest('[data-error-group-toggle]');
    if (toggleButton) {
      const groupKey = toggleButton.dataset.errorGroupToggle;
      if (state.expandedErrorGroups.has(groupKey)) state.expandedErrorGroups.delete(groupKey);
      else state.expandedErrorGroups.add(groupKey);
      renderErrorGroups();
      return;
    }
    const filterButton = event.target.closest('[data-error-group-filter]');
    if (!filterButton) return;
    const group = {
      level: filterButton.dataset.errorGroupLevel,
      message: filterButton.dataset.errorGroupMessage || '',
    };
    setErrorGroup(
      group.level === state.errorGroup?.level && group.message === state.errorGroup?.message ? null : group,
    );
  });
  elements.errorMessageRankingList.addEventListener('click', (event) => {
    const contextButton = event.target.closest('[data-error-message-ranking-context]');
    if (contextButton) {
      const ranking = state.errorMessageRankings[number(contextButton.dataset.errorMessageRankingContext)];
      const entry = asArray(ranking?.entries)[number(contextButton.dataset.errorMessageRankingEntry)];
      const targetKey = contextButton.closest('.error-message-ranking-card')
        ?.querySelector('[data-error-message-ranking-toggle]')?.dataset.errorMessageRankingToggle;
      if (entry) openErrorGroupContext(entry, 'rankings', targetKey);
      return;
    }
    const toggleButton = event.target.closest('[data-error-message-ranking-toggle]');
    if (!toggleButton) return;
    const message = toggleButton.dataset.errorMessageRankingToggle;
    if (state.expandedErrorMessageRankings.has(message)) state.expandedErrorMessageRankings.delete(message);
    else state.expandedErrorMessageRankings.add(message);
    renderErrorMessageRankings();
  });
  elements.fieldStatsValues.addEventListener('click', (event) => {
    const button = event.target.closest('[data-field-stat-value]');
    if (!button) return;
    invalidateErrorGroupContextReturn();
    elements.field.value = elements.field.value.trim();
    elements.value.value = button.dataset.fieldStatValue;
    clearTimelineSelection();
    search();
  });
  elements.fieldStatsExportJson.addEventListener('click', () => exportFieldStats('json'));
  elements.fieldStatsExportCsv.addEventListener('click', () => exportFieldStats('csv'));
  elements.errorGroupContext.addEventListener('click', (event) => {
    if (event.target.closest('[data-error-group-context-back]')) closeErrorGroupContext();
  });
  elements.clearErrorGroupFilter.addEventListener('click', () => setErrorGroup(null));
  elements.errorGroupForm.addEventListener('submit', applyErrorGroupFilters);
  elements.errorGroupReset.addEventListener('click', resetErrorGroupFilters);
  elements.errorGroupFrom.addEventListener('input', () => elements.errorGroupTo.setCustomValidity(''));
  elements.errorGroupTo.addEventListener('input', () => elements.errorGroupTo.setCustomValidity(''));
  elements.errorGroupExportJson.addEventListener('click', () => exportErrorGroups('json'));
  elements.errorGroupExportHtml.addEventListener('click', () => exportErrorGroups('html'));
  elements.errorWindowCompareForm.addEventListener('submit', compareErrorWindows);
  elements.errorWindowCompareResults.addEventListener('click', (event) => {
    const toggleButton = event.target.closest('[data-error-window-toggle]');
    if (!toggleButton) return;
    const rowIndex = number(toggleButton.dataset.errorWindowToggle);
    if (state.expandedErrorWindowRows.has(rowIndex)) state.expandedErrorWindowRows.delete(rowIndex);
    else state.expandedErrorWindowRows.add(rowIndex);
    if (state.errorWindowCompareReport) renderErrorWindowComparison(state.errorWindowCompareReport);
  });
  elements.followLatest.addEventListener('change', () => {
    if (elements.followLatest.checked && state.tailing && !state.tailPaused) scrollToLatest();
  });
  elements.reset.addEventListener('click', () => {
    invalidateErrorGroupContextReturn();
    elements.searchForm.reset();
    state.untimestampedOnly = false;
    renderTimelineControls();
    setExceptionSummary('', { runSearch: false });
    clearTimelineSelection({ clearRange: true });
    elements.timelineStatus.textContent = '已清除时间范围。';
    search();
  });
  elements.timelineChart.addEventListener('click', (event) => {
    const button = event.target.closest('.timeline-bucket');
    if (!button) return;
    const bucket = state.timelineBuckets.find((item) => number(item.index) === number(button.dataset.index));
    selectTimelineBucket(bucket).catch((error) => showError(`筛选时间段失败：${error.message}`));
  });
  elements.timelineGranularity.addEventListener('change', () => {
    if (state.timelineSelection) {
      clearTimelineSelection({ restoreRange: true });
      search();
    } else {
      loadTimeline();
    }
  });
  elements.timelineUntimestamped.addEventListener('click', () => {
    invalidateErrorGroupContextReturn();
    state.untimestampedOnly = !state.untimestampedOnly;
    if (state.untimestampedOnly) clearTimelineSelection({ clearRange: true });
    renderTimelineControls();
    search();
  });
  elements.timelineReset.addEventListener('click', () => {
    clearTimelineSelection({ restoreRange: true });
    elements.timelineStatus.textContent = '已取消时间桶筛选，恢复原时间范围。';
    search();
  });
  elements.levelCounts.addEventListener('click', (event) => {
    const button = event.target.closest('[data-insight-level]');
    if (!button) return;
    selectLevelInsight(button.dataset.insightLevel, button.dataset.firstId)
      .catch((error) => showError(`筛选日志级别失败：${error.message}`));
  });
  elements.levelPeaks.addEventListener('click', (event) => {
    const button = event.target.closest('[data-insight-peak]');
    if (!button) return;
    const peak = state.levelInsights?.peaks?.[number(button.dataset.insightPeak)];
    selectPeakInsight(peak).catch((error) => showError(`打开时间段峰值失败：${error.message}`));
  });
  elements.export.addEventListener('click', exportResults);
  elements.exportJsonl.addEventListener('click', () => exportFilteredResults('jsonl'));
  elements.exportCsv.addEventListener('click', () => exportFilteredResults('csv'));
  elements.tail.addEventListener('click', toggleTail);
  elements.tailPause.addEventListener('click', toggleTailPause);
  elements.more.addEventListener('click', () => search({ append: true }));
  elements.clearRecent.addEventListener('click', () => {
    try { localStorage.removeItem(RECENT_KEY); } catch { /* Storage can be unavailable. */ }
    renderRecent();
  });
  elements.keywords.addEventListener('click', (event) => {
    const button = event.target.closest('[data-keyword]');
    if (!button) return;
    invalidateErrorGroupContextReturn();
    elements.query.value = button.dataset.keyword;
    clearTimelineSelection();
    search();
  });
  elements.list.addEventListener('click', (event) => {
    const actionButton = event.target.closest('[data-action]');
    if (actionButton) {
      event.preventDefault();
      event.stopPropagation();
      const cardElement = actionButton.closest('.log-card');
      const entry = state.results.find((item) => number(item.id) === number(actionButton.dataset.id));
      if (actionButton.dataset.action === 'expand-context' && cardElement && entry) {
        expandContext(entry, cardElement);
        return;
      }
      if (!entry) return;
      clearError();
      const action = actionButton.dataset.action === 'bookmark'
        ? toggleBookmark(entry)
        : actionButton.dataset.action === 'note'
          ? editBookmark(entry, bookmarkFor(entry))
          : Promise.resolve();
      action.catch((error) => showError(`保存排查线索失败：${error.message}`));
      return;
    }
    const cardElement = event.target.closest('.log-card');
    if (!cardElement || !event.target.closest('.log-row')) return;
    const entry = state.results.find((item) => number(item.id) === number(cardElement.dataset.id));
    if (entry) (entry.event ? toggleEvent : toggleContext)(entry, cardElement);
  });
  elements.bookmarksButton.addEventListener('click', () => setView('bookmarks'));
  elements.compareButton.addEventListener('click', () => setView('compare'));
  elements.compareNav.addEventListener('click', () => setView('compare'));
  elements.bookmarksNav.addEventListener('click', () => setView('bookmarks'));
  elements.logsNav.addEventListener('click', () => setView('logs'));
  elements.eventTimelineNav.addEventListener('click', () => setView('event-timeline'));
  elements.eventTimelineButton.addEventListener('click', () => setView('event-timeline'));
  elements.eventTimelineForm.addEventListener('submit', (event) => {
    event.preventDefault();
    state.eventTimelineDirty = true;
    if (!state.tailPaused) loadEventTimeline();
  });
  elements.eventTimelineReset.addEventListener('click', () => {
    elements.eventTimelineQuery.value = '';
    elements.eventTimelineWindow.value = '5m';
    elements.eventTimelineLevel.value = '';
    elements.eventTimelineFrom.value = '';
    elements.eventTimelineTo.value = '';
    state.eventTimelineDirty = true;
    if (!state.tailPaused) loadEventTimeline();
  });
  elements.eventTimelineExportMarkdown.addEventListener('click', () => exportEventTimeline('markdown'));
  elements.eventTimelineExportJson.addEventListener('click', () => exportEventTimeline('json'));
  elements.eventTimelineEvents.addEventListener('click', (event) => {
    const button = event.target.closest('[data-action^="event-timeline-"]');
    if (!button) return;
    actOnEventTimelineHit(button).catch((error) => {
      elements.eventTimelineStatus.classList.add('error');
      elements.eventTimelineStatus.textContent = `日志操作失败：${error.message}`;
    });
  });
  elements.errorTimelineNav.addEventListener('click', () => setView('error-timeline'));
  elements.errorTimelineButton.addEventListener('click', () => setView('error-timeline'));
  elements.errorTimelineForm.addEventListener('submit', (event) => {
    event.preventDefault();
    state.errorTimelineDirty = true;
    if (!state.tailPaused) loadErrorTimeline();
  });
  elements.errorTimelineReset.addEventListener('click', () => {
    elements.errorTimelineWindow.value = '5m';
    elements.errorTimelineFrom.value = '';
    elements.errorTimelineTo.value = '';
    state.errorTimelineDirty = true;
    if (!state.tailPaused) loadErrorTimeline();
  });
  elements.errorTimelineBuckets.addEventListener('click', (event) => {
    const button = event.target.closest('[data-action="error-timeline-locate"]');
    if (!button) return;
    actOnErrorTimelineRecord(button).catch((error) => {
      elements.errorTimelineStatus.classList.add('error');
      elements.errorTimelineStatus.textContent = `日志定位失败：${error.message}`;
    });
  });
  elements.timeWindowContextNav.addEventListener('click', () => setView('time-window-context'));
  elements.timeWindowContextForm.addEventListener('submit', (event) => {
    event.preventDefault();
    loadTimeWindowContext();
  });
  elements.timeWindowContextForm.addEventListener('input', invalidateTimeWindowContext);
  elements.timeWindowContextReset.addEventListener('click', () => {
    elements.timeWindowContextFrom.value = '';
    elements.timeWindowContextTo.value = '';
    elements.timeWindowContextBefore.value = '5';
    elements.timeWindowContextAfter.value = '5';
    invalidateTimeWindowContext();
    elements.timeWindowContextStatus.textContent = '选择起止时间，查看命中日志及其来源文件上下文。';
  });
  elements.timeWindowContextExport.addEventListener('click', exportTimeWindowContext);
  elements.compareRun.addEventListener('click', runCompare);
  elements.compareKindFilter.addEventListener('change', renderCompare);
  elements.compareLevelFilter.addEventListener('change', renderCompare);
  elements.compareExport.addEventListener('click', exportCompareMarkdown);
  elements.compareNormalize.addEventListener('change', () => {
    if (state.compareResults.length) {
      elements.compareExport.disabled = true;
      elements.compareStatus.textContent = '归一化选项已更新，请重新比较以应用。';
    }
  });
  elements.compareBaselineFile.addEventListener('change', (event) => importCompareFile(event, elements.compareBaseline));
  elements.compareCandidateFile.addEventListener('change', (event) => importCompareFile(event, elements.compareCandidate));
  for (const select of [elements.compareBaseline, elements.compareCandidate]) {
    select.addEventListener('change', () => {
      state.compareResults = [];
      state.compareExpanded.clear();
      elements.compareExport.disabled = true;
      elements.compareResults.innerHTML = '';
      elements.compareStatus.classList.remove('error');
      elements.compareStatus.textContent = '来源已更新，开始对比后查看差异摘要。';
    });
  }
  elements.compareResults.addEventListener('click', (event) => {
    const button = event.target.closest('[data-action]');
    if (!button) return;
    const item = state.compareResults[number(button.dataset.index)];
    if (!item) return;
    if (button.dataset.action === 'toggle-diff') {
      const index = number(button.dataset.index);
      if (state.compareExpanded.has(index)) state.compareExpanded.delete(index);
      else state.compareExpanded.add(index);
      renderCompare();
    } else if (button.dataset.action === 'diff-search') {
      const side = button.dataset.side;
      const entry = compareEntries(item, side)[number(button.dataset.entryIndex)];
      if (entry) {
        const source = side === 'left' ? elements.compareBaseline.value : elements.compareCandidate.value;
        jumpToCompareEntry(entry, source);
      }
    }
  });
  elements.bookmarkQuery.addEventListener('input', renderBookmarks);
  elements.bookmarkSource.addEventListener('change', renderBookmarks);
  elements.bookmarkLevel.addEventListener('change', renderBookmarks);
  elements.bookmarksExport.addEventListener('click', exportBookmarksJson);
  elements.bookmarkReset.addEventListener('click', () => {
    elements.bookmarkQuery.value = '';
    elements.bookmarkSource.value = '';
    elements.bookmarkLevel.value = '';
    renderBookmarks();
  });
  elements.bookmarksList.addEventListener('click', async (event) => {
    const actionButton = event.target.closest('[data-action]');
    const cardElement = actionButton?.closest('.bookmark-card');
    if (!actionButton || !cardElement) return;
    event.preventDefault();
    const bookmark = state.bookmarks.find((item) => item.source === cardElement.dataset.source
      && number(item.line_number) === number(cardElement.dataset.line));
    if (!bookmark) return;
    clearError();
    try {
      if (actionButton.dataset.action === 'toggle-bookmark-context') {
        toggleBookmarkContext(bookmark);
      } else if (actionButton.dataset.action === 'expand-bookmark-context') {
        expandBookmarkContext(bookmark);
      } else if (actionButton.dataset.action === 'jump') {
        await jumpToBookmark(bookmark);
      } else if (actionButton.dataset.action === 'note') {
        const entry = await locateBookmark(bookmark);
        await editBookmark(entry, bookmark);
      } else if (actionButton.dataset.action === 'remove') {
        await removeBookmark(bookmark);
      }
    } catch (error) {
      showError(`处理排查线索失败：${error.message}`);
    }
  });
  elements.list.addEventListener('keydown', (event) => {
    if (!['Enter', ' '].includes(event.key) || !event.target.classList.contains('log-row')) return;
    event.preventDefault();
    const cardElement = event.target.closest('.log-card');
    const entry = state.results.find((item) => number(item.id) === number(cardElement.dataset.id));
    if (entry) (entry.event ? toggleEvent : toggleContext)(entry, cardElement);
  });
  document.addEventListener('keydown', (event) => {
    if (event.key === '/' && !['INPUT', 'TEXTAREA', 'SELECT'].includes(document.activeElement.tagName)) {
      event.preventDefault();
      elements.query.focus();
    }
    if (event.key === 'Escape' && document.activeElement === elements.query) {
      invalidateErrorGroupContextReturn();
      elements.query.value = '';
      clearTimelineSelection();
      search();
    }
  });

  async function start() {
    renderRecent();
    elements.errorGroupService.value = state.errorGroupFilters.service;
    selectOption(elements.errorGroupLevel, state.errorGroupFilters.level, state.errorGroupFilters.level);
    elements.errorGroupFrom.value = savedTimeInputValue(state.errorGroupFilters.from);
    elements.errorGroupTo.value = savedTimeInputValue(state.errorGroupFilters.to);
    renderErrorGroupFilterSummary();
    try {
      const meta = await api('/api/meta');
      renderMeta(meta);
      if (state.errorGroup) setErrorGroup(state.errorGroup, { runSearch: false });
      loadExceptionSummaries();
      loadSavedSearches().catch((error) => {
        elements.savedSearchList.innerHTML = '<span class="saved-search-empty">暂时无法读取已保存的搜索</span>';
        setSavedSearchStatus(`读取失败：${error.message}`, true);
      });
      await search();
      if (startOnBookmarks) {
        setView('bookmarks');
      } else if (startOnCompare) {
        setView('compare');
        await loadBookmarks().catch((error) => showError(`读取排查线索失败：${error.message}`));
      } else if (startOnEventTimeline) {
        await loadBookmarks().catch((error) => showError(`读取排查线索失败：${error.message}`));
        setView('event-timeline');
      } else if (startOnErrorTimeline) {
        await loadBookmarks().catch((error) => showError(`读取排查线索失败：${error.message}`));
        setView('error-timeline');
      } else if (startOnTimeWindowContext) {
        await loadBookmarks().catch((error) => showError(`读取排查线索失败：${error.message}`));
        setView('time-window-context');
      } else {
        await loadBookmarks().catch((error) => showError(`读取排查线索失败：${error.message}`));
      }
      if (startFollowing) {
        elements.followLatest.checked = true;
        toggleTail();
      }
    } catch (error) {
      elements.list.setAttribute('aria-busy', 'false');
      elements.list.innerHTML = '<div class="empty-state"><strong>无法连接到日志服务</strong><span>请确认 Logloom 本地服务正在运行</span></div>';
      showError(`工作台初始化失败：${error.message}`);
      elements.updatedAt.textContent = '连接失败';
    }
  }

  start();
})();
