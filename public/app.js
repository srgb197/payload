'use strict';

const IS_DEMO = new URLSearchParams(window.location.search).has('demo');
let currentStats = null;
let activeProfileId = localStorage.getItem('payload_active_profile') || '';
let activeTab = 'daily';
let tokenMode = localStorage.getItem('payload_token_mode') === 'output' ? 'output' : 'total';
let sessionFilter = 'all';
let sessionSearch = '';
let moveMode = false;
let selectedSessionIds = new Set();
let activeDetailSession = null;
let deferredInstallPrompt = null;
let pendingAvatarDataUrl = undefined;

const MONTH_NAMES = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const numberAnimations = new WeakMap();

function formatCompactTokens(num) {
  const n = Number(num) || 0;
  if (n >= 1_000_000_000) return `${(n / 1_000_000_000).toFixed(2).replace(/\.00$/, '')}B`;
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1).replace(/\.0$/, '')}K`;
  return n.toLocaleString();
}

function formatExactTokens(num) {
  return (Number(num) || 0).toLocaleString();
}

function formatShortDate(dateKey) {
  if (!dateKey) return '';
  const [, m, d] = dateKey.split('-').map(Number);
  return `${MONTH_NAMES[m - 1]} ${d}`;
}

function formatFullDate(dateKey) {
  if (!dateKey) return '';
  const [y, m, d] = dateKey.split('-').map(Number);
  return `${MONTH_NAMES[m - 1]} ${d}, ${y}`;
}

function formatRelativeTime(iso) {
  if (!iso) return '';
  const diffMs = Date.now() - new Date(iso).getTime();
  const mins = Math.floor(diffMs / 60000);
  if (mins < 1) return 'Just now';
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  if (days < 30) return `${days}d ago`;
  return new Date(iso).toLocaleDateString();
}

function animateNumber(el, targetVal, formatter, duration = 480) {
  const nextVal = Math.max(0, Number(targetVal) || 0);
  const prevRaw = el.dataset.numVal;
  const startVal = prevRaw !== undefined ? Number(prevRaw) : 0;

  if (prevRaw !== undefined && startVal === nextVal) {
    el.textContent = formatter(nextVal);
    return;
  }

  const prevRaf = numberAnimations.get(el);
  if (prevRaf) cancelAnimationFrame(prevRaf);

  const startTime = performance.now();
  el.dataset.numVal = String(nextVal);

  function frame(now) {
    const elapsed = now - startTime;
    const progress = Math.min(1, elapsed / duration);
    const eased = 1 - Math.pow(1 - progress, 3);
    const current = Math.round(startVal + (nextVal - startVal) * eased);
    el.textContent = formatter(current);

    if (progress < 1) {
      numberAnimations.set(el, requestAnimationFrame(frame));
    } else {
      el.textContent = formatter(nextVal);
      numberAnimations.delete(el);
    }
  }

  numberAnimations.set(el, requestAnimationFrame(frame));
}

function showTooltip(targetEl, title, subtitle) {
  const tip = document.getElementById('floatingTooltip');
  const rect = targetEl.getBoundingClientRect();
  const titleEl = document.getElementById('tooltipDate');
  const valEl = document.getElementById('tooltipVal');
  titleEl.textContent = title || '';
  titleEl.hidden = !title;
  valEl.textContent = subtitle || '';
  valEl.hidden = !subtitle;

  const placeBelow = rect.top < 70;
  tip.classList.toggle('below', placeBelow);
  tip.hidden = false;
  const clampedLeft = Math.max(130, Math.min(window.innerWidth - 130, rect.left + rect.width / 2));
  tip.style.left = `${clampedLeft}px`;
  tip.style.top = placeBelow ? `${rect.bottom}px` : `${rect.top}px`;
}

function hideTooltip() {
  document.getElementById('floatingTooltip').hidden = true;
}

function setupGlobalTooltips() {
  let hoverTimer = null;
  let activeEl = null;

  document.addEventListener('mouseover', (e) => {
    const target = e.target.closest('[data-tip]');
    if (!target || target === activeEl) return;
    clearTimeout(hoverTimer);
    activeEl = target;
    hoverTimer = setTimeout(() => {
      if (activeEl === target) {
        showTooltip(target, '', target.getAttribute('data-tip'));
      }
    }, 180);
  });

  document.addEventListener('mouseout', (e) => {
    if (!activeEl) return;
    if (!activeEl.contains(e.relatedTarget)) {
      clearTimeout(hoverTimer);
      activeEl = null;
      hideTooltip();
    }
  });

  document.addEventListener('mousedown', () => {
    clearTimeout(hoverTimer);
    activeEl = null;
    hideTooltip();
  });
}

function computeLevel(tokens, quantiles) {
  if (!tokens || tokens <= 0) return '';
  if (tokens <= quantiles.q25) return 'l1';
  if (tokens <= quantiles.q50) return 'l2';
  if (tokens <= quantiles.q75) return 'l3';
  return 'l4';
}

function metricValue(obj) {
  return tokenMode === 'output' ? obj.outputTokens : obj.totalTokens;
}

function metricUnit() {
  return tokenMode === 'output' ? 'output tokens' : 'tokens';
}

function applyAvatarToElements(imgEl, initialsEl, avatarDataUrl, initials) {
  initialsEl.textContent = initials || 'AG';
  if (avatarDataUrl) {
    imgEl.src = avatarDataUrl;
    imgEl.hidden = false;
    initialsEl.hidden = true;
  } else {
    imgEl.removeAttribute('src');
    imgEl.hidden = true;
    initialsEl.hidden = false;
  }
}

function renderProfile(profile) {
  applyAvatarToElements(
    document.getElementById('avatarImg'),
    document.getElementById('avatarInitials'),
    profile.avatarDataUrl,
    profile.initials
  );
  document.getElementById('displayName').textContent = profile.displayName || 'Payload';
  document.getElementById('handleText').textContent = profile.handle || '@payload';
}

function shortModelLabel(modelName) {
  if (!modelName) return '';
  const raw = String(modelName).trim();
  if (raw.toLowerCase().startsWith('legacy')) return 'Legacy';
  const cleaned = raw.replace(/-tiered-/gi, '-').replace(/-agy$/i, '');
  return cleaned
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => (/^\d+(\.\d+)?$/.test(part) ? part : part.charAt(0).toUpperCase() + part.slice(1)))
    .join(' ');
}

function getLocalDateKey(iso) {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return 'unknown';
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

function formatDateBreakerLabel(dateKey) {
  if (!dateKey || dateKey === 'unknown') return 'Unknown date';
  const now = new Date();
  const todayKey = getLocalDateKey(now.toISOString());
  const yest = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  const yestKey = getLocalDateKey(yest.toISOString());
  if (dateKey === todayKey) return 'Today';
  if (dateKey === yestKey) return 'Yesterday';
  return formatFullDate(dateKey);
}

function formatClockTime(iso) {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
}

function formatUsd(val) {
  const n = Number(val) || 0;
  if (n >= 100) return `$${n.toFixed(0)}`;
  if (n >= 10) return `$${n.toFixed(1)}`;
  return `$${n.toFixed(2)}`;
}

function formatHourLabel(h) {
  if (h === 0) return '12 AM';
  if (h < 12) return `${h} AM`;
  if (h === 12) return '12 PM';
  return `${h - 12} PM`;
}

function renderHourlyRhythm(hourly, summary, animate = true) {
  const wrap = document.getElementById('hourlyChartWrap');
  const meta = document.getElementById('rhythmMeta');

  let peakH = summary.peakHour ?? 0;
  if (tokenMode === 'output' && hourly?.length) {
    let best = 0;
    for (const h of hourly) {
      if (h.outputTokens > best) {
        best = h.outputTokens;
        peakH = h.hour;
      }
    }
  }
  meta.textContent = `${summary.cacheHitRate ?? 0}% cache · Peak ${formatHourLabel(peakH)}`;

  if (!hourly || hourly.length === 0) {
    wrap.innerHTML = '<div class="empty-state">No activity yet</div>';
    return;
  }

  const width = 360;
  const height = 108;
  const maxVal = Math.max(1, ...hourly.map((h) => metricValue(h)));
  const gap = 3;
  const barW = (width - gap * 23) / 24;

  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  svg.setAttribute('preserveAspectRatio', 'none');

  hourly.forEach((h, idx) => {
    const val = metricValue(h);
    const barH = val > 0 ? Math.max(4, (val / maxVal) * (height - 8)) : 2;
    const x = idx * (barW + gap);
    const y = height - barH;

    const rect = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
    rect.setAttribute('x', x.toFixed(2));
    rect.setAttribute('y', y.toFixed(2));
    rect.setAttribute('width', barW.toFixed(2));
    rect.setAttribute('height', barH.toFixed(2));
    rect.setAttribute('rx', '2');
    rect.setAttribute('fill', val > 0 ? '#10a37f' : '#1c1c1e');
    if (animate) {
      rect.classList.add('anim-bar');
      rect.style.animationDelay = `${idx * 10}ms`;
    }
    rect.style.cursor = 'pointer';

    rect.addEventListener('mouseenter', () => {
      rect.setAttribute('fill', val > 0 ? '#34d399' : '#2a2a2e');
      const nextH = (h.hour + 1) % 24;
      showTooltip(
        rect,
        `${formatHourLabel(h.hour)} – ${formatHourLabel(nextH)}`,
        `${formatExactTokens(val)} ${metricUnit()}`
      );
    });
    rect.addEventListener('mouseleave', () => {
      rect.setAttribute('fill', val > 0 ? '#10a37f' : '#1c1c1e');
      hideTooltip();
    });

    svg.appendChild(rect);
  });

  wrap.innerHTML = '';
  wrap.appendChild(svg);
}

function renderModels(models, summary) {
  const list = document.getElementById('modelsList');
  const meta = document.getElementById('modelsMeta');
  meta.innerHTML = `<span class="cost-label">Est.</span><span class="cost-total">${formatUsd(summary.estimatedCostUsd)}</span>`;

  if (!models || models.length === 0) {
    list.innerHTML = '<div class="empty-state">No model turns yet</div>';
    return;
  }

  list.innerHTML = models
    .slice(0, 4)
    .map((m) => {
      const val = metricValue(m);
      return `
        <div class="model-row" title="${escapeHtml(m.model)} · ${m.turns.toLocaleString()} turns">
          <span class="model-name">${escapeHtml(shortModelLabel(m.model))}</span>
          <span class="model-tokens">${formatCompactTokens(val)}</span>
          <span class="model-cost">${formatUsd(m.estimatedCostUsd)}</span>
        </div>
      `;
    })
    .join('');
}

function renderSummary(summary) {
  const isOut = tokenMode === 'output';

  const lifetimeVal = isOut ? summary.outputTokens : summary.lifetimeTokens;
  const elLifetime = document.getElementById('valLifetime');
  animateNumber(elLifetime, lifetimeVal, formatCompactTokens);
  elLifetime.title = `${formatExactTokens(lifetimeVal)} ${metricUnit()}`;

  const peakVal = isOut ? summary.outputPeakTokens : summary.peakTokens;
  const peakDate = isOut ? summary.outputPeakDate : summary.peakDate;
  const elPeak = document.getElementById('valPeak');
  animateNumber(elPeak, peakVal, formatCompactTokens);
  elPeak.title = peakDate
    ? `${formatExactTokens(peakVal)} ${metricUnit()} on ${formatFullDate(peakDate)}`
    : `0 ${metricUnit()}`;

  const elLongest = document.getElementById('valLongest');
  animateNumber(elLongest, summary.longestStreak, (n) => `${n} ${n === 1 ? 'day' : 'days'}`);

  const elCurrent = document.getElementById('valCurrent');
  animateNumber(elCurrent, summary.currentStreak, (n) => `${n} ${n === 1 ? 'day' : 'days'}`);

  const todayVal = isOut ? summary.outputTodayTokens : summary.todayTokens;
  const elToday = document.getElementById('valToday');
  animateNumber(elToday, todayVal, formatCompactTokens);
  elToday.title = `${formatExactTokens(todayVal)} ${metricUnit()} today`;

  const weekVal = isOut ? summary.outputThisWeekTokens : summary.thisWeekTokens;
  const elWeek = document.getElementById('valWeek');
  animateNumber(elWeek, weekVal, formatCompactTokens);
  elWeek.title = `${formatExactTokens(weekVal)} ${metricUnit()} this week`;

  const monthVal = isOut ? summary.outputThisMonthTokens : summary.thisMonthTokens;
  const elMonth = document.getElementById('valMonth');
  animateNumber(elMonth, monthVal, formatCompactTokens);
  elMonth.title = `${formatExactTokens(monthVal)} ${metricUnit()} this month`;

  const yearVal = isOut ? summary.outputThisYearTokens : summary.thisYearTokens;
  const elYear = document.getElementById('valYear');
  animateNumber(elYear, yearVal, formatCompactTokens);
  elYear.title = `${formatExactTokens(yearVal)} ${metricUnit()} this year`;
}

function renderDailyHeatmap(daily) {
  const grid = document.getElementById('heatmapGrid');
  const monthRow = document.getElementById('monthRow');

  const nonZero = daily
    .filter((d) => !d.isFuture && metricValue(d) > 0)
    .map((d) => metricValue(d))
    .sort((a, b) => a - b);

  const quantiles = {
    q25: nonZero[Math.floor(nonZero.length * 0.25)] || 1,
    q50: nonZero[Math.floor(nonZero.length * 0.5)] || 1,
    q75: nonZero[Math.floor(nonZero.length * 0.75)] || 1,
  };

  if (grid.children.length === daily.length) {
    // Update existing cells in-place so idle shimmer animations never flicker/reset
    for (let i = 0; i < daily.length; i++) {
      const cell = daily[i];
      const div = grid.children[i];
      const val = metricValue(cell);
      const levelClass = cell.isFuture ? 'future' : computeLevel(val, quantiles);
      const nextClass = `heat-cell ${levelClass}`.trim();
      if (div.className !== nextClass) {
        div.className = nextClass;
      }
      if (!cell.isFuture && levelClass && !div.style.getPropertyValue('--pulse-dur')) {
        const seed = (cell.weekIndex * 31 + cell.dayOfWeek * 17 + val) % 997;
        const durMs = 5200 + (seed % 4800);
        const delayMs = -((seed * 73) % durMs);
        div.style.setProperty('--pulse-dur', `${durMs}ms`);
        div.style.setProperty('--pulse-delay', `${delayMs}ms`);
      }
      div._cellDate = cell.date;
      div._cellVal = val;
    }
    return;
  }

  grid.innerHTML = '';
  monthRow.innerHTML = '';

  for (const cell of daily) {
    const val = metricValue(cell);
    const div = document.createElement('div');
    const levelClass = cell.isFuture ? 'future' : computeLevel(val, quantiles);
    div.className = `heat-cell ${levelClass}`.trim();
    div._cellDate = cell.date;
    div._cellVal = val;

    if (!cell.isFuture) {
      if (levelClass) {
        const seed = (cell.weekIndex * 31 + cell.dayOfWeek * 17 + val) % 997;
        const durMs = 5200 + (seed % 4800);
        const delayMs = -((seed * 73) % durMs);
        div.style.setProperty('--pulse-dur', `${durMs}ms`);
        div.style.setProperty('--pulse-delay', `${delayMs}ms`);
      }
      div.addEventListener('mouseenter', () => {
        showTooltip(div, formatShortDate(div._cellDate), `${formatExactTokens(div._cellVal)} ${metricUnit()}`);
      });
      div.addEventListener('mouseleave', hideTooltip);
    }
    grid.appendChild(div);
  }

  const monthColumns = new Map();
  let lastMonth = -1;
  for (let w = 0; w < 53; w++) {
    const weekCells = daily.filter((c) => c.weekIndex === w && !c.isFuture);
    if (weekCells.length === 0) continue;
    const firstOfMonth = weekCells.find((c) => Number(c.date.slice(8, 10)) === 1);
    const rep = firstOfMonth || weekCells[0];
    if (w === 0) {
      monthColumns.set(0, MONTH_NAMES[rep.month]);
      lastMonth = rep.month;
    } else if (firstOfMonth && firstOfMonth.month !== lastMonth) {
      monthColumns.set(w, MONTH_NAMES[firstOfMonth.month]);
      lastMonth = firstOfMonth.month;
    }
  }

  for (let w = 0; w < 53; w++) {
    const slot = document.createElement('div');
    slot.className = 'month-label';
    if (monthColumns.has(w)) {
      slot.textContent = monthColumns.get(w);
    }
    monthRow.appendChild(slot);
  }
}

function renderWeeklyChart(weekly, animate = true) {
  const wrap = document.getElementById('weeklyChartWrap');
  if (!weekly || weekly.length === 0) {
    wrap.innerHTML = '<div class="empty-state">No weekly activity yet</div>';
    return;
  }

  const width = 760;
  const height = 148;
  const maxVal = Math.max(1, ...weekly.map((w) => metricValue(w)));
  const barGap = 4;
  const barWidth = (width - barGap * (weekly.length - 1)) / weekly.length;

  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  svg.setAttribute('preserveAspectRatio', 'none');

  weekly.forEach((w, idx) => {
    const val = metricValue(w);
    const ratio = val / maxVal;
    const barH = val > 0 ? Math.max(4, ratio * (height - 14)) : 2;
    const x = idx * (barWidth + barGap);
    const y = height - barH;

    const rect = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
    rect.setAttribute('x', x.toFixed(2));
    rect.setAttribute('y', y.toFixed(2));
    rect.setAttribute('width', Math.max(2, barWidth).toFixed(2));
    rect.setAttribute('height', barH.toFixed(2));
    rect.setAttribute('rx', '2.5');
    rect.setAttribute('fill', val > 0 ? '#10a37f' : '#1c1c1e');
    if (animate) {
      rect.classList.add('anim-bar');
      rect.style.animationDelay = `${Math.min(idx * 5, 180)}ms`;
    }
    rect.style.cursor = 'pointer';

    rect.addEventListener('mouseenter', () => {
      rect.setAttribute('fill', val > 0 ? '#34d399' : '#2a2a2e');
      showTooltip(
        rect,
        `${formatShortDate(w.weekStart)} – ${formatShortDate(w.weekEnd)}`,
        `${formatExactTokens(val)} ${metricUnit()}`
      );
    });
    rect.addEventListener('mouseleave', () => {
      rect.setAttribute('fill', val > 0 ? '#10a37f' : '#1c1c1e');
      hideTooltip();
    });

    svg.appendChild(rect);
  });

  wrap.innerHTML = '';
  wrap.appendChild(svg);
}

function renderMonthlyChart(monthly, animate = true) {
  const wrap = document.getElementById('monthlyChartWrap');
  if (!monthly || monthly.length === 0) {
    wrap.innerHTML = '<div class="empty-state">No monthly activity yet</div>';
    return;
  }

  const width = 760;
  const height = 148;
  const labelSpace = 20;
  const chartH = height - labelSpace;
  const maxVal = Math.max(1, ...monthly.map((m) => metricValue(m)));
  const barGap = 14;
  const barWidth = (width - barGap * (monthly.length - 1)) / monthly.length;

  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  svg.setAttribute('preserveAspectRatio', 'none');

  monthly.forEach((m, idx) => {
    const val = metricValue(m);
    const ratio = val / maxVal;
    const barH = val > 0 ? Math.max(4, ratio * (chartH - 12)) : 2;
    const x = idx * (barWidth + barGap);
    const y = chartH - barH;

    const rect = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
    rect.setAttribute('x', x.toFixed(2));
    rect.setAttribute('y', y.toFixed(2));
    rect.setAttribute('width', barWidth.toFixed(2));
    rect.setAttribute('height', barH.toFixed(2));
    rect.setAttribute('rx', '5');
    rect.setAttribute('fill', val > 0 ? '#10a37f' : '#1c1c1e');
    if (animate) {
      rect.classList.add('anim-bar');
      rect.style.animationDelay = `${idx * 22}ms`;
    }
    rect.style.cursor = 'pointer';

    rect.addEventListener('mouseenter', () => {
      rect.setAttribute('fill', val > 0 ? '#34d399' : '#2a2a2e');
      const daysLabel = m.activeDays === 1 ? '1 active day' : `${m.activeDays} active days`;
      showTooltip(rect, m.label, `${formatExactTokens(val)} ${metricUnit()} · ${daysLabel}`);
    });
    rect.addEventListener('mouseleave', () => {
      rect.setAttribute('fill', val > 0 ? '#10a37f' : '#1c1c1e');
      hideTooltip();
    });

    const text = document.createElementNS('http://www.w3.org/2000/svg', 'text');
    text.setAttribute('x', (x + barWidth / 2).toFixed(2));
    text.setAttribute('y', String(height - 3));
    text.setAttribute('text-anchor', 'middle');
    text.setAttribute('fill', '#8e8e93');
    text.setAttribute('font-size', '11');
    text.textContent = m.shortLabel;

    svg.appendChild(rect);
    svg.appendChild(text);
  });

  wrap.innerHTML = '';
  wrap.appendChild(svg);
}

function renderCumulativeChart(cumulative, animate = true) {
  const wrap = document.getElementById('cumulativeChartWrap');
  if (!cumulative || cumulative.length === 0) {
    wrap.innerHTML = '<div class="empty-state">No cumulative activity yet</div>';
    return;
  }

  const getCumVal = (pt) => (tokenMode === 'output' ? pt.cumulativeOutputTokens : pt.cumulativeTokens);

  const width = 760;
  const height = 148;
  const maxVal = Math.max(1, getCumVal(cumulative[cumulative.length - 1]));
  const minVal = getCumVal(cumulative[0]);
  const span = Math.max(1, maxVal - minVal);

  const points = cumulative.map((pt, idx) => {
    const x = (idx / Math.max(1, cumulative.length - 1)) * width;
    const y = height - 8 - ((getCumVal(pt) - minVal) / span) * (height - 18);
    return { x, y, pt };
  });

  const linePath = points.map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ');
  const areaPath = `${linePath} L${width},${height} L0,${height} Z`;

  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  svg.setAttribute('preserveAspectRatio', 'none');

  svg.innerHTML = `
    <defs>
      <linearGradient id="cumGrad" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="#10a37f" stop-opacity="0.35"/>
        <stop offset="100%" stop-color="#10a37f" stop-opacity="0.0"/>
      </linearGradient>
    </defs>
    <path d="${areaPath}" fill="url(#cumGrad)" class="${animate ? 'anim-area' : ''}" />
    <path d="${linePath}" fill="none" stroke="#10a37f" stroke-width="2" stroke-linejoin="round" class="${animate ? 'anim-line' : ''}" id="cumLinePath" />
  `;

  const lineEl = svg.querySelector('#cumLinePath');
  if (animate && lineEl && typeof lineEl.getTotalLength === 'function') {
    requestAnimationFrame(() => {
      try {
        const len = lineEl.getTotalLength();
        lineEl.style.strokeDasharray = `${len}`;
        lineEl.style.strokeDashoffset = `${len}`;
        lineEl.getBoundingClientRect();
        lineEl.style.strokeDashoffset = '0';
      } catch {
        // ignore if SVG not yet measurable
      }
    });
  }

  const dot = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
  dot.setAttribute('r', '4');
  dot.setAttribute('fill', '#34d399');
  dot.setAttribute('stroke', '#000000');
  dot.setAttribute('stroke-width', '2');
  dot.style.display = 'none';
  svg.appendChild(dot);

  svg.addEventListener('mousemove', (e) => {
    const rect = svg.getBoundingClientRect();
    const relX = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    const idx = Math.round(relX * (points.length - 1));
    const target = points[idx];
    if (!target) return;
    dot.setAttribute('cx', target.x.toFixed(1));
    dot.setAttribute('cy', target.y.toFixed(1));
    dot.style.display = 'block';
    showTooltip(
      wrap,
      formatFullDate(target.pt.date),
      `${formatExactTokens(getCumVal(target.pt))} cumulative ${metricUnit()}`
    );
  });

  svg.addEventListener('mouseleave', () => {
    dot.style.display = 'none';
    hideTooltip();
  });

  wrap.innerHTML = '';
  wrap.appendChild(svg);
}

function renderSessions(sessions) {
  const list = document.getElementById('sessionsList');
  const q = sessionSearch.trim().toLowerCase();

  const filtered = sessions.filter((s) => {
    if (sessionFilter === 'main' && s.isSubagent) return false;
    if (sessionFilter === 'subagent' && !s.isSubagent) return false;
    if (q && !s.title.toLowerCase().includes(q) && !s.workspace.toLowerCase().includes(q) && !(s.primaryModel || '').toLowerCase().includes(q)) return false;
    return true;
  });

  if (filtered.length === 0) {
    list.innerHTML = '<div class="empty-state">No matching chats found.</div>';
    return;
  }

  list.innerHTML = '';
  let lastSessionDateKey = null;
  for (const s of filtered.slice(0, 60)) {
    const sDateKey = getLocalDateKey(s.lastActiveAt);
    if (sDateKey !== lastSessionDateKey) {
      lastSessionDateKey = sDateKey;
      const divider = document.createElement('div');
      divider.className = 'list-date-breaker';
      divider.textContent = formatDateBreakerLabel(sDateKey);
      list.appendChild(divider);
    }

    const val = metricValue(s);
    const row = document.createElement('div');
    row.className = moveMode ? 'session-row is-selectable' : 'session-row';

    const badges = [];
    if (s.isLive) badges.push('<span class="badge live">Live</span>');
    if (s.workspace) badges.push(`<span class="badge">${escapeHtml(s.workspace)}</span>`);
    if (s.isSubagent) badges.push('<span class="badge">Subagent</span>');
    if (s.subagentCount > 0) badges.push(`<span class="badge">+${s.subagentCount} sub</span>`);

    const checkHtml = moveMode
      ? `<input type="checkbox" class="session-check" data-sid="${escapeHtml(s.id)}" ${selectedSessionIds.has(s.id) ? 'checked' : ''} aria-label="Select chat" />`
      : '';

    row.innerHTML = `
      ${checkHtml}
      <div class="session-main">
        <div class="session-title-line">
          <span class="session-title">${escapeHtml(s.title)}</span>
          ${badges.join('')}
        </div>
        <div class="session-meta">${formatRelativeTime(s.lastActiveAt)} · ${s.stepCount} steps</div>
      </div>
      <div class="session-breakdown">
        ${formatCompactTokens(s.inputTokens)} in · ${formatCompactTokens(s.cacheReadTokens)} cache · ${formatCompactTokens(s.outputTokens)} out
      </div>
      <div class="session-total" title="${formatExactTokens(val)} ${metricUnit()}">
        ${formatCompactTokens(val)}
      </div>
    `;

    if (moveMode) {
      const cb = row.querySelector('.session-check');
      row.addEventListener('click', (e) => {
        if (e.target !== cb) cb.checked = !cb.checked;
        if (cb.checked) selectedSessionIds.add(s.id);
        else selectedSessionIds.delete(s.id);
        updateMoveBarUi();
      });
    } else {
      row.addEventListener('click', () => openSessionDetail(s.id));
    }
    list.appendChild(row);
  }
}

function updateMoveBarUi() {
  const count = selectedSessionIds.size;
  document.getElementById('moveBarInfo').textContent =
    count === 0
      ? 'Select chats to move (subagents follow parent)'
      : `${count} ${count === 1 ? 'chat' : 'chats'} selected · subagents follow parent`;
  document.getElementById('bulkMoveApplyBtn').disabled = count === 0;
}

function populateProfileSelect(selectEl, profiles, selectedId) {
  selectEl.innerHTML = '';
  for (const p of profiles || []) {
    const opt = document.createElement('option');
    opt.value = p.id;
    opt.textContent = p.isMain ? `${p.displayName} (Main)` : p.displayName;
    if (p.id === selectedId) opt.selected = true;
    selectEl.appendChild(opt);
  }
}

function renderProfileSwitcher(profiles, currentId) {
  const active = (profiles || []).find((p) => p.id === currentId) || profiles?.[0];
  if (!active) return;

  applyAvatarToElements(
    document.getElementById('switcherAvatarImg'),
    document.getElementById('switcherInitials'),
    active.avatarDataUrl,
    active.initials
  );
  document.getElementById('switcherName').textContent = active.isMain ? `${active.displayName}` : active.displayName;

  const list = document.getElementById('profileMenuList');
  list.innerHTML = '';
  for (const p of profiles) {
    const row = document.createElement('div');
    row.className = `switcher-item ${p.id === active.id ? 'active' : ''}`.trim();

    const left = document.createElement('div');
    left.className = 'switcher-item-left';
    const mini = document.createElement('span');
    mini.className = 'mini-avatar';
    if (p.avatarDataUrl) {
      mini.innerHTML = `<img src="${p.avatarDataUrl}" alt="" />`;
    } else {
      mini.textContent = p.initials || 'AG';
    }
    const nameSpan = document.createElement('span');
    nameSpan.className = 'switcher-item-name';
    nameSpan.textContent = p.isMain ? `${p.displayName} (Main)` : p.displayName;
    left.appendChild(mini);
    left.appendChild(nameSpan);

    const right = document.createElement('div');
    right.className = 'switcher-item-right';
    const countSpan = document.createElement('span');
    countSpan.className = 'switcher-count';
    countSpan.textContent = p.chatCount;
    right.appendChild(countSpan);

    if (!p.isMain) {
      const delBtn = document.createElement('button');
      delBtn.type = 'button';
      delBtn.className = 'switcher-del';
      delBtn.title = 'Delete profile (chats return to Main)';
      delBtn.innerHTML = '&times;';
      delBtn.addEventListener('click', async (e) => {
        e.stopPropagation();
        const res = await fetch(`/api/profiles/${encodeURIComponent(p.id)}`, { method: 'DELETE' });
        if (res.ok) {
          const stats = await res.json();
          activeProfileId = stats.activeProfileId;
          localStorage.setItem('payload_active_profile', activeProfileId);
          renderAll(stats);
          replayActivePanelAnimation();
          connectLiveStream(true);
        }
      });
      right.appendChild(delBtn);
    }

    row.appendChild(left);
    row.appendChild(right);
    row.addEventListener('click', () => {
      setProfileMenuOpen(false);
      if (p.id !== activeProfileId) selectProfile(p.id);
    });
    list.appendChild(row);
  }
}

async function selectProfile(profileId) {
  activeProfileId = profileId;
  localStorage.setItem('payload_active_profile', activeProfileId);
  selectedSessionIds.clear();
  updateMoveBarUi();

  const res = await fetch('/api/profiles/select', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ profileId }),
  });
  if (res.ok) {
    const stats = await res.json();
    renderAll(stats);
    replayActivePanelAnimation();
    connectLiveStream(true);
  }
}

function escapeHtml(str) {
  return String(str || '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

async function openSessionDetail(sessionId) {
  const res = await fetch(`/api/sessions/${encodeURIComponent(sessionId)}`);
  if (!res.ok) return;
  const data = await res.json();
  activeDetailSession = data;

  document.getElementById('modalTitle').textContent = data.title;
  const modelPart = data.primaryModel ? ` · ${shortModelLabel(data.primaryModel)}` : '';
  document.getElementById('modalSubtitle').textContent = `${data.workspace || 'No workspace'} · ${data.stepCount} total steps${modelPart}${data.isSubagent ? ' · Subagent (follows parent chat)' : ''}`;

  const modalSelect = document.getElementById('modalProfileSelect');
  populateProfileSelect(modalSelect, currentStats?.profiles || [], data.profileId);

  document.getElementById('modalStats').innerHTML = `
    <div class="modal-stat-item">
      <span class="modal-stat-val">${formatExactTokens(data.totalTokens)}</span>
      <span class="modal-stat-lbl">Total tokens</span>
    </div>
    <div class="modal-stat-item">
      <span class="modal-stat-val">${formatExactTokens(data.inputTokens)}</span>
      <span class="modal-stat-lbl">Input</span>
    </div>
    <div class="modal-stat-item">
      <span class="modal-stat-val">${formatExactTokens(data.cacheReadTokens)}</span>
      <span class="modal-stat-lbl">Cache read</span>
    </div>
    <div class="modal-stat-item">
      <span class="modal-stat-val">${formatExactTokens(data.outputTokens)}</span>
      <span class="modal-stat-lbl">Output</span>
    </div>
  `;

  const stepsEl = document.getElementById('modalSteps');
  if (!data.events || data.events.length === 0) {
    stepsEl.innerHTML = '<div class="empty-state">No model token turns recorded in this chat.</div>';
  } else {
    const reversed = data.events.slice().reverse();
    const groups = [];
    const groupMap = new Map();
    for (const ev of reversed) {
      const dk = ev.dateKey || getLocalDateKey(ev.createdAt);
      let g = groupMap.get(dk);
      if (!g) {
        g = { dateKey: dk, totalTokens: 0, outputTokens: 0, events: [] };
        groupMap.set(dk, g);
        groups.push(g);
      }
      g.totalTokens += ev.totalTokens || 0;
      g.outputTokens += ev.outputTokens || 0;
      g.events.push(ev);
    }

    stepsEl.innerHTML = groups
      .map((g) => {
        const groupVal = tokenMode === 'output' ? g.outputTokens : g.totalTokens;
        const turnsLabel = g.events.length === 1 ? '1 turn' : `${g.events.length} turns`;
        const rowsHtml = g.events
          .map((ev) => {
            const timeStr = formatClockTime(ev.createdAt);
            const evVal = tokenMode === 'output' ? ev.outputTokens : ev.totalTokens;
            return `
              <div class="step-row">
                <span class="step-idx">Step ${ev.stepIndex}${timeStr ? ` <span class="step-time">${timeStr}</span>` : ''}</span>
                <span class="step-detail">${ev.model ? `${escapeHtml(shortModelLabel(ev.model))} · ` : ''}${formatExactTokens(ev.inputTokens)} in · ${formatExactTokens(ev.cacheReadTokens)} cache · ${formatExactTokens(ev.outputTokens)} out</span>
                <span class="step-total">${formatExactTokens(evVal)}</span>
              </div>`;
          })
          .join('');
        return `
          <div class="steps-date-breaker">
            <span>${formatDateBreakerLabel(g.dateKey)}</span>
            <span class="steps-date-meta">${turnsLabel} · ${formatCompactTokens(groupVal)}</span>
          </div>
          ${rowsHtml}
        `;
      })
      .join('');
  }

  document.getElementById('sessionModal').classList.remove('is-closing');
  document.getElementById('sessionModal').hidden = false;
}

function replayActivePanelAnimation() {
  const viewMap = {
    daily: 'dailyView',
    weekly: 'weeklyView',
    monthly: 'monthlyView',
    cumulative: 'cumulativeView',
  };
  const panel = document.getElementById(viewMap[activeTab]);
  if (!panel) return;
  panel.classList.remove('is-active');
  void panel.offsetWidth;
  panel.classList.add('is-active');
}

function renderDataViews(stats, animate = true) {
  renderSummary(stats.summary);
  renderDailyHeatmap(stats.daily);
  renderWeeklyChart(stats.weekly, animate);
  renderMonthlyChart(stats.monthly, animate);
  renderCumulativeChart(stats.cumulative, animate);
  renderHourlyRhythm(stats.hourly, stats.summary, animate);
  renderModels(stats.models, stats.summary);
  renderSessions(stats.sessions);
}

function renderAll(stats, animate = true) {
  currentStats = stats;
  if (stats.activeProfileId) {
    activeProfileId = stats.activeProfileId;
    localStorage.setItem('payload_active_profile', activeProfileId);
  }
  renderProfile(stats.profile);
  renderProfileSwitcher(stats.profiles, stats.activeProfileId);
  populateProfileSelect(document.getElementById('bulkTargetProfile'), stats.profiles, stats.profiles?.find((p) => p.id !== stats.activeProfileId)?.id || 'main');
  renderDataViews(stats, animate);
}

function setupModeToggle() {
  const toggle = document.getElementById('modeToggle');
  const applyModeUi = () => {
    toggle.dataset.mode = tokenMode;
    toggle.querySelectorAll('.mode-btn').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.mode === tokenMode);
    });
  };
  applyModeUi();

  toggle.querySelectorAll('.mode-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const nextMode = btn.dataset.mode;
      if (nextMode === tokenMode) return;
      tokenMode = nextMode;
      localStorage.setItem('payload_token_mode', tokenMode);
      applyModeUi();
      if (currentStats) {
        renderDataViews(currentStats);
        replayActivePanelAnimation();
      }
    });
  });
}

function setupTabs() {
  const viewMap = {
    daily: 'dailyView',
    weekly: 'weeklyView',
    monthly: 'monthlyView',
    cumulative: 'cumulativeView',
  };

  document.querySelectorAll('.tab-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const nextTab = btn.dataset.tab;
      if (nextTab === activeTab) return;
      activeTab = nextTab;

      document.querySelectorAll('.tab-btn').forEach((b) => {
        const isActive = b.dataset.tab === activeTab;
        b.classList.toggle('active', isActive);
        b.setAttribute('aria-selected', String(isActive));
      });

      Object.entries(viewMap).forEach(([tabKey, elId]) => {
        const panel = document.getElementById(elId);
        panel.hidden = tabKey !== activeTab;
      });

      replayActivePanelAnimation();

      if (currentStats) {
        if (activeTab === 'weekly') renderWeeklyChart(currentStats.weekly);
        if (activeTab === 'monthly') renderMonthlyChart(currentStats.monthly);
        if (activeTab === 'cumulative') renderCumulativeChart(currentStats.cumulative);
      }
      hideTooltip();
    });
  });
}

function setupSessionControls() {
  document.getElementById('sessionSearch').addEventListener('input', (e) => {
    sessionSearch = e.target.value;
    if (currentStats) renderSessions(currentStats.sessions);
  });

  document.querySelectorAll('.filter-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      sessionFilter = btn.dataset.filter;
      document.querySelectorAll('.filter-btn').forEach((b) => b.classList.toggle('active', b === btn));
      if (currentStats) renderSessions(currentStats.sessions);
    });
  });
}

function resizeImageToDataUrl(file, size = 256) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const img = new Image();
      img.onload = () => {
        const canvas = document.createElement('canvas');
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext('2d');
        const minSide = Math.min(img.width, img.height);
        const sx = (img.width - minSide) / 2;
        const sy = (img.height - minSide) / 2;
        ctx.drawImage(img, sx, sy, minSide, minSide, 0, 0, size, size);
        resolve(canvas.toDataURL('image/jpeg', 0.88));
      };
      img.onerror = reject;
      img.src = reader.result;
    };
    reader.onerror = reject;
    reader.readAsDataURL(file);
  });
}

function openAnimated(el) {
  if (!el) return;
  el.classList.remove('is-closing');
  el.hidden = false;
}

function closeAnimated(el, delayMs = 150) {
  if (!el || el.hidden || el.classList.contains('is-closing')) return;
  el.classList.add('is-closing');
  setTimeout(() => {
    el.classList.remove('is-closing');
    el.hidden = true;
  }, delayMs);
}

function setProfileMenuOpen(open) {
  const menu = document.getElementById('profileMenu');
  const btn = document.getElementById('profileSwitcherBtn');
  if (open) {
    btn.classList.add('is-open');
    openAnimated(menu);
  } else {
    btn.classList.remove('is-open');
    closeAnimated(menu, 140);
  }
}

function setupModals() {
  const sessionModal = document.getElementById('sessionModal');
  document.getElementById('closeSessionModal').addEventListener('click', () => {
    closeAnimated(sessionModal);
  });
  sessionModal.addEventListener('click', (e) => {
    if (e.target === sessionModal) closeAnimated(sessionModal);
  });

  const profileModal = document.getElementById('profileModal');
  const openProfileModal = () => {
    const profile = currentStats?.profile || { displayName: '', handle: '', initials: 'AG', avatarDataUrl: null };
    document.getElementById('inputDisplayName').value = profile.displayName || '';
    document.getElementById('inputHandle').value = profile.handle || '';
    pendingAvatarDataUrl = undefined;
    applyAvatarToElements(
      document.getElementById('avatarPreviewImg'),
      document.getElementById('avatarPreviewInitials'),
      profile.avatarDataUrl,
      profile.initials
    );
    document.getElementById('removeAvatarBtn').hidden = !profile.avatarDataUrl;
    openAnimated(profileModal);
  };

  document.getElementById('editProfileBtn').addEventListener('click', openProfileModal);
  document.getElementById('avatarCircle').addEventListener('click', openProfileModal);

  document.getElementById('inputAvatarFile').addEventListener('change', async (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      pendingAvatarDataUrl = await resizeImageToDataUrl(file, 256);
      applyAvatarToElements(
        document.getElementById('avatarPreviewImg'),
        document.getElementById('avatarPreviewInitials'),
        pendingAvatarDataUrl,
        currentStats?.profile?.initials || 'AG'
      );
      document.getElementById('removeAvatarBtn').hidden = false;
    } catch {
      // ignore invalid image
    }
    e.target.value = '';
  });

  document.getElementById('removeAvatarBtn').addEventListener('click', () => {
    pendingAvatarDataUrl = null;
    applyAvatarToElements(
      document.getElementById('avatarPreviewImg'),
      document.getElementById('avatarPreviewInitials'),
      null,
      currentStats?.profile?.initials || 'AG'
    );
    document.getElementById('removeAvatarBtn').hidden = true;
  });

  const closeProfile = () => {
    closeAnimated(profileModal);
  };
  document.getElementById('closeProfileModal').addEventListener('click', closeProfile);
  document.getElementById('cancelProfileBtn').addEventListener('click', closeProfile);
  profileModal.addEventListener('click', (e) => {
    if (e.target === profileModal) closeProfile();
  });

  document.getElementById('refreshDataBtn').addEventListener('click', async () => {
    const btn = document.getElementById('refreshDataBtn');
    const origText = btn.textContent;
    btn.disabled = true;
    btn.textContent = 'Refreshing…';
    try {
      const url = activeProfileId
        ? `/api/refresh?profile=${encodeURIComponent(activeProfileId)}`
        : '/api/refresh';
      const res = await fetch(url, { method: 'POST' });
      if (res.ok) {
        const stats = await res.json();
        renderAll(stats);
        replayActivePanelAnimation();
        connectLiveStream(true);
        btn.textContent = 'Refreshed!';
      } else {
        btn.textContent = 'Failed';
      }
    } catch {
      btn.textContent = 'Server offline';
    } finally {
      setTimeout(() => {
        btn.textContent = origText;
        btn.disabled = false;
      }, 1400);
    }
  });

  document.getElementById('profileForm').addEventListener('submit', async (e) => {
    e.preventDefault();
    const displayName = document.getElementById('inputDisplayName').value.trim();
    const handle = document.getElementById('inputHandle').value.trim();
    const payload = { id: activeProfileId || 'main', displayName, handle };
    if (pendingAvatarDataUrl !== undefined) {
      payload.avatarDataUrl = pendingAvatarDataUrl;
    }
    const res = await fetch('/api/profile', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (res.ok) {
      const data = await res.json();
      if (data.stats) renderAll(data.stats);
      else renderProfile(data.profile);
      closeProfile();
    }
  });
}

function setupMoveControls() {
  const moveBtn = document.getElementById('moveModeBtn');
  const moveBar = document.getElementById('moveBar');

  const setMoveMode = (enabled) => {
    moveMode = enabled;
    moveBar.hidden = !enabled;
    moveBtn.classList.toggle('active', enabled);
    if (!enabled) selectedSessionIds.clear();
    updateMoveBarUi();
    if (currentStats) renderSessions(currentStats.sessions);
  };

  moveBtn.addEventListener('click', () => setMoveMode(!moveMode));
  document.getElementById('bulkMoveCancelBtn').addEventListener('click', () => setMoveMode(false));

  document.getElementById('bulkMoveApplyBtn').addEventListener('click', async () => {
    if (selectedSessionIds.size === 0) return;
    const targetProfileId = document.getElementById('bulkTargetProfile').value;
    const res = await fetch('/api/assign', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        sessionIds: [...selectedSessionIds],
        targetProfileId,
        viewProfileId: activeProfileId || 'main',
      }),
    });
    if (res.ok) {
      const stats = await res.json();
      setMoveMode(false);
      renderAll(stats);
      replayActivePanelAnimation();
    }
  });

  document.getElementById('modalProfileSelect').addEventListener('change', async (e) => {
    if (!activeDetailSession) return;
    const targetProfileId = e.target.value;
    const res = await fetch('/api/assign', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        sessionIds: [activeDetailSession.id],
        targetProfileId,
        viewProfileId: activeProfileId || 'main',
      }),
    });
    if (res.ok) {
      const stats = await res.json();
      activeDetailSession.profileId = targetProfileId;
      renderAll(stats);
      replayActivePanelAnimation();
    }
  });
}

function renderCompareIdentity(container, profile) {
  const avatarHtml = profile.avatarDataUrl
    ? `<span class="mini-avatar"><img src="${profile.avatarDataUrl}" alt="" /></span>`
    : `<span class="mini-avatar">${escapeHtml(profile.initials || 'AG')}</span>`;
  container.innerHTML = `
    ${avatarHtml}
    <div>
      <div class="compare-id-name">${escapeHtml(profile.displayName)}</div>
      <div class="compare-id-handle">${escapeHtml(profile.handle)}</div>
    </div>
  `;
}

async function loadAndRenderCompare() {
  const selA = document.getElementById('compareSelectA');
  const selB = document.getElementById('compareSelectB');
  const a = selA.value || 'main';
  const b = selB.value || a;

  let data;
  if (IS_DEMO && currentStats?.compareMock) {
    data = currentStats.compareMock;
  } else {
    const res = await fetch(`/api/compare?a=${encodeURIComponent(a)}&b=${encodeURIComponent(b)}`);
    if (!res.ok) return;
    data = await res.json();
  }

  renderCompareIdentity(document.getElementById('compareIdentityA'), data.a.profile);
  renderCompareIdentity(document.getElementById('compareIdentityB'), data.b.profile);

  const isOut = tokenMode === 'output';
  document.getElementById('compareSubtitle').textContent = isOut
    ? 'Side-by-side output tokens'
    : 'Side-by-side total tokens';

  const sA = data.a.summary;
  const sB = data.b.summary;
  const metrics = [
    {
      label: isOut ? 'Lifetime output' : 'Lifetime tokens',
      valA: isOut ? sA.outputTokens : sA.lifetimeTokens,
      valB: isOut ? sB.outputTokens : sB.lifetimeTokens,
      fmt: formatCompactTokens,
    },
    {
      label: 'Today',
      valA: isOut ? sA.outputTodayTokens : sA.todayTokens,
      valB: isOut ? sB.outputTodayTokens : sB.todayTokens,
      fmt: formatCompactTokens,
    },
    {
      label: 'This week',
      valA: isOut ? sA.outputThisWeekTokens : sA.thisWeekTokens,
      valB: isOut ? sB.outputThisWeekTokens : sB.thisWeekTokens,
      fmt: formatCompactTokens,
    },
    {
      label: 'This month',
      valA: isOut ? sA.outputThisMonthTokens : sA.thisMonthTokens,
      valB: isOut ? sB.outputThisMonthTokens : sB.thisMonthTokens,
      fmt: formatCompactTokens,
    },
    {
      label: 'Peak day',
      valA: isOut ? sA.outputPeakTokens : sA.peakTokens,
      valB: isOut ? sB.outputPeakTokens : sB.peakTokens,
      fmt: formatCompactTokens,
    },
    {
      label: 'Longest streak',
      valA: sA.longestStreak,
      valB: sB.longestStreak,
      fmt: (n) => `${n}d`,
    },
    {
      label: 'Tracked chats',
      valA: sA.totalSessions,
      valB: sB.totalSessions,
      fmt: formatExactTokens,
    },
  ];

  const rowsEl = document.getElementById('compareRows');
  rowsEl.innerHTML = metrics
    .map((m) => {
      const maxVal = Math.max(1, m.valA, m.valB);
      const pctA = Math.round((m.valA / maxVal) * 100);
      const pctB = Math.round((m.valB / maxVal) * 100);
      const winA = m.valA > m.valB;
      const winB = m.valB > m.valA;
      return `
        <div class="compare-row">
          <div class="compare-row-top">
            <span class="compare-val-a ${winA ? 'compare-val-win' : ''}">${m.fmt(m.valA)}</span>
            <span class="compare-lbl">${m.label}</span>
            <span class="compare-val-b ${winB ? 'compare-val-win' : ''}">${m.fmt(m.valB)}</span>
          </div>
          <div class="compare-bars">
            <div class="compare-bar-track left"><div class="compare-bar-fill ${winA ? '' : 'muted'}" style="width:${pctA}%"></div></div>
            <div class="compare-bar-track"><div class="compare-bar-fill ${winB ? '' : 'muted'}" style="width:${pctB}%"></div></div>
          </div>
        </div>
      `;
    })
    .join('');
}

function setupProfileSwitcherAndCompare() {
  const switcherBtn = document.getElementById('profileSwitcherBtn');
  const menu = document.getElementById('profileMenu');

  switcherBtn.addEventListener('click', (e) => {
    e.stopPropagation();
    setProfileMenuOpen(menu.hidden);
  });
  document.addEventListener('click', (e) => {
    if (!menu.hidden && !document.getElementById('profileSwitcher').contains(e.target)) {
      setProfileMenuOpen(false);
    }
  });

  const newModal = document.getElementById('newProfileModal');
  const closeNew = () => {
    closeAnimated(newModal);
  };
  document.getElementById('newProfileMenuBtn').addEventListener('click', () => {
    setProfileMenuOpen(false);
    document.getElementById('newDisplayName').value = '';
    document.getElementById('newHandle').value = '';
    openAnimated(newModal);
  });
  document.getElementById('closeNewProfileModal').addEventListener('click', closeNew);
  document.getElementById('cancelNewProfileBtn').addEventListener('click', closeNew);
  newModal.addEventListener('click', (e) => {
    if (e.target === newModal) closeNew();
  });

  document.getElementById('newProfileForm').addEventListener('submit', async (e) => {
    e.preventDefault();
    const displayName = document.getElementById('newDisplayName').value.trim();
    const handle = document.getElementById('newHandle').value.trim();
    const res = await fetch('/api/profiles', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ displayName, handle, select: true }),
    });
    if (res.ok) {
      const data = await res.json();
      closeNew();
      if (data.stats) {
        activeProfileId = data.stats.activeProfileId;
        localStorage.setItem('payload_active_profile', activeProfileId);
        renderAll(data.stats);
        replayActivePanelAnimation();
        connectLiveStream(true);
      }
    }
  });

  const compareModal = document.getElementById('compareModal');
  const closeCompare = () => {
    closeAnimated(compareModal);
  };
  document.getElementById('closeCompareModal').addEventListener('click', closeCompare);
  compareModal.addEventListener('click', (e) => {
    if (e.target === compareModal) closeCompare();
  });

  document.getElementById('compareBtn').addEventListener('click', () => {
    const profiles = currentStats?.profiles || [];
    const selA = document.getElementById('compareSelectA');
    const selB = document.getElementById('compareSelectB');
    const firstId = activeProfileId || profiles[0]?.id || 'main';
    const secondId = profiles.find((p) => p.id !== firstId)?.id || firstId;
    populateProfileSelect(selA, profiles, firstId);
    populateProfileSelect(selB, profiles, secondId);
    openAnimated(compareModal);
    loadAndRenderCompare();
  });

  document.getElementById('compareSelectA').addEventListener('change', loadAndRenderCompare);
  document.getElementById('compareSelectB').addEventListener('change', loadAndRenderCompare);
}

function setupPWA() {
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/sw.js').catch(() => {});
  }
  const installBtn = document.getElementById('installBtn');
  window.addEventListener('beforeinstallprompt', (e) => {
    e.preventDefault();
    deferredInstallPrompt = e;
    installBtn.hidden = false;
  });
  installBtn.addEventListener('click', async () => {
    if (!deferredInstallPrompt) return;
    deferredInstallPrompt.prompt();
    await deferredInstallPrompt.userChoice;
    deferredInstallPrompt = null;
    installBtn.hidden = true;
  });
}

let liveSource = null;
let reconnectTimer = null;

function connectLiveStream(force = false) {
  if (liveSource) {
    if (!force && liveSource.readyState !== EventSource.CLOSED) return;
    liveSource.close();
    liveSource = null;
  }
  if (reconnectTimer) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }

  const eventsUrl = activeProfileId
    ? `/api/events?profile=${encodeURIComponent(activeProfileId)}`
    : '/api/events';
  const es = new EventSource(eventsUrl);
  liveSource = es;
  es.addEventListener('update', (event) => {
    const stats = JSON.parse(event.data);
    renderAll(stats, false);
  });
  es.onerror = () => {
    es.close();
    if (liveSource === es) liveSource = null;
    reconnectTimer = setTimeout(() => connectLiveStream(true), 3000);
  };
}

function buildDemoData() {
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const dow = today.getDay();
  const endSat = new Date(today.getFullYear(), today.getMonth(), today.getDate() + (6 - dow));
  const start = new Date(endSat.getFullYear(), endSat.getMonth(), endSat.getDate() - (53 * 7 - 1));

  const daily = [];
  for (let i = 0; i < 53 * 7; i++) {
    const d = new Date(start.getFullYear(), start.getMonth(), start.getDate() + i);
    const isFuture = d > today;
    const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    let total = 0;
    let out = 0;
    if (!isFuture && i >= 53 * 7 - 95) {
      const wave = Math.abs(Math.sin(i * 0.73) * Math.cos(i * 0.31));
      if (wave > 0.14 || i >= 53 * 7 - 8) {
        total = Math.round(12_000_000 + wave * 95_000_000);
        out = Math.round(total * (0.011 + (i % 5) * 0.002));
      }
    }
    daily.push({
      date: key,
      dayOfWeek: d.getDay(),
      weekIndex: Math.floor(i / 7),
      month: d.getMonth(),
      year: d.getFullYear(),
      isFuture,
      totalTokens: total,
      inputTokens: Math.round(total * 0.07),
      cacheReadTokens: Math.round(total * 0.918),
      outputTokens: out,
      steps: total > 0 ? Math.max(12, Math.round(total / 320_000)) : 0,
      sessions: total > 0 ? 1 + (i % 4) : 0,
    });
  }

  const weekly = [];
  for (let w = 0; w < 53; w++) {
    const slice = daily.filter((c) => c.weekIndex === w && !c.isFuture);
    if (!slice.length) continue;
    weekly.push({
      weekIndex: w,
      weekStart: slice[0].date,
      weekEnd: slice[slice.length - 1].date,
      totalTokens: slice.reduce((s, c) => s + c.totalTokens, 0),
      outputTokens: slice.reduce((s, c) => s + c.outputTokens, 0),
    });
  }

  const monthNames = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  const monthly = [];
  for (let off = 11; off >= 0; off--) {
    const md = new Date(today.getFullYear(), today.getMonth() - off, 1);
    const mKey = `${md.getFullYear()}-${String(md.getMonth() + 1).padStart(2, '0')}`;
    const mCells = daily.filter((c) => !c.isFuture && c.date.startsWith(mKey));
    monthly.push({
      monthKey: mKey,
      shortLabel: monthNames[md.getMonth()],
      label: `${monthNames[md.getMonth()]} ${md.getFullYear()}`,
      totalTokens: mCells.reduce((s, c) => s + c.totalTokens, 0),
      outputTokens: mCells.reduce((s, c) => s + c.outputTokens, 0),
      activeDays: mCells.filter((c) => c.totalTokens > 0).length,
    });
  }

  let runTot = 0;
  let runOut = 0;
  const cumulative = daily
    .filter((c) => !c.isFuture)
    .map((c) => {
      runTot += c.totalTokens;
      runOut += c.outputTokens;
      return { date: c.date, dailyTokens: c.totalTokens, cumulativeTokens: runTot, dailyOutputTokens: c.outputTokens, cumulativeOutputTokens: runOut };
    });

  const hourlyWeights = [18, 8, 4, 2, 2, 3, 5, 9, 14, 22, 35, 41, 38, 44, 56, 68, 82, 95, 88, 76, 84, 91, 64, 34];
  const hourly = hourlyWeights.map((w, hour) => ({
    hour,
    totalTokens: w * 1_150_000,
    outputTokens: w * 14_200,
    steps: w * 4,
  }));

  const profileMain = { id: 'main', isMain: true, displayName: 'Alex Mercer', handle: '@alexmercer', initials: 'AM', avatarDataUrl: null, chatCount: 142 };
  const profileMaya = { id: 'maya', isMain: false, displayName: 'Maya Lin', handle: '@mayalin', initials: 'ML', avatarDataUrl: null, chatCount: 68 };

  const isoAgo = (mins) => new Date(Date.now() - mins * 60000).toISOString();

  return {
    generatedAt: new Date().toISOString(),
    activeProfileId: 'main',
    profile: profileMain,
    profiles: [profileMain, profileMaya],
    summary: {
      lifetimeTokens: 1_482_900_000,
      peakTokens: 106_400_000,
      peakDate: daily[daily.length - 14]?.date || '2026-11-19',
      outputPeakTokens: 1_380_000,
      outputPeakDate: daily[daily.length - 14]?.date || '2026-11-19',
      longestStreak: 14,
      currentStreak: 6,
      todayTokens: 48_600_000,
      thisWeekTokens: 184_200_000,
      thisMonthTokens: 412_500_000,
      thisYearTokens: 1_482_900_000,
      outputTodayTokens: 612_000,
      outputThisWeekTokens: 2_310_000,
      outputThisMonthTokens: 5_140_000,
      outputThisYearTokens: 18_420_000,
      totalSessions: 142,
      totalSteps: 18420,
      inputTokens: 104_200_000,
      cacheReadTokens: 1_360_280_000,
      outputTokens: 18_420_000,
      cacheHitRate: 92.9,
      peakHour: 17,
      estimatedCostUsd: 642.5,
    },
    daily,
    weekly,
    monthly,
    cumulative,
    hourly,
    models: [
      { model: 'Gemini 4 Hydrogen', totalTokens: 824_100_000, outputTokens: 10_420_000, turns: 4210, estimatedCostUsd: 384.2 },
      { model: 'Gemini 4 Neon', totalTokens: 214_500_000, outputTokens: 2_890_000, turns: 980, estimatedCostUsd: 162.8 },
      { model: 'Gemini 3.8 Flash', totalTokens: 342_000_000, outputTokens: 3_950_000, turns: 1920, estimatedCostUsd: 54.1 },
      { model: 'Gemini Flash Worker', totalTokens: 102_300_000, outputTokens: 1_160_000, turns: 640, estimatedCostUsd: 41.4 },
    ],
    sessions: [
      { id: 'demo-1', title: 'Next.js Auth & Session Migration', workspace: 'acme-web', isSubagent: false, subagentCount: 2, lastActiveAt: isoAgo(3), isLive: true, stepCount: 312, inputTokens: 4_100_000, cacheReadTokens: 38_200_000, outputTokens: 482_000, totalTokens: 42_782_000 },
      { id: 'demo-2', title: 'Postgres Query Planner Optimization', workspace: 'core-api', isSubagent: false, subagentCount: 0, lastActiveAt: isoAgo(140), isLive: false, stepCount: 184, inputTokens: 1_900_000, cacheReadTokens: 19_400_000, outputTokens: 215_000, totalTokens: 21_515_000 },
      { id: 'demo-3', title: 'Stripe Webhook Idempotency Refactor', workspace: 'billing-svc', isSubagent: false, subagentCount: 1, lastActiveAt: isoAgo(1560), isLive: false, stepCount: 245, inputTokens: 2_600_000, cacheReadTokens: 28_100_000, outputTokens: 318_000, totalTokens: 31_018_000 },
      { id: 'demo-4', title: 'Realtime Canvas Pan & Zoom Engine', workspace: 'studio-ui', isSubagent: false, subagentCount: 0, lastActiveAt: isoAgo(2980), isLive: false, stepCount: 156, inputTokens: 1_450_000, cacheReadTokens: 14_900_000, outputTokens: 194_000, totalTokens: 16_544_000 },
    ],
    compareMock: {
      a: {
        profile: profileMain,
        summary: { lifetimeTokens: 1_482_900_000, outputTokens: 18_420_000, todayTokens: 48_600_000, outputTodayTokens: 612_000, thisWeekTokens: 184_200_000, outputThisWeekTokens: 2_310_000, thisMonthTokens: 412_500_000, outputThisMonthTokens: 5_140_000, peakTokens: 106_400_000, outputPeakTokens: 1_380_000, longestStreak: 14, totalSessions: 142 },
      },
      b: {
        profile: profileMaya,
        summary: { lifetimeTokens: 918_400_000, outputTokens: 11_940_000, todayTokens: 31_200_000, outputTodayTokens: 425_000, thisWeekTokens: 129_800_000, outputThisWeekTokens: 1_740_000, thisMonthTokens: 286_000_000, outputThisMonthTokens: 3_620_000, peakTokens: 78_500_000, outputPeakTokens: 980_000, longestStreak: 11, totalSessions: 68 },
      },
    },
  };
}

async function syncNow() {
  if (IS_DEMO) {
    renderAll(buildDemoData(), !currentStats);
    return;
  }
  try {
    const statsUrl = activeProfileId
      ? `/api/stats?profile=${encodeURIComponent(activeProfileId)}&t=${Date.now()}`
      : `/api/stats?t=${Date.now()}`;
    const res = await fetch(statsUrl, { cache: 'no-store' });
    if (res.ok) {
      const stats = await res.json();
      renderAll(stats, !currentStats);
    }
  } catch {
    // ignore when offline
  }
  connectLiveStream();
}

function setupKeyboardShortcuts() {
  document.addEventListener('keydown', (e) => {
    const tag = document.activeElement?.tagName;
    const isTyping = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';

    if (e.key === 'Escape') {
      const modals = ['sessionModal', 'profileModal', 'newProfileModal', 'compareModal'];
      for (const id of modals) {
        const el = document.getElementById(id);
        if (el && !el.hidden) {
          closeAnimated(el);
          return;
        }
      }
      const menu = document.getElementById('profileMenu');
      if (menu && !menu.hidden) {
        setProfileMenuOpen(false);
        return;
      }
      if (moveMode) {
        document.getElementById('bulkMoveCancelBtn').click();
      }
      return;
    }

    if (isTyping || e.ctrlKey || e.metaKey || e.altKey) return;

    if (e.key === '/') {
      e.preventDefault();
      const search = document.getElementById('sessionSearch');
      search.focus();
      search.scrollIntoView({ behavior: 'smooth', block: 'center' });
      return;
    }

    const tabByKey = { '1': 'daily', '2': 'weekly', '3': 'monthly', '4': 'cumulative' };
    if (tabByKey[e.key]) {
      const btn = document.querySelector(`.tab-btn[data-tab="${tabByKey[e.key]}"]`);
      if (btn) btn.click();
      return;
    }

    if (e.key.toLowerCase() === 't') {
      const next = tokenMode === 'total' ? 'output' : 'total';
      const btn = document.querySelector(`.mode-btn[data-mode="${next}"]`);
      if (btn) btn.click();
      return;
    }

    if (e.key.toLowerCase() === 'r') {
      syncNow();
    }
  });
}

async function init() {
  setupModeToggle();
  setupTabs();
  setupSessionControls();
  setupMoveControls();
  setupProfileSwitcherAndCompare();
  setupModals();
  setupKeyboardShortcuts();
  setupGlobalTooltips();
  setupPWA();

  await syncNow();

  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') syncNow();
  });
  window.addEventListener('focus', () => syncNow());
  window.addEventListener('online', () => syncNow());
}

init();
