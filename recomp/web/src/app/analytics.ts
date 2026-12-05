// Optional, first-party analytics. Nothing here is awaited by the game.
type Data = Record<string, string | number | boolean>;
type Tracker = { track(name: string, data: Data): Promise<unknown> | void };
type AnalyticsWindow = Window & {
  umami?: Tracker;
  umamiConfig?: { beforeSend: (type: string, payload: Record<string, unknown>) => Record<string, unknown> | null };
};
const win = () => window as AnalyticsWindow;
let initialized = false, enabled = false, settled = false;
let queue: { name: string; data: Data }[] = [];
const MAX_QUEUE = 24;

export function privacyDisabled(): boolean {
  try {
    const nav = navigator as Navigator & { globalPrivacyControl?: boolean; msDoNotTrack?: string };
    const dnt = (window as Window & { doNotTrack?: string }).doNotTrack || nav.doNotTrack || nav.msDoNotTrack;
    return nav.globalPrivacyControl === true || ['1', 'yes'].includes(dnt ?? '') || !!localStorage.getItem('umami.disabled');
  } catch { return true; } // Storage denied: do not risk disregarding an opt-out.
}

// No query strings, fragments, credentials or referrer paths (which may carry private information).
export function sanitizePayload(type: string, payload: Record<string, unknown>): Record<string, unknown> | null {
  if (type !== 'event' || privacyDisabled()) return null;
  const out = { ...payload };
  try {
    const url = new URL(String(out.url), location.origin);
    out.url = url.pathname;
    out.referrer = out.referrer ? new URL(String(out.referrer), location.origin).origin : '';
  } catch { return null; }
  delete out.id;
  delete out.salt;
  return out;
}

export function trackAnalytics(name: string, data: Data = {}): void {
  try {
    if (privacyDisabled()) { queue = []; return; }
    if (enabled && win().umami) {
      void Promise.resolve(win().umami!.track(name, data)).catch(() => {});
    } else if (!settled && queue.length < MAX_QUEUE) {
      queue.push({ name, data: { ...data } });
    }
  } catch { /* analytics must never escape into game code */ }
}

export function initAnalytics(): void {
  if (initialized) return;
  initialized = true;
  try {
    if (privacyDisabled()) { settled = true; queue = []; return; }
    void (async () => {
      try {
        const r = await fetch('/metrics/config.json', { cache: 'no-store', credentials: 'omit', signal: AbortSignal.timeout(3000) });
        if (!r.ok) throw new Error('disabled');
        const { website_id: id } = await r.json() as { website_id?: string };
        if (!id || !/^[a-f0-9-]{36}$/i.test(id) || privacyDisabled()) throw new Error('disabled');
        win().umamiConfig = { beforeSend: sanitizePayload };
        const script = document.createElement('script');
        script.src = '/metrics.js';
        script.async = true;
        script.defer = true;
        script.fetchPriority = 'low';
        script.dataset.websiteId = id;
        script.dataset.hostUrl = new URL('/metrics', location.origin).href;
        script.dataset.doNotTrack = 'true';
        script.dataset.excludeSearch = 'true';
        script.dataset.excludeHash = 'true';
        script.dataset.errors = 'false';
        script.dataset.performance = 'false';
        script.dataset.fetchCredentials = 'omit';
        const timer = setTimeout(() => { settled = true; queue = []; }, 10_000);
        script.onload = () => {
          clearTimeout(timer);
          enabled = true; settled = true;
          const early = queue; queue = [];
          for (const event of early) trackAnalytics(event.name, event.data);
        };
        script.onerror = () => { clearTimeout(timer); settled = true; queue = []; };
        document.head.append(script);
      } catch { settled = true; queue = []; }
    })();
  } catch { settled = true; queue = []; }
}

/** One real load attempt, possibly including automatic WASM preloading before Play. */
export class LoadingAttempt {
  private readonly start = performance.now();
  private terminal = false;
  stage: string;
  data: Data = {};
  constructor(stage = 'wasm_download') { this.stage = stage; trackAnalytics('game_loading_started', { stage }); }
  loaded(): void { this.end('game_loaded'); }
  failed(category = 'unknown'): void { this.end('game_loading_failed', { stage: this.stage, error_category: category }); }
  private end(name: string, extra: Data = {}): void {
    if (this.terminal) return;
    this.terminal = true;
    trackAnalytics(name, { ...this.data, ...extra, loading_time_ms: Math.round(performance.now() - this.start) });
  }
}
