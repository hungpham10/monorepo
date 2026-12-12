import { describe, it, expect, beforeEach, vi } from 'vitest';
import { get } from 'svelte/store';
import { createCompareStore, compareStorageKey } from '../compareStore';

// jsdom mặc định có thể thiếu localStorage (opaque origin) — cài stub in-memory nếu cần.
class MemoryStorage implements Storage {
  private data = new Map<string, string>();
  get length() {
    return this.data.size;
  }
  clear() {
    this.data.clear();
  }
  getItem(key: string) {
    return this.data.get(key) ?? null;
  }
  setItem(key: string, value: string) {
    this.data.set(key, String(value));
  }
  removeItem(key: string) {
    this.data.delete(key);
  }
  key(index: number) {
    return [...this.data.keys()][index] ?? null;
  }
}

if (typeof localStorage === 'undefined') {
  vi.stubGlobal('localStorage', new MemoryStorage());
}

describe('compareStore', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('adds up to 4 ids and ignores duplicates', () => {
    const store = createCompareStore('petverse');
    store.add('p1');
    store.add('p1');
    store.add('p2');
    store.add('p3');
    store.add('p4');
    store.add('p5'); // vượt quá 4 → bỏ
    expect(store.ids()).toEqual(['p1', 'p2', 'p3', 'p4']);
    expect(store.count()).toBe(4);
    expect(store.has('p3')).toBe(true);
    expect(store.has('p5')).toBe(false);
  });

  it('lưu kèm product_type và phát hiện xung đột loại', () => {
    const store = createCompareStore('petverse');
    store.add({ id: 'p1', product_type: 'dry' });
    expect(store.entries()).toEqual([{ id: 'p1', product_type: 'dry' }]);
    expect(store.knownType()).toBe('dry');
    expect(store.conflictsWith('wet')).toBe(true);
    expect(store.conflictsWith('dry')).toBe(false);
    expect(store.conflictsWith('')).toBe(false);
  });

  it('toggle adds then removes', () => {
    const store = createCompareStore('petverse');
    store.toggle('p1');
    expect(store.has('p1')).toBe(true);
    store.toggle('p1');
    expect(store.has('p1')).toBe(false);
    expect(store.count()).toBe(0);
  });

  it('remove and clear persist correctly', () => {
    const store = createCompareStore('petverse');
    store.add('p1');
    store.add('p2');
    store.remove('p1');
    expect(store.ids()).toEqual(['p2']);
    expect(JSON.parse(localStorage.getItem(compareStorageKey('petverse'))!)).toEqual([
      { id: 'p2', product_type: '' },
    ]);

    store.clear();
    expect(store.count()).toBe(0);
    expect(localStorage.getItem(compareStorageKey('petverse'))).toBeNull();
  });

  it('separates tenants by slug key (no cross-tenant leak)', () => {
    const a = createCompareStore('petverse');
    const b = createCompareStore('other-shop');
    a.add('p1');
    expect(a.count()).toBe(1);
    expect(b.count()).toBe(0);
    expect(a.storageKey).toBe('lc.compare.petverse');
    expect(b.storageKey).toBe('lc.compare.other-shop');

    // Store mới cùng slug đọc lại từ đúng key.
    const a2 = createCompareStore('petverse');
    expect(a2.has('p1')).toBe(true);
  });

  it('migrates legacy lazycat:compare key once', () => {
    localStorage.setItem('lazycat:compare', JSON.stringify(['old1', 'old2']));
    const store = createCompareStore('petverse');
    expect(store.ids()).toEqual(['old1', 'old2']);
    expect(localStorage.getItem('lazycat:compare')).toBeNull();
    expect(JSON.parse(localStorage.getItem('lc.compare.petverse')!)).toEqual([
      { id: 'old1', product_type: '' },
      { id: 'old2', product_type: '' },
    ]);
  });

  it('đọc lại entries đã lưu (kèm type)', () => {
    localStorage.setItem(
      compareStorageKey('petverse'),
      JSON.stringify([{ id: 'a', product_type: 'wet' }]),
    );
    const store = createCompareStore('petverse');
    expect(store.entries()).toEqual([{ id: 'a', product_type: 'wet' }]);
  });
});
