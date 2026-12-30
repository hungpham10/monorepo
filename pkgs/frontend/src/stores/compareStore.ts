import { writable, get } from 'svelte/store';

const MAX_COMPARE = 2;
/** Key cũ trước khi tách theo tenant — migrate một lần sang key theo slug. */
const LEGACY_KEY = 'lazycat:compare';

/**
 * Một mục đã chọn để so sánh. `product_type` đi kèm để chặn so sánh khác loại
 * ngay phía client (Figma: "Không thể so sánh khác loại") mà không phải fetch.
 * Dữ liệu cũ (mảng string) migrate thành `product_type: ''` (chưa biết loại).
 */
export interface CompareEntry {
  id: string;
  product_type: string;
}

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

/** Slug của trang hiện tại từ meta `lc-api-base` (`/api/<slug>/<version>`); mặc định 'default'. */
function slugFromPage(): string {
  if (typeof document === 'undefined') return 'default';
  const base =
    document.querySelector('meta[name="lc-api-base"]')?.getAttribute('content') ?? '';
  const match = base.match(/^\/api\/([a-z0-9-]+)\/v\d+/);
  return match ? match[1] : 'default';
}

function toEntry(v: unknown): CompareEntry | null {
  if (typeof v === 'string' && v) return { id: v, product_type: '' };
  if (v && typeof v === 'object' && typeof (v as CompareEntry).id === 'string') {
    const e = v as CompareEntry;
    return { id: e.id, product_type: typeof e.product_type === 'string' ? e.product_type : '' };
  }
  return null;
}

function sanitize(value: unknown): CompareEntry[] {
  if (!Array.isArray(value)) return [];
  const out: CompareEntry[] = [];
  for (const v of value) {
    const e = toEntry(v);
    if (e && !out.some((x) => x.id === e.id)) out.push(e);
    if (out.length >= MAX_COMPARE) break;
  }
  return out;
}

function readInitial(key: string): CompareEntry[] {
  const ls = storage();
  if (!ls) return [];
  try {
    const raw = ls.getItem(key);
    if (raw) return sanitize(JSON.parse(raw));
    // Migrate một lần từ key cũ (chưa tách tenant).
    const legacy = ls.getItem(LEGACY_KEY);
    if (legacy) {
      const entries = sanitize(JSON.parse(legacy));
      ls.setItem(key, JSON.stringify(entries));
      ls.removeItem(LEGACY_KEY);
      return entries;
    }
  } catch {
    return [];
  }
  return [];
}

/** Tạo compare store gắn với một tenant slug (key `lc.compare.<slug>`). */
export function createCompareStore(slug: string = 'default') {
  const key = compareStorageKey(slug);
  const { subscribe, set, update } = writable<CompareEntry[]>(readInitial(key));

  const persist = (entries: CompareEntry[]) => {
    const ls = storage();
    if (ls) ls.setItem(key, JSON.stringify(entries));
  };

  const current = () => get({ subscribe });

  const store = {
    subscribe,
    /** Thêm entry (hoặc id thuần cho tương thích test cũ). Đã đủ 2 thì thay mục cũ nhất. */
    add: (input: string | CompareEntry) => {
      const entry = toEntry(input);
      if (!entry) return;
      update((entries) => {
        if (entries.some((e) => e.id === entry.id)) return entries;
        const next = [...entries, entry].slice(-MAX_COMPARE);
        persist(next);
        return next;
      });
    },
    remove: (productId: string) => {
      update((entries) => {
        const next = entries.filter((e) => e.id !== productId);
        persist(next);
        return next;
      });
    },
    toggle: (input: string | CompareEntry) => {
      const id = typeof input === 'string' ? input : input.id;
      if (current().some((e) => e.id === id)) {
        store.remove(id);
      } else {
        store.add(input);
      }
    },
    clear: () => {
      set([]);
      storage()?.removeItem(key);
    },
    count: (): number => current().length,
    has: (productId: string): boolean => current().some((e) => e.id === productId),
    /** Ids theo thứ tự đã chọn (cho API compare). */
    ids: (): string[] => current().map((e) => e.id),
    entries: (): CompareEntry[] => current(),
    /** Loại đã biết đầu tiên trong danh sách ('' nếu chưa có/legacy). */
    knownType: (): string => current().find((e) => e.product_type)?.product_type ?? '',
    /** True nếu `type` khác loại với mục đã chọn (loại đã biết). */
    conflictsWith: (type: string): boolean =>
      !!type && current().some((e) => e.product_type && e.product_type !== type),
    set: (entries: Array<string | CompareEntry>) => {
      const next = sanitize(entries);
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
