import { writable, get } from 'svelte/store';

const MAX_COMPARE = 4;
/** Key cũ trước khi tách theo tenant — migrate một lần sang key theo slug. */
const LEGACY_KEY = 'lazycat:compare';

/** Storage key theo tenant: đổi tenant không lẫn danh sách so sánh. */
export function compareStorageKey(slug: string): string {
  return `lc.compare.${slug || 'default'}`;
}

function storage(): Storage | null {
  if (typeof window !== 'undefined' && typeof localStorage !== 'undefined') {
    return localStorage;
  }
  return null;
}

/** Slug của trang hiện tại từ meta `lc-api-base` (`/api/<slug>/v1`); mặc định 'default'. */
function slugFromPage(): string {
  if (typeof document === 'undefined') return 'default';
  const base =
    document.querySelector('meta[name="lc-api-base"]')?.getAttribute('content') ?? '';
  const match = base.match(/^\/api\/([a-z0-9-]+)\/v1/);
  return match ? match[1] : 'default';
}

function sanitize(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value.filter((v): v is string => typeof v === 'string').slice(0, MAX_COMPARE);
}

function readInitial(key: string): string[] {
  const ls = storage();
  if (!ls) return [];
  try {
    const raw = ls.getItem(key);
    if (raw) return sanitize(JSON.parse(raw));
    // Migrate một lần từ key cũ (chưa tách tenant).
    const legacy = ls.getItem(LEGACY_KEY);
    if (legacy) {
      const ids = sanitize(JSON.parse(legacy));
      ls.setItem(key, JSON.stringify(ids));
      ls.removeItem(LEGACY_KEY);
      return ids;
    }
  } catch {
    return [];
  }
  return [];
}

/** Tạo compare store gắn với một tenant slug (key `lc.compare.<slug>`). */
export function createCompareStore(slug: string = 'default') {
  const key = compareStorageKey(slug);
  const { subscribe, set, update } = writable<string[]>(readInitial(key));

  const persist = (ids: string[]) => {
    const ls = storage();
    if (ls) ls.setItem(key, JSON.stringify(ids));
  };

  const store = {
    subscribe,
    add: (productId: string) => {
      update((ids) => {
        if (ids.includes(productId) || ids.length >= MAX_COMPARE) return ids;
        const next = [...ids, productId];
        persist(next);
        return next;
      });
    },
    remove: (productId: string) => {
      update((ids) => {
        const next = ids.filter((id) => id !== productId);
        persist(next);
        return next;
      });
    },
    toggle: (productId: string) => {
      if (get({ subscribe }).includes(productId)) {
        store.remove(productId);
      } else {
        store.add(productId);
      }
    },
    clear: () => {
      set([]);
      storage()?.removeItem(key);
    },
    count: (): number => get({ subscribe }).length,
    has: (productId: string): boolean => get({ subscribe }).includes(productId),
    set: (ids: string[]) => {
      const next = sanitize(ids);
      set(next);
      persist(next);
    },
    slug,
    storageKey: key,
  };
  return store;
}

/** Singleton cho islands: slug lấy từ meta của trang (per-tenant). */
export const compareStore = createCompareStore(slugFromPage());
