import { writable, get } from 'svelte/store';

const MAX_COMPARE = 4;

function createCompareStore() {
  const { subscribe, set, update } = writable<string[]>([]);

  // Helper to safely access localStorage
  function getLocalStorage() {
    if (typeof window !== 'undefined' && typeof localStorage !== 'undefined') {
      return localStorage;
    }
    return null;
  }

  // Load from localStorage on init
  const ls = getLocalStorage();
  if (ls) {
    try {
      const saved = ls.getItem('lazycat:compare');
      if (saved) {
        set(JSON.parse(saved));
      }
    } catch {
      set([]);
    }
  }

  return {
    subscribe,
    add: (productId: string) => {
      update((ids) => {
        if (ids.includes(productId)) return ids;
        if (ids.length >= MAX_COMPARE) return ids;
        const next = [...ids, productId];
        const ls = getLocalStorage();
        if (ls) {
          ls.setItem('lazycat:compare', JSON.stringify(next));
        }
        return next;
      });
    },
    remove: (productId: string) => {
      update((ids) => {
        const next = ids.filter((id) => id !== productId);
        const ls = getLocalStorage();
        if (ls) {
          ls.setItem('lazycat:compare', JSON.stringify(next));
        }
        return next;
      });
    },
    clear: () => {
      set([]);
      const ls = getLocalStorage();
      if (ls) {
        ls.removeItem('lazycat:compare');
      }
    },
    count: () => {
      let c = 0;
      subscribe((ids) => (c = ids.length))();
      return c;
    },
    has: (productId: string) => {
      let found = false;
      subscribe((ids) => (found = ids.includes(productId)))();
      return found;
    },
    set: (ids: string[]) => {
      set(ids);
      const ls = getLocalStorage();
      if (ls) {
        ls.setItem('lazycat:compare', JSON.stringify(ids));
      }
    },
  };
}

export const compareStore = createCompareStore();
