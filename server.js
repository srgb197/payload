'use strict';

const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { execSync } = require('node:child_process');
const { DatabaseSync } = require('node:sqlite');

const PORT = Number(process.env.PORT) || 47821;
const HOST = '127.0.0.1';
const ANTIGRAVITY_ROOT = path.join(os.homedir(), '.gemini', 'antigravity');
const BRAIN_DIR = path.join(ANTIGRAVITY_ROOT, 'brain');
const SUMMARIES_DB = path.join(ANTIGRAVITY_ROOT, 'conversation_summaries.db');
const PUBLIC_DIR = path.join(__dirname, 'public');
const PROFILE_FILE = path.join(__dirname, 'profile.json');
const PROFILES_FILE = path.join(__dirname, 'profiles.json');

// Cached parsed transcripts keyed by sessionId -> { mtimeMs, size, parsed }
const transcriptCache = new Map();
// Set of { res, profileId }
const sseClients = new Set();

let latestRawScan = null;
let latestStats = null;
let rescanTimer = null;
let isScanning = false;

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/manifest+json; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
};

function getDefaultProfile() {
  let displayName = os.userInfo().username || 'Antigravity User';
  try {
    const gitName = execSync('git config user.name', { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    if (gitName) displayName = gitName;
  } catch {
    // Fallback to OS username
  }
  const cleanHandle = displayName.toLowerCase().replace(/[^a-z0-9._-]/g, '') || 'antigravity';
  return {
    displayName,
    handle: `@${cleanHandle}`,
    initials: computeInitials(displayName),
  };
}

function computeInitials(name) {
  const cleaned = String(name || '').trim();
  if (!cleaned) return 'AG';
  const parts = cleaned.split(/\s+/).filter(Boolean);
  if (parts.length >= 2) {
    return (parts[0][0] + parts[1][0]).toUpperCase();
  }
  return cleaned.slice(0, 2).toUpperCase();
}

function normalizeHandle(handleInput, fallbackName) {
  let handle = String(handleInput || '').trim();
  if (!handle) {
    handle = `@${String(fallbackName || 'antigravity').toLowerCase().replace(/[^a-z0-9._-]/g, '') || 'antigravity'}`;
  } else if (!handle.startsWith('@')) {
    handle = `@${handle}`;
  }
  return handle;
}

function normalizeProfileRecord(raw, fallbackMain = false) {
  const def = getDefaultProfile();
  const displayName = String(raw?.displayName || '').trim() || def.displayName;
  const handle = normalizeHandle(raw?.handle, displayName);
  const avatarDataUrl =
    typeof raw?.avatarDataUrl === 'string' && raw.avatarDataUrl.startsWith('data:image/')
      ? raw.avatarDataUrl
      : null;
  return {
    id: String(raw?.id || (fallbackMain ? 'main' : '')),
    isMain: Boolean(raw?.isMain || fallbackMain || raw?.id === 'main'),
    displayName,
    handle,
    initials: computeInitials(displayName),
    avatarDataUrl,
  };
}

function loadStore() {
  if (fs.existsSync(PROFILES_FILE)) {
    try {
      const saved = JSON.parse(fs.readFileSync(PROFILES_FILE, 'utf8'));
      const rawProfiles = Array.isArray(saved.profiles) ? saved.profiles : [];
      const profiles = rawProfiles.map((p) => normalizeProfileRecord(p, p.id === 'main')).filter((p) => p.id);
      if (!profiles.some((p) => p.id === 'main')) {
        profiles.unshift(normalizeProfileRecord({ id: 'main', isMain: true, ...getDefaultProfile() }, true));
      }
      const activeProfileId = profiles.some((p) => p.id === saved.activeProfileId)
        ? saved.activeProfileId
        : 'main';
      const assignments = saved.assignments && typeof saved.assignments === 'object' ? { ...saved.assignments } : {};
      const goals = {
        dailyTarget: Math.max(0, Number(saved.goals?.dailyTarget) || 0),
        weeklyTarget: Math.max(0, Number(saved.goals?.weeklyTarget) || 0),
      };
      return { activeProfileId, profiles, assignments, goals };
    } catch {
      // Fallback below
    }
  }

  // Migrate legacy single profile.json if present
  let mainBase = { ...getDefaultProfile(), avatarDataUrl: null };
  try {
    if (fs.existsSync(PROFILE_FILE)) {
      const legacy = JSON.parse(fs.readFileSync(PROFILE_FILE, 'utf8'));
      mainBase = normalizeProfileRecord({ id: 'main', isMain: true, ...legacy }, true);
    }
  } catch {
    // ignore
  }
  const initial = {
    activeProfileId: 'main',
    profiles: [normalizeProfileRecord({ id: 'main', isMain: true, ...mainBase }, true)],
    assignments: {},
    goals: { dailyTarget: 0, weeklyTarget: 0 },
  };
  saveStore(initial);
  return initial;
}

function saveStore(store) {
  fs.writeFileSync(PROFILES_FILE, JSON.stringify(store, null, 2), 'utf8');
}

function saveProfile(input) {
  const store = loadStore();
  const targetId = String(input.id || store.activeProfileId || 'main');
  const idx = store.profiles.findIndex((p) => p.id === targetId);
  const current = idx >= 0 ? store.profiles[idx] : store.profiles[0];

  const displayName = String(input.displayName ?? current.displayName).trim() || current.displayName;
  const handle = normalizeHandle(input.handle ?? current.handle, displayName);
  let avatarDataUrl = current.avatarDataUrl || null;
  if (input.avatarDataUrl === null || input.avatarDataUrl === '') {
    avatarDataUrl = null;
  } else if (typeof input.avatarDataUrl === 'string' && input.avatarDataUrl.startsWith('data:image/')) {
    avatarDataUrl = input.avatarDataUrl;
  }

  const next = {
    id: current.id,
    isMain: current.isMain,
    displayName,
    handle,
    initials: computeInitials(displayName),
    avatarDataUrl,
  };
  if (idx >= 0) {
    store.profiles[idx] = next;
  } else {
    store.profiles.push(next);
  }
  saveStore(store);
  return next;
}

function createSecondaryProfile(input) {
  const store = loadStore();
  const displayName = String(input.displayName || '').trim() || 'Team Member';
  const handle = normalizeHandle(input.handle, displayName);
  const avatarDataUrl =
    typeof input.avatarDataUrl === 'string' && input.avatarDataUrl.startsWith('data:image/')
      ? input.avatarDataUrl
      : null;
  const slug = displayName.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'profile';
  const id = `${slug}-${Date.now().toString(36)}`;
  const created = {
    id,
    isMain: false,
    displayName,
    handle,
    initials: computeInitials(displayName),
    avatarDataUrl,
  };
  store.profiles.push(created);
  saveStore(store);
  return { store, created };
}

function deleteSecondaryProfile(profileId) {
  if (!profileId || profileId === 'main') return null;
  const store = loadStore();
  const exists = store.profiles.some((p) => p.id === profileId);
  if (!exists) return null;

  store.profiles = store.profiles.filter((p) => p.id !== profileId);
  for (const [chatId, assignedId] of Object.entries(store.assignments)) {
    if (assignedId === profileId) {
      delete store.assignments[chatId];
    }
  }
  if (store.activeProfileId === profileId) {
    store.activeProfileId = 'main';
  }
  saveStore(store);
  return store;
}

function toLocalDateKey(isoOrDate) {
  const d = isoOrDate instanceof Date ? isoOrDate : new Date(isoOrDate);
  if (Number.isNaN(d.getTime())) return null;
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

function parseDateKey(dateKey) {
  const [y, m, d] = dateKey.split('-').map(Number);
  return new Date(y, m - 1, d);
}

function addDays(date, days) {
  const d = new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
  return d;
}

function readConversationMetadata() {
  const metaMap = new Map();
  if (!fs.existsSync(SUMMARIES_DB)) return metaMap;

  let db;
  try {
    db = new DatabaseSync(SUMMARIES_DB, { readOnly: true });
    const rows = db
      .prepare(
        `SELECT conversation_id, title, workspace_uris, parent_conversation_id, last_modified_time, step_count
         FROM conversation_summaries`
      )
      .all();
    for (const row of rows) {
      let workspace = '';
      if (row.workspace_uris) {
        let firstUri = '';
        const rawUris = String(row.workspace_uris).trim();
        if (rawUris.startsWith('[')) {
          try {
            const arr = JSON.parse(rawUris);
            if (Array.isArray(arr) && arr.length > 0) firstUri = String(arr[0]);
          } catch {
            firstUri = rawUris.replace(/^[\["\s]+|[\]"\s]+$/g, '').split(',')[0];
          }
        } else {
          firstUri = rawUris.split(',')[0].replace(/^["\s]+|["\s]+$/g, '');
        }
        workspace = decodeURIComponent(firstUri.replace(/^file:\/\/\/?/i, '')).replace(/[\\/]+$/, '');
        if (workspace.includes('/')) {
          workspace = workspace.split('/').pop();
        } else if (workspace.includes('\\')) {
          workspace = workspace.split('\\').pop();
        }
      }
      metaMap.set(row.conversation_id, {
        title: String(row.title || '').trim(),
        workspace,
        isSubagent: Boolean(row.parent_conversation_id && String(row.parent_conversation_id).trim()),
        parentId: row.parent_conversation_id ? String(row.parent_conversation_id).trim() : null,
        lastModifiedTime: row.last_modified_time || null,
      });
    }

    try {
      const parentRows = db.prepare(`SELECT conversation_id, parent_id FROM conversation_parents`).all();
      for (const pRow of parentRows) {
        const existing = metaMap.get(pRow.conversation_id);
        if (existing) {
          if (!existing.parentId && pRow.parent_id) {
            existing.parentId = String(pRow.parent_id).trim();
            existing.isSubagent = true;
          }
        } else if (pRow.parent_id) {
          metaMap.set(pRow.conversation_id, {
            title: '',
            workspace: '',
            isSubagent: true,
            parentId: String(pRow.parent_id).trim(),
            lastModifiedTime: null,
          });
        }
      }
    } catch {
      // conversation_parents table optional
    }
  } catch {
    // DB may be momentarily busy; transcripts still work independently
  } finally {
    try {
      if (db) db.close();
    } catch {
      // ignore
    }
  }
  return metaMap;
}

function normalizeModelFamily(modelName) {
  if (!modelName) return 'Legacy';
  const m = String(modelName).trim().toLowerCase();
  if (m.includes('neon')) return 'Gemini 4 Neon';
  if (m.includes('hydrogen')) return 'Gemini 4 Hydrogen';
  if (m.includes('3.8-flash')) return 'Gemini 3.8 Flash';
  if (m.includes('flash-worker')) return 'Gemini Flash Worker';
  const stripped = m
    .replace(/-tiered/g, '')
    .replace(/-orchestrator/g, '')
    .replace(/-agy$/g, '')
    .replace(/-(xhigh|extra-high|high|medium|low)$/g, '');
  return stripped
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((p) => (/^\d+(\.\d+)?$/.test(p) ? p : p.charAt(0).toUpperCase() + p.slice(1)))
    .join(' ');
}

function estimateTurnCostUsd(modelName, inputTokens, cacheReadTokens, outputTokens) {
  const m = String(modelName || '').toLowerCase();
  let rates;
  if (m.includes('flash') || m.includes('worker')) {
    rates = { input: 0.15, cache: 0.0375, output: 0.6 };
  } else if (m.includes('neon') || m.includes('orchestrator')) {
    rates = { input: 2.5, cache: 0.625, output: 15.0 };
  } else {
    // hydrogen / default pro tier
    rates = { input: 1.25, cache: 0.3125, output: 10.0 };
  }
  return (
    (inputTokens * rates.input + cacheReadTokens * rates.cache + outputTokens * rates.output) /
    1_000_000
  );
}

function parseTranscriptFile(sessionId, filePath) {
  const stat = fs.statSync(filePath);
  const cached = transcriptCache.get(sessionId);
  if (cached && cached.mtimeMs === stat.mtimeMs && cached.size === stat.size) {
    return cached.parsed;
  }

  const raw = fs.readFileSync(filePath, 'utf8');
  const lines = raw.split('\n');
  const events = [];
  const modelCounts = new Map();
  let inputTokens = 0;
  let cacheReadTokens = 0;
  let outputTokens = 0;
  let firstUserPrompt = '';
  let firstAt = null;
  let lastAt = null;
  let stepCount = 0;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].trim();
    if (!line) continue;
    let obj;
    try {
      obj = JSON.parse(line);
    } catch {
      continue;
    }
    stepCount++;
    if (obj.created_at) {
      if (!firstAt || obj.created_at < firstAt) firstAt = obj.created_at;
      if (!lastAt || obj.created_at > lastAt) lastAt = obj.created_at;
    }
    if (!firstUserPrompt && obj.type === 'USER_INPUT' && typeof obj.content === 'string') {
      const cleaned = obj.content.replace(/\s+/g, ' ').trim();
      if (cleaned) {
        firstUserPrompt = cleaned.length > 72 ? `${cleaned.slice(0, 72)}…` : cleaned;
      }
    }

    const inTok = Number(obj.input_tokens) || 0;
    const cacheTok = Number(obj.cache_read_tokens) || 0;
    const outTok = Number(obj.output_tokens) || 0;
    const totalTok = inTok + cacheTok + outTok;

    if (totalTok > 0) {
      inputTokens += inTok;
      cacheReadTokens += cacheTok;
      outputTokens += outTok;
      const model = typeof obj.model === 'string' && obj.model.trim() ? obj.model.trim() : null;
      if (model) {
        modelCounts.set(model, (modelCounts.get(model) || 0) + 1);
      }
      const createdAt = obj.created_at || stat.mtime.toISOString();
      const dateKey = toLocalDateKey(createdAt);
      const dt = new Date(createdAt);
      const hour = Number.isNaN(dt.getTime()) ? null : dt.getHours();
      events.push({
        stepIndex: obj.step_index ?? i,
        createdAt,
        dateKey,
        hour,
        model,
        inputTokens: inTok,
        cacheReadTokens: cacheTok,
        outputTokens: outTok,
        totalTokens: totalTok,
      });
    }
  }

  let primaryModel = null;
  let bestCount = 0;
  for (const [m, count] of modelCounts.entries()) {
    if (count > bestCount) {
      bestCount = count;
      primaryModel = m;
    }
  }

  const parsed = {
    sessionId,
    mtimeMs: stat.mtimeMs,
    lastAt: lastAt || stat.mtime.toISOString(),
    firstAt: firstAt || stat.birthtime.toISOString(),
    firstUserPrompt,
    primaryModel,
    stepCount,
    inputTokens,
    cacheReadTokens,
    outputTokens,
    totalTokens: inputTokens + cacheReadTokens + outputTokens,
    events,
  };

  transcriptCache.set(sessionId, { mtimeMs: stat.mtimeMs, size: stat.size, parsed });
  return parsed;
}

function buildDailyGrid(dailyMap) {
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  // 53 columns ending on the week containing today (Sunday = 0 ... Saturday = 6)
  const endWeekSaturday = addDays(today, 6 - today.getDay());
  const gridStart = addDays(endWeekSaturday, -(53 * 7 - 1));

  const cells = [];
  const totalDays = 53 * 7;
  for (let i = 0; i < totalDays; i++) {
    const d = addDays(gridStart, i);
    const key = toLocalDateKey(d);
    const bucket = dailyMap.get(key);
    const isFuture = d > today;
    cells.push({
      date: key,
      dayOfWeek: d.getDay(),
      weekIndex: Math.floor(i / 7),
      month: d.getMonth(),
      year: d.getFullYear(),
      isFuture,
      totalTokens: bucket ? bucket.totalTokens : 0,
      inputTokens: bucket ? bucket.inputTokens : 0,
      cacheReadTokens: bucket ? bucket.cacheReadTokens : 0,
      outputTokens: bucket ? bucket.outputTokens : 0,
      steps: bucket ? bucket.steps : 0,
      sessions: bucket ? bucket.sessionIds.size : 0,
    });
  }
  return cells;
}

function computeStreaks(dailyMap) {
  const activeDates = [...dailyMap.entries()]
    .filter(([, v]) => v.totalTokens > 0)
    .map(([k]) => k)
    .sort();

  if (activeDates.length === 0) {
    return { longestStreak: 0, currentStreak: 0 };
  }

  let longestStreak = 1;
  let running = 1;
  for (let i = 1; i < activeDates.length; i++) {
    const prev = parseDateKey(activeDates[i - 1]);
    const curr = parseDateKey(activeDates[i]);
    const diffDays = Math.round((curr - prev) / 86400000);
    if (diffDays === 1) {
      running++;
      if (running > longestStreak) longestStreak = running;
    } else {
      running = 1;
    }
  }

  const today = new Date();
  const todayKey = toLocalDateKey(today);
  const yesterdayKey = toLocalDateKey(addDays(today, -1));
  const activeSet = new Set(activeDates);

  let currentStreak = 0;
  let cursor = null;
  if (activeSet.has(todayKey)) {
    cursor = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  } else if (activeSet.has(yesterdayKey)) {
    cursor = addDays(today, -1);
  }

  while (cursor && activeSet.has(toLocalDateKey(cursor))) {
    currentStreak++;
    cursor = addDays(cursor, -1);
  }

  return { longestStreak, currentStreak };
}

function buildWeeklySeries(dailyCells) {
  const weeks = [];
  for (let w = 0; w < 53; w++) {
    const slice = dailyCells.filter((c) => c.weekIndex === w && !c.isFuture);
    if (slice.length === 0) continue;
    const totalTokens = slice.reduce((acc, c) => acc + c.totalTokens, 0);
    const inputTokens = slice.reduce((acc, c) => acc + c.inputTokens, 0);
    const cacheReadTokens = slice.reduce((acc, c) => acc + c.cacheReadTokens, 0);
    const outputTokens = slice.reduce((acc, c) => acc + c.outputTokens, 0);
    const steps = slice.reduce((acc, c) => acc + c.steps, 0);
    weeks.push({
      weekIndex: w,
      weekStart: slice[0].date,
      weekEnd: slice[slice.length - 1].date,
      totalTokens,
      inputTokens,
      cacheReadTokens,
      outputTokens,
      steps,
    });
  }
  return weeks;
}

function buildMonthlySeries(dailyMap) {
  const MONTH_SHORT = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  const now = new Date();
  const months = [];

  for (let offset = 11; offset >= 0; offset--) {
    const d = new Date(now.getFullYear(), now.getMonth() - offset, 1);
    const year = d.getFullYear();
    const monthIdx = d.getMonth();
    const monthKey = `${year}-${String(monthIdx + 1).padStart(2, '0')}`;
    months.push({
      monthKey,
      shortLabel: MONTH_SHORT[monthIdx],
      label: `${MONTH_SHORT[monthIdx]} ${year}`,
      totalTokens: 0,
      inputTokens: 0,
      cacheReadTokens: 0,
      outputTokens: 0,
      steps: 0,
      activeDays: 0,
    });
  }

  const byKey = new Map(months.map((m) => [m.monthKey, m]));
  for (const [dateKey, val] of dailyMap.entries()) {
    const monthKey = dateKey.slice(0, 7);
    const bucket = byKey.get(monthKey);
    if (!bucket) continue;
    bucket.totalTokens += val.totalTokens;
    bucket.inputTokens += val.inputTokens;
    bucket.cacheReadTokens += val.cacheReadTokens;
    bucket.outputTokens += val.outputTokens;
    bucket.steps += val.steps;
    if (val.totalTokens > 0) bucket.activeDays += 1;
  }

  return months;
}

function computePeriodTotals(dailyMap) {
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const todayKey = toLocalDateKey(today);
  const weekStartKey = toLocalDateKey(addDays(today, -today.getDay()));
  const monthPrefix = todayKey.slice(0, 7);
  const yearPrefix = todayKey.slice(0, 4);

  let todayTokens = 0;
  let thisWeekTokens = 0;
  let thisMonthTokens = 0;
  let thisYearTokens = 0;
  let outputTodayTokens = 0;
  let outputThisWeekTokens = 0;
  let outputThisMonthTokens = 0;
  let outputThisYearTokens = 0;

  for (const [dateKey, val] of dailyMap.entries()) {
    if (dateKey === todayKey) {
      todayTokens += val.totalTokens;
      outputTodayTokens += val.outputTokens;
    }
    if (dateKey >= weekStartKey && dateKey <= todayKey) {
      thisWeekTokens += val.totalTokens;
      outputThisWeekTokens += val.outputTokens;
    }
    if (dateKey.startsWith(monthPrefix)) {
      thisMonthTokens += val.totalTokens;
      outputThisMonthTokens += val.outputTokens;
    }
    if (dateKey.startsWith(yearPrefix)) {
      thisYearTokens += val.totalTokens;
      outputThisYearTokens += val.outputTokens;
    }
  }

  return {
    todayTokens,
    thisWeekTokens,
    thisMonthTokens,
    thisYearTokens,
    outputTodayTokens,
    outputThisWeekTokens,
    outputThisMonthTokens,
    outputThisYearTokens,
  };
}

function buildCumulativeSeries(dailyMap, dailyCells) {
  // Include any historical tokens before gridStart as starting baseline
  const gridStartKey = dailyCells[0]?.date;
  let baseline = 0;
  let outputBaseline = 0;
  for (const [dateKey, val] of dailyMap.entries()) {
    if (gridStartKey && dateKey < gridStartKey) {
      baseline += val.totalTokens;
      outputBaseline += val.outputTokens;
    }
  }

  const points = [];
  let running = baseline;
  let runningOutput = outputBaseline;
  for (const cell of dailyCells) {
    if (cell.isFuture) continue;
    running += cell.totalTokens;
    runningOutput += cell.outputTokens;
    points.push({
      date: cell.date,
      dailyTokens: cell.totalTokens,
      cumulativeTokens: running,
      dailyOutputTokens: cell.outputTokens,
      cumulativeOutputTokens: runningOutput,
    });
  }
  return points;
}

function resolveRootSessionId(sessionId, metaMap) {
  let current = sessionId;
  const visited = new Set();
  while (current && !visited.has(current)) {
    visited.add(current);
    const meta = metaMap.get(current);
    if (!meta || !meta.parentId) break;
    current = meta.parentId;
  }
  return current || sessionId;
}

function getEffectiveProfileId(sessionId, metaMap, store) {
  const rootId = resolveRootSessionId(sessionId, metaMap);
  const assigned = store.assignments?.[rootId] || store.assignments?.[sessionId];
  if (assigned && store.profiles.some((p) => p.id === assigned)) {
    return assigned;
  }
  return 'main';
}

function scanRawSessions() {
  const metaMap = readConversationMetadata();
  const rawSessions = [];
  const seenIds = new Set();

  if (fs.existsSync(BRAIN_DIR)) {
    const entries = fs.readdirSync(BRAIN_DIR, { withFileTypes: true });
    for (const entry of entries) {
      if (!entry.isDirectory()) continue;
      const sessionId = entry.name;
      const transcriptPath = path.join(BRAIN_DIR, sessionId, '.system_generated', 'logs', 'transcript.jsonl');
      if (!fs.existsSync(transcriptPath)) continue;

      seenIds.add(sessionId);
      let parsed;
      try {
        parsed = parseTranscriptFile(sessionId, transcriptPath);
      } catch {
        continue;
      }

      const meta = metaMap.get(sessionId);
      const title = (meta && meta.title) || parsed.firstUserPrompt || `Session ${sessionId.slice(0, 8)}`;
      const rootId = resolveRootSessionId(sessionId, metaMap);

      rawSessions.push({
        id: sessionId,
        rootId,
        parentId: meta?.parentId || null,
        title,
        workspace: meta?.workspace || '',
        isSubagent: Boolean(meta?.isSubagent),
        mtimeMs: parsed.mtimeMs,
        lastAt: parsed.lastAt,
        firstAt: parsed.firstAt,
        primaryModel: parsed.primaryModel,
        stepCount: parsed.stepCount,
        inputTokens: parsed.inputTokens,
        cacheReadTokens: parsed.cacheReadTokens,
        outputTokens: parsed.outputTokens,
        totalTokens: parsed.totalTokens,
        events: parsed.events,
      });
    }
  }

  for (const cachedId of transcriptCache.keys()) {
    if (!seenIds.has(cachedId)) transcriptCache.delete(cachedId);
  }

  latestRawScan = { metaMap, rawSessions };
  return latestRawScan;
}

function buildStatsForProfile(requestedProfileId, rawScan, store) {
  const activeProfileId =
    requestedProfileId && store.profiles.some((p) => p.id === requestedProfileId)
      ? requestedProfileId
      : store.activeProfileId;
  const activeProfile = store.profiles.find((p) => p.id === activeProfileId) || store.profiles[0];

  const profileChatCounts = new Map(store.profiles.map((p) => [p.id, 0]));
  const subagentCountsByRoot = new Map();
  for (const s of rawScan.rawSessions) {
    if (s.isSubagent && s.rootId && s.rootId !== s.id) {
      subagentCountsByRoot.set(s.rootId, (subagentCountsByRoot.get(s.rootId) || 0) + 1);
    }
  }

  const dailyMap = new Map();
  const workspaceMap = new Map();
  const modelMap = new Map();
  const hourly = Array.from({ length: 24 }, (_, hour) => ({
    hour,
    totalTokens: 0,
    outputTokens: 0,
    steps: 0,
  }));
  const sessions = [];
  let lifetimeTokens = 0;
  let inputTokens = 0;
  let cacheReadTokens = 0;
  let outputTokens = 0;
  let totalSteps = 0;
  let estimatedCostUsd = 0;

  for (const s of rawScan.rawSessions) {
    const ownerProfileId = getEffectiveProfileId(s.id, rawScan.metaMap, store);
    profileChatCounts.set(ownerProfileId, (profileChatCounts.get(ownerProfileId) || 0) + 1);
    if (ownerProfileId !== activeProfile.id) continue;

    lifetimeTokens += s.totalTokens;
    inputTokens += s.inputTokens;
    cacheReadTokens += s.cacheReadTokens;
    outputTokens += s.outputTokens;
    totalSteps += s.stepCount;

    const wsName = s.workspace || 'No workspace';
    let wsBucket = workspaceMap.get(wsName);
    if (!wsBucket) {
      wsBucket = { name: wsName, totalTokens: 0, outputTokens: 0, chatCount: 0 };
      workspaceMap.set(wsName, wsBucket);
    }
    wsBucket.totalTokens += s.totalTokens;
    wsBucket.outputTokens += s.outputTokens;
    wsBucket.chatCount += 1;

    for (const ev of s.events) {
      const turnCost = estimateTurnCostUsd(ev.model, ev.inputTokens, ev.cacheReadTokens, ev.outputTokens);
      estimatedCostUsd += turnCost;

      const modelKey = normalizeModelFamily(ev.model);
      let mBucket = modelMap.get(modelKey);
      if (!mBucket) {
        mBucket = {
          model: modelKey,
          totalTokens: 0,
          outputTokens: 0,
          inputTokens: 0,
          cacheReadTokens: 0,
          turns: 0,
          estimatedCostUsd: 0,
        };
        modelMap.set(modelKey, mBucket);
      }
      mBucket.totalTokens += ev.totalTokens;
      mBucket.outputTokens += ev.outputTokens;
      mBucket.inputTokens += ev.inputTokens;
      mBucket.cacheReadTokens += ev.cacheReadTokens;
      mBucket.turns += 1;
      mBucket.estimatedCostUsd += turnCost;

      if (ev.hour !== null && ev.hour >= 0 && ev.hour < 24) {
        hourly[ev.hour].totalTokens += ev.totalTokens;
        hourly[ev.hour].outputTokens += ev.outputTokens;
        hourly[ev.hour].steps += 1;
      }

      if (!ev.dateKey) continue;
      let bucket = dailyMap.get(ev.dateKey);
      if (!bucket) {
        bucket = {
          totalTokens: 0,
          inputTokens: 0,
          cacheReadTokens: 0,
          outputTokens: 0,
          steps: 0,
          sessionIds: new Set(),
        };
        dailyMap.set(ev.dateKey, bucket);
      }
      bucket.totalTokens += ev.totalTokens;
      bucket.inputTokens += ev.inputTokens;
      bucket.cacheReadTokens += ev.cacheReadTokens;
      bucket.outputTokens += ev.outputTokens;
      bucket.steps += 1;
      bucket.sessionIds.add(s.id);
    }

    sessions.push({
      id: s.id,
      rootId: s.rootId,
      profileId: ownerProfileId,
      title: s.title,
      workspace: s.workspace,
      primaryModel: s.primaryModel || null,
      isSubagent: s.isSubagent,
      subagentCount: subagentCountsByRoot.get(s.id) || 0,
      lastActiveAt: s.lastAt,
      firstAt: s.firstAt,
      isLive: Date.now() - s.mtimeMs < 5 * 60 * 1000,
      stepCount: s.stepCount,
      inputTokens: s.inputTokens,
      cacheReadTokens: s.cacheReadTokens,
      outputTokens: s.outputTokens,
      totalTokens: s.totalTokens,
    });
  }

  sessions.sort((a, b) => new Date(b.lastActiveAt) - new Date(a.lastActiveAt));

  let peakTokens = 0;
  let peakDate = null;
  let outputPeakTokens = 0;
  let outputPeakDate = null;
  for (const [dateKey, val] of dailyMap.entries()) {
    if (val.totalTokens > peakTokens) {
      peakTokens = val.totalTokens;
      peakDate = dateKey;
    }
    if (val.outputTokens > outputPeakTokens) {
      outputPeakTokens = val.outputTokens;
      outputPeakDate = dateKey;
    }
  }

  const { longestStreak, currentStreak } = computeStreaks(dailyMap);
  const periodTotals = computePeriodTotals(dailyMap);
  const dailyCells = buildDailyGrid(dailyMap);
  const weekly = buildWeeklySeries(dailyCells);
  const monthly = buildMonthlySeries(dailyMap);
  const cumulative = buildCumulativeSeries(dailyMap, dailyCells);
  const activeDateKeys = [...dailyMap.keys()].sort();

  const profilesMeta = store.profiles.map((p) => ({
    ...p,
    chatCount: profileChatCounts.get(p.id) || 0,
  }));

  const workspaces = [...workspaceMap.values()]
    .sort((a, b) => b.totalTokens - a.totalTokens)
    .map((w) => ({
      ...w,
      pct: lifetimeTokens > 0 ? Math.round((w.totalTokens / lifetimeTokens) * 1000) / 10 : 0,
      outputPct: outputTokens > 0 ? Math.round((w.outputTokens / outputTokens) * 1000) / 10 : 0,
    }));

  const models = [...modelMap.values()]
    .sort((a, b) => b.estimatedCostUsd - a.estimatedCostUsd)
    .map((m) => ({
      ...m,
      estimatedCostUsd: Math.round(m.estimatedCostUsd * 100) / 100,
    }));

  let peakHour = 0;
  let peakHourTokens = 0;
  for (const h of hourly) {
    if (h.totalTokens > peakHourTokens) {
      peakHourTokens = h.totalTokens;
      peakHour = h.hour;
    }
  }
  const totalInputAndCache = inputTokens + cacheReadTokens;
  const cacheHitRate =
    totalInputAndCache > 0 ? Math.round((cacheReadTokens / totalInputAndCache) * 1000) / 10 : 0;

  return {
    generatedAt: new Date().toISOString(),
    activeProfileId: activeProfile.id,
    profile: activeProfile,
    profiles: profilesMeta,
    goals: store.goals || { dailyTarget: 0, weeklyTarget: 0 },
    summary: {
      lifetimeTokens,
      peakTokens,
      peakDate,
      outputPeakTokens,
      outputPeakDate,
      longestStreak,
      currentStreak,
      ...periodTotals,
      totalSessions: sessions.length,
      totalSteps,
      inputTokens,
      cacheReadTokens,
      outputTokens,
      cacheHitRate,
      peakHour,
      estimatedCostUsd: Math.round(estimatedCostUsd * 100) / 100,
      firstActiveDate: activeDateKeys[0] || null,
      lastActiveDate: activeDateKeys[activeDateKeys.length - 1] || null,
    },
    daily: dailyCells,
    weekly,
    monthly,
    cumulative,
    hourly,
    workspaces,
    models,
    sessions,
  };
}

function scanAllData(requestedProfileId) {
  const store = loadStore();
  const rawScan = scanRawSessions();
  latestStats = buildStatsForProfile(requestedProfileId || store.activeProfileId, rawScan, store);
  return latestStats;
}

function pushToSseClients(forceBroadcast = false) {
  if (sseClients.size === 0) return;
  const store = loadStore();
  const rawScan = latestRawScan || scanRawSessions();
  const cacheByProfile = new Map();

  for (const client of sseClients) {
    const pid = client.profileId && store.profiles.some((p) => p.id === client.profileId)
      ? client.profileId
      : store.activeProfileId;
    if (!cacheByProfile.has(pid)) {
      cacheByProfile.set(pid, buildStatsForProfile(pid, rawScan, store));
    }
    const stats = cacheByProfile.get(pid);
    if (
      forceBroadcast ||
      client.lastLifetime !== stats.summary.lifetimeTokens ||
      client.lastSessions !== stats.summary.totalSessions ||
      client.lastTopAt !== stats.sessions[0]?.lastActiveAt
    ) {
      client.lastLifetime = stats.summary.lifetimeTokens;
      client.lastSessions = stats.summary.totalSessions;
      client.lastTopAt = stats.sessions[0]?.lastActiveAt;
      try {
        client.res.write(`event: update\ndata: ${JSON.stringify(stats)}\n\n`);
      } catch {
        sseClients.delete(client);
      }
    }
  }
}

function broadcastStats(forceBroadcast = false) {
  if (isScanning) return;
  isScanning = true;
  try {
    scanAllData();
    pushToSseClients(forceBroadcast);
  } finally {
    isScanning = false;
  }
}

function scheduleRescan() {
  if (rescanTimer) clearTimeout(rescanTimer);
  rescanTimer = setTimeout(() => {
    rescanTimer = null;
    broadcastStats();
  }, 350);
}

function setupWatcher() {
  if (fs.existsSync(BRAIN_DIR)) {
    try {
      fs.watch(BRAIN_DIR, { recursive: true }, (_eventType, filename) => {
        if (!filename || filename.endsWith('transcript.jsonl')) {
          scheduleRescan();
        }
      });
    } catch {
      // Fallback polling handles environments where recursive watch isn't supported
    }
  }
  setInterval(() => {
    broadcastStats();
  }, 5000);
}

function sendJson(res, statusCode, data) {
  const body = JSON.stringify(data);
  res.writeHead(statusCode, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
  });
  res.end(body);
}

function serveStatic(reqPath, res) {
  const safePath = reqPath === '/' ? '/index.html' : reqPath;
  const fullPath = path.normalize(path.join(PUBLIC_DIR, safePath));
  if (!fullPath.startsWith(PUBLIC_DIR)) {
    res.writeHead(403);
    res.end('Forbidden');
    return;
  }

  fs.readFile(fullPath, (err, content) => {
    if (err) {
      res.writeHead(404);
      res.end('Not found');
      return;
    }
    const ext = path.extname(fullPath).toLowerCase();
    const isCodeAsset = ext === '.js' || ext === '.css' || ext === '.html';
    res.writeHead(200, {
      'Content-Type': MIME_TYPES[ext] || 'application/octet-stream',
      'Cache-Control': isCodeAsset ? 'no-cache' : 'public, max-age=3600',
    });
    res.end(content);
  });
}

function readJsonBody(req, maxBytes = 2 * 1024 * 1024) {
  return new Promise((resolve, reject) => {
    let body = '';
    req.on('data', (chunk) => {
      body += chunk;
      if (body.length > maxBytes) {
        req.destroy();
        reject(new Error('Body too large'));
      }
    });
    req.on('end', () => {
      try {
        resolve(JSON.parse(body || '{}'));
      } catch (err) {
        reject(err);
      }
    });
    req.on('error', reject);
  });
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, `http://${HOST}:${PORT}`);
  const pathname = url.pathname;
  const requestedProfile = url.searchParams.get('profile');

  if (req.method === 'GET' && pathname === '/api/health') {
    return sendJson(res, 200, {
      ok: true,
      port: PORT,
      brainDir: BRAIN_DIR,
      sessions: latestRawScan?.rawSessions?.length ?? 0,
      uptimeSeconds: Math.round(process.uptime()),
    });
  }

  if (req.method === 'GET' && pathname === '/api/stats') {
    const store = loadStore();
    const rawScan = latestRawScan || scanRawSessions();
    const stats = buildStatsForProfile(requestedProfile || store.activeProfileId, rawScan, store);
    return sendJson(res, 200, stats);
  }

  if ((req.method === 'POST' || req.method === 'GET') && pathname === '/api/refresh') {
    transcriptCache.clear();
    const store = loadStore();
    const rawScan = scanRawSessions();
    const stats = buildStatsForProfile(requestedProfile || store.activeProfileId, rawScan, store);
    latestStats = stats;
    pushToSseClients(true);
    return sendJson(res, 200, stats);
  }

  if (req.method === 'GET' && pathname === '/api/compare') {
    const store = loadStore();
    const rawScan = latestRawScan || scanRawSessions();
    const idA = url.searchParams.get('a') || 'main';
    const idB =
      url.searchParams.get('b') ||
      (store.profiles.find((p) => p.id !== idA)?.id || idA);
    const statsA = buildStatsForProfile(idA, rawScan, store);
    const statsB = buildStatsForProfile(idB, rawScan, store);
    return sendJson(res, 200, {
      a: { profile: statsA.profile, summary: statsA.summary },
      b: { profile: statsB.profile, summary: statsB.summary },
    });
  }

  if (req.method === 'POST' && pathname === '/api/profiles') {
    try {
      const parsed = await readJsonBody(req);
      const { store, created } = createSecondaryProfile(parsed);
      if (parsed.select) {
        store.activeProfileId = created.id;
        saveStore(store);
      }
      const rawScan = latestRawScan || scanRawSessions();
      const stats = buildStatsForProfile(store.activeProfileId, rawScan, store);
      pushToSseClients(true);
      return sendJson(res, 200, { ok: true, created, stats });
    } catch {
      return sendJson(res, 400, { error: 'Invalid JSON' });
    }
  }

  if (req.method === 'POST' && pathname === '/api/profiles/select') {
    try {
      const parsed = await readJsonBody(req, 8192);
      const store = loadStore();
      const targetId = String(parsed.profileId || 'main');
      if (!store.profiles.some((p) => p.id === targetId)) {
        return sendJson(res, 404, { error: 'Profile not found' });
      }
      store.activeProfileId = targetId;
      saveStore(store);
      const rawScan = latestRawScan || scanRawSessions();
      const stats = buildStatsForProfile(targetId, rawScan, store);
      return sendJson(res, 200, stats);
    } catch {
      return sendJson(res, 400, { error: 'Invalid JSON' });
    }
  }

  if (req.method === 'DELETE' && pathname.startsWith('/api/profiles/')) {
    const targetId = decodeURIComponent(pathname.slice('/api/profiles/'.length));
    const store = deleteSecondaryProfile(targetId);
    if (!store) {
      return sendJson(res, 400, { error: 'Cannot delete profile' });
    }
    const rawScan = latestRawScan || scanRawSessions();
    const stats = buildStatsForProfile(store.activeProfileId, rawScan, store);
    pushToSseClients(true);
    return sendJson(res, 200, stats);
  }

  if (req.method === 'POST' && pathname === '/api/assign') {
    try {
      const parsed = await readJsonBody(req, 65536);
      const store = loadStore();
      const targetProfileId = String(parsed.targetProfileId || 'main');
      if (!store.profiles.some((p) => p.id === targetProfileId)) {
        return sendJson(res, 404, { error: 'Target profile not found' });
      }
      const sessionIds = Array.isArray(parsed.sessionIds) ? parsed.sessionIds : [];
      const rawScan = latestRawScan || scanRawSessions();

      for (const sid of sessionIds) {
        const rootId = resolveRootSessionId(String(sid), rawScan.metaMap);
        if (targetProfileId === 'main') {
          delete store.assignments[rootId];
          delete store.assignments[String(sid)];
        } else {
          store.assignments[rootId] = targetProfileId;
        }
      }
      saveStore(store);
      const activeId = String(parsed.viewProfileId || store.activeProfileId);
      const stats = buildStatsForProfile(activeId, rawScan, store);
      pushToSseClients(true);
      return sendJson(res, 200, stats);
    } catch {
      return sendJson(res, 400, { error: 'Invalid JSON' });
    }
  }

  if (req.method === 'GET' && pathname.startsWith('/api/sessions/')) {
    const sessionId = decodeURIComponent(pathname.slice('/api/sessions/'.length));
    const transcriptPath = path.join(BRAIN_DIR, sessionId, '.system_generated', 'logs', 'transcript.jsonl');
    if (!sessionId || sessionId.includes('..') || !fs.existsSync(transcriptPath)) {
      return sendJson(res, 404, { error: 'Session not found' });
    }
    const parsed = parseTranscriptFile(sessionId, transcriptPath);
    const store = loadStore();
    const metaMap = readConversationMetadata();
    const meta = metaMap.get(sessionId);
    const rootId = resolveRootSessionId(sessionId, metaMap);
    const profileId = getEffectiveProfileId(sessionId, metaMap, store);
    return sendJson(res, 200, {
      id: sessionId,
      rootId,
      profileId,
      title: meta?.title || parsed.firstUserPrompt || `Session ${sessionId.slice(0, 8)}`,
      workspace: meta?.workspace || '',
      primaryModel: parsed.primaryModel || null,
      isSubagent: meta?.isSubagent || false,
      stepCount: parsed.stepCount,
      inputTokens: parsed.inputTokens,
      cacheReadTokens: parsed.cacheReadTokens,
      outputTokens: parsed.outputTokens,
      totalTokens: parsed.totalTokens,
      events: parsed.events,
    });
  }

  if (req.method === 'POST' && pathname === '/api/goals') {
    try {
      const parsed = await readJsonBody(req, 8192);
      const store = loadStore();
      store.goals = {
        dailyTarget: Math.max(0, Number(parsed.dailyTarget) || 0),
        weeklyTarget: Math.max(0, Number(parsed.weeklyTarget) || 0),
      };
      saveStore(store);
      const rawScan = latestRawScan || scanRawSessions();
      const stats = buildStatsForProfile(String(parsed.viewProfileId || store.activeProfileId), rawScan, store);
      pushToSseClients(true);
      return sendJson(res, 200, stats);
    } catch {
      return sendJson(res, 400, { error: 'Invalid JSON' });
    }
  }

  if (req.method === 'POST' && pathname === '/api/profile') {
    try {
      const parsed = await readJsonBody(req);
      const profile = saveProfile(parsed);
      const store = loadStore();
      const rawScan = latestRawScan || scanRawSessions();
      const stats = buildStatsForProfile(profile.id, rawScan, store);
      pushToSseClients(true);
      return sendJson(res, 200, { ok: true, profile, stats });
    } catch {
      return sendJson(res, 400, { error: 'Invalid JSON' });
    }
  }

  if (req.method === 'GET' && pathname === '/api/events') {
    res.writeHead(200, {
      'Content-Type': 'text/event-stream; charset=utf-8',
      'Cache-Control': 'no-cache, no-transform',
      Connection: 'keep-alive',
    });
    const store = loadStore();
    const rawScan = latestRawScan || scanRawSessions();
    const pid = requestedProfile && store.profiles.some((p) => p.id === requestedProfile)
      ? requestedProfile
      : store.activeProfileId;
    const stats = buildStatsForProfile(pid, rawScan, store);
    res.write(`event: update\ndata: ${JSON.stringify(stats)}\n\n`);

    const client = {
      res,
      profileId: pid,
      lastLifetime: stats.summary.lifetimeTokens,
      lastSessions: stats.summary.totalSessions,
      lastTopAt: stats.sessions[0]?.lastActiveAt,
    };
    sseClients.add(client);

    const heartbeat = setInterval(() => {
      try {
        res.write(': ping\n\n');
      } catch {
        clearInterval(heartbeat);
        sseClients.delete(client);
      }
    }, 20000);

    req.on('close', () => {
      clearInterval(heartbeat);
      sseClients.delete(client);
    });
    return;
  }

  if (req.method === 'GET') {
    return serveStatic(pathname, res);
  }

  res.writeHead(405);
  res.end('Method not allowed');
});

scanAllData();
setupWatcher();

server.listen(PORT, HOST, () => {
  console.log(`Antigravity Token Dashboard running at http://${HOST}:${PORT}`);
});
