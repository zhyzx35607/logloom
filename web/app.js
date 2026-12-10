(() => {
  const PAGE_SIZE = 50;
  const RECENT_KEY = 'logloom:recent';
  const startFollowing = new URLSearchParams(window.location.search).get('follow') === '1';
  const state = {
    meta: null,
    results: [],
    total: 0,
    offset: 0,
    expanded: new Set(),
    tailing: false,
    tailPaused: false,
    tailPending: [],
    tailCount: 0,
    tailTimer: null,
    lastTailId: -1,
    requestVersion: 0,
  };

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
    reset: document.querySelector('#reset-button'),
    export: document.querySelector('#export-button'),
    tail: document.querySelector('#tail-button'),
    tailPause: document.querySelector('#tail-pause-button'),
    followLatest: document.querySelector('#follow-latest'),
    tailNewCount: document.querySelector('#tail-new-count'),
    source: document.querySelector('#source-filter'),
    count: document.querySelector('#result-count'),
    resultCaption: document.querySelector('#result-caption'),
    range: document.querySelector('#result-range'),
    list: document.querySelector('#results-list'),
    more: document.querySelector('#load-more'),
    error: document.querySelector('#error-banner'),
    indexStatus: document.querySelector('#index-status'),
  };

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

  async function api(path) {
    const response = await fetch(path, { headers: { Accept: 'application/json' } });
    if (!response.ok) {
      const body = await response.text();
      throw new Error(body || `请求失败（${response.status}）`);
    }
    return response.json();
  }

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

  function queryParams() {
    const params = new URLSearchParams();
    const values = {
      q: elements.query.value.trim(),
      level: elements.level.value,
      from: elements.from.value,
      to: elements.to.value,
      field: elements.field.value.trim(),
      value: elements.value.value.trim(),
      source: elements.source.value,
    };
    for (const [key, value] of Object.entries(values)) {
      if (value) params.set(key, value);
    }
    return params;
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

  function renderContext(context, entry) {
    const lines = asArray(context);
    if (!lines.length) {
      return `<div class="context-line current"><span class="context-number">${escapeHtml(entry.line_number ?? '')}</span><span class="context-raw">${escapeHtml(entry.raw || entry.message || '')}</span></div>`;
    }
    return lines.map((line) => {
      const current = number(line.id) === number(entry.id) || line.current === true;
      return `<div class="context-line${current ? ' current' : ''}"><span class="context-number">${escapeHtml(line.line_number ?? '')}</span><span class="context-raw">${escapeHtml(line.raw || line.message || '')}</span></div>`;
    }).join('');
  }

  function card(entry) {
    const expanded = state.expanded.has(number(entry.id));
    const level = entry.level || 'LOG';
    const rawMessage = entry.message || entry.raw || '';
    return `<article class="log-card${expanded ? ' expanded' : ''}" data-id="${number(entry.id)}">
      <div class="log-row" role="button" tabindex="0" aria-expanded="${expanded}" aria-label="展开 ${escapeHtml(level)} 日志上下文">
        <span class="level-badge ${levelClass(level)}">${escapeHtml(level)}</span>
        <div class="log-content"><div class="log-message">${highlight(rawMessage, elements.query.value.trim())}</div>
          <div class="log-subline"><span class="log-time">${escapeHtml(formatTimestamp(entry.timestamp))}</span><span class="source-separator">·</span><span class="log-source" title="${escapeHtml(entry.source || '')}">${escapeHtml(entry.source || '日志')}</span><span class="log-line">#${escapeHtml(entry.line_number ?? '')}</span></div>
        </div>
        <button class="expand-hint" type="button" aria-label="${expanded ? '收起' : '展开'}上下文"><span>${expanded ? '收起' : '查看上下文'}</span><span class="chevron">⌄</span></button>
      </div>
      ${expanded ? `<div class="log-details"><div class="context-label">前后日志上下文</div><div class="context-content"><div class="loading-state"><span class="spinner"></span><span>正在载入上下文…</span></div></div>${renderFields(entry.fields)}</div>` : ''}
    </article>`;
  }

  function renderResults(append = false) {
    const results = state.results;
    elements.count.textContent = formatCount(state.total);
    elements.resultCaption.textContent = '条匹配日志';
    elements.range.textContent = results.length
      ? `显示 ${formatCount(1)}–${formatCount(results.length)} 条`
      : '没有匹配项';
    elements.more.hidden = results.length >= state.total || state.total === 0;
    elements.list.setAttribute('aria-busy', 'false');
    if (!results.length) {
      elements.list.innerHTML = `<div class="empty-state"><strong>${state.meta?.count ? '没有找到匹配的日志' : '当前没有日志内容'}</strong><span>${state.meta?.count ? '尝试调整搜索词或筛选条件' : '向命令输入日志文件或通过 stdin 传入内容'}</span></div>`;
      return;
    }
    const html = results.map(card).join('');
    if (append) elements.list.insertAdjacentHTML('beforeend', html);
    else elements.list.innerHTML = html;
  }

  async function search({ append = false } = {}) {
    const version = ++state.requestVersion;
    clearError();
    if (!append) {
      state.offset = 0;
      state.results = [];
      elements.list.setAttribute('aria-busy', 'true');
      elements.list.innerHTML = '<div class="loading-state"><span class="spinner"></span><span>正在搜索索引…</span></div>';
    }
    const params = queryParams();
    params.set('limit', String(PAGE_SIZE));
    params.set('offset', String(append ? state.offset : 0));
    try {
      const response = await api(`/api/search?${params}`);
      if (version !== state.requestVersion) return;
      const found = asArray(response.results);
      state.total = number(response.total);
      if (append) state.results.push(...found);
      else state.results = found;
      state.offset = state.results.length;
      if (found.length) {
        const maxId = Math.max(...found.map((entry) => number(entry.id)));
        state.lastTailId = Math.max(state.lastTailId, maxId);
      }
      renderResults();
      elements.updatedAt.textContent = `更新于 ${new Date().toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', second: '2-digit' })}`;
    } catch (error) {
      if (version !== state.requestVersion) return;
      elements.list.setAttribute('aria-busy', 'false');
      showError(`搜索失败：${error.message}`);
      elements.list.innerHTML = '<div class="empty-state"><strong>无法读取搜索结果</strong><span>请检查本地服务是否仍在运行，然后重试</span></div>';
    }
  }

  async function loadContext(entry, cardElement) {
    const target = cardElement.querySelector('.context-content');
    if (!target) return;
    const params = new URLSearchParams({ id: String(entry.id), before: '5', after: '5' });
    try {
      const response = await api(`/api/context?${params}`);
      if (!state.expanded.has(number(entry.id))) return;
      target.innerHTML = renderContext(response.results, entry);
    } catch (error) {
      target.innerHTML = `<div class="error-banner">上下文载入失败：${escapeHtml(error.message)}</div>${renderContext([], entry)}`;
    }
  }

  function toggleContext(entry, cardElement) {
    const id = number(entry.id);
    if (state.expanded.has(id)) {
      state.expanded.delete(id);
      cardElement.classList.remove('expanded');
      cardElement.querySelector('.log-details')?.remove();
      const row = cardElement.querySelector('.log-row');
      row.setAttribute('aria-expanded', 'false');
      const button = cardElement.querySelector('.expand-hint');
      button.setAttribute('aria-label', '展开上下文');
      button.querySelector('span').textContent = '查看上下文';
      return;
    }
    state.expanded.add(id);
    cardElement.outerHTML = card(entry);
    const updatedCard = elements.list.querySelector(`.log-card[data-id="${id}"]`);
    updatedCard.querySelector('.log-row').setAttribute('aria-expanded', 'true');
    loadContext(entry, updatedCard);
  }

  function currentFiltersMatch(entry) {
    const query = elements.query.value.trim().toLowerCase();
    const haystack = `${entry.raw || ''} ${entry.message || ''} ${JSON.stringify(entry.fields || {})}`.toLowerCase();
    if (query && !query.split(/\s+/).every((term) => haystack.includes(term.toLowerCase()))) return false;
    if (elements.level.value && String(entry.level || '').toLowerCase() !== elements.level.value.toLowerCase()) return false;
    if (elements.source.value && String(entry.source || '') !== elements.source.value) return false;
    if (elements.field.value.trim()) {
      const key = elements.field.value.trim();
      const value = entry.fields?.[key];
      if (value === undefined) return false;
      if (elements.value.value.trim() && !String(typeof value === 'object' ? JSON.stringify(value) : value).toLowerCase().includes(elements.value.value.trim().toLowerCase())) return false;
    }
    const timestamp = String(entry.timestamp || '');
    if (elements.from.value && (!timestamp || timestamp < elements.from.value)) return false;
    if (elements.to.value && (!timestamp || timestamp > elements.to.value)) return false;
    return true;
  }

  async function pollTail() {
    if (!state.tailing) return;
    try {
      const params = new URLSearchParams({ after: String(state.lastTailId) });
      const response = await api(`/api/tail?${params}`);
      if (!state.tailing) return;
      const incoming = asArray(response.results);
      if (incoming.length) {
        for (const entry of incoming) state.lastTailId = Math.max(state.lastTailId, number(entry.id));
        state.tailCount += incoming.length;
        elements.tailNewCount.hidden = false;
        elements.tailNewCount.querySelector('strong').textContent = formatCount(state.tailCount);
        if (state.tailPaused) {
          state.tailPending.push(...incoming);
        } else {
          const added = appendTailEntries(incoming);
          if (added.length) renderResults();
          if (added.length && elements.followLatest.checked) scrollToLatest();
        }
        elements.indexStatus.textContent = state.tailPaused
          ? `已缓存 ${formatCount(state.tailPending.length)} 条新日志，等待继续`
          : `实时载入 ${formatCount(incoming.length)} 条新日志`;
        elements.updatedAt.textContent = `刚刚更新 · ${new Date().toLocaleTimeString('zh-CN')}`;
      }
      clearError();
    } catch (error) {
      elements.updatedAt.textContent = '跟随连接中断';
      showError(`实时跟随暂时无法读取新日志：${error.message}`);
    } finally {
      if (state.tailing) state.tailTimer = window.setTimeout(pollTail, 1200);
    }
  }

  function appendTailEntries(entries) {
    const added = [];
    for (const entry of entries) {
      if (!state.results.some((current) => number(current.id) === number(entry.id)) && currentFiltersMatch(entry)) {
        state.results.push(entry);
        state.total += 1;
        added.push(entry);
      }
    }
    state.results.sort((left, right) => number(left.id) - number(right.id));
    if (state.results.length > 200) state.results.splice(0, state.results.length - 200);
    return added;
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
      const added = appendTailEntries(pending);
      if (added.length) {
        renderResults();
        if (elements.followLatest.checked) scrollToLatest();
      }
    }
    elements.indexStatus.textContent = state.tailPaused ? '实时追踪已暂停，仍在收取并缓存新日志' : '正在跟随新增日志';
  }

  function toggleTail() {
    state.tailing = !state.tailing;
    elements.tail.setAttribute('aria-pressed', String(state.tailing));
    elements.tail.querySelector('span:last-child').textContent = state.tailing ? '停止追踪' : '开始实时追踪';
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
        const added = appendTailEntries(pending);
        if (added.length) {
          renderResults();
          if (elements.followLatest.checked) scrollToLatest();
        }
      }
      state.tailPaused = false;
      elements.tailPause.disabled = true;
      elements.tailPause.textContent = '暂停';
      elements.indexStatus.textContent = '实时跟随已暂停';
    }
  }

  function exportResults() {
    const params = queryParams();
    params.set('format', 'csv');
    window.location.href = `/api/export?${params}`;
  }

  let searchTimer;
  function scheduleSearch() {
    window.clearTimeout(searchTimer);
    searchTimer = window.setTimeout(() => search(), 180);
  }

  elements.searchForm.addEventListener('submit', (event) => {
    event.preventDefault();
    search();
  });
  for (const input of [elements.query, elements.level, elements.from, elements.to, elements.field, elements.value]) {
    input.addEventListener(input === elements.query ? 'input' : 'change', scheduleSearch);
    if (input === elements.field || input === elements.value) input.addEventListener('input', scheduleSearch);
  }
  elements.source.addEventListener('change', scheduleSearch);
  elements.followLatest.addEventListener('change', () => {
    if (elements.followLatest.checked && state.tailing && !state.tailPaused) scrollToLatest();
  });
  elements.reset.addEventListener('click', () => {
    elements.searchForm.reset();
    search();
  });
  elements.export.addEventListener('click', exportResults);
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
    elements.query.value = button.dataset.keyword;
    search();
  });
  elements.list.addEventListener('click', (event) => {
    const cardElement = event.target.closest('.log-card');
    if (!cardElement) return;
    const entry = state.results.find((item) => number(item.id) === number(cardElement.dataset.id));
    if (entry) toggleContext(entry, cardElement);
  });
  elements.list.addEventListener('keydown', (event) => {
    if (!['Enter', ' '].includes(event.key) || !event.target.classList.contains('log-row')) return;
    event.preventDefault();
    const cardElement = event.target.closest('.log-card');
    const entry = state.results.find((item) => number(item.id) === number(cardElement.dataset.id));
    if (entry) toggleContext(entry, cardElement);
  });
  document.addEventListener('keydown', (event) => {
    if (event.key === '/' && !['INPUT', 'TEXTAREA', 'SELECT'].includes(document.activeElement.tagName)) {
      event.preventDefault();
      elements.query.focus();
    }
    if (event.key === 'Escape' && document.activeElement === elements.query) {
      elements.query.value = '';
      search();
    }
  });

  async function start() {
    renderRecent();
    try {
      const meta = await api('/api/meta');
      renderMeta(meta);
      await search();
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
