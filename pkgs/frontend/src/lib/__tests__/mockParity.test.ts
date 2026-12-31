import { describe, it, expect, vi } from 'vitest';
import { fetchProducts, fetchCompare, fetchFilters } from '../api';
import { products } from '../mocks/products';
import { compareProducts } from '../mocks/compare';
import { filters } from '../mocks/filters';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

// Mock parity (F3.2): mock layer trả cùng shape mà REST client kỳ vọng.
// Bật mock tường minh vì app mặc định đã live/API.
vi.stubEnv('PUBLIC_USE_MOCK', 'true');

// Mock parity (F3.2): mock layer trả cùng shape mà REST client kỳ vọng.
describe('mock parity (mock shape == REST client shape)', () => {
  it('product list items expose the fields the UI reads', async () => {
    const res: any = await fetchProducts({ limit: 2 });
    expect(Array.isArray(res.items)).toBe(true);
    expect(typeof res.total).toBe('number');
    expect(typeof res.limit).toBe('number');
    expect(typeof res.offset).toBe('number');
    for (const item of res.items) {
      for (const field of ['id', 'name', 'image_url', 'price', 'brand', 'product_type', 'life_stage', 'health_needs']) {
        expect(item, `product missing ${field}`).toHaveProperty(field);
      }
    }
    expect(products.length).toBeGreaterThan(0);
  });

  it('compare items carry nutrition profile', async () => {
    const ids = compareProducts.slice(0, 2).map((p) => p.id);
    const items: any[] = await fetchCompare(ids);
    expect(items).toHaveLength(ids.length);
    for (const item of items) {
      expect(item).toHaveProperty('nutrition');
      for (const field of ['protein', 'fat', 'fiber', 'moisture', 'calcium', 'phosphorus']) {
        expect(item.nutrition, `nutrition missing ${field}`).toHaveProperty(field);
      }
    }
  });

  it('filters expose category + options with label/value', async () => {
    const categories: any[] = await fetchFilters();
    expect(categories.length).toBeGreaterThan(0);
    for (const category of categories) {
      expect(category).toHaveProperty('category');
      expect(Array.isArray(category.options)).toBe(true);
      for (const option of category.options) {
        expect(option).toHaveProperty('label');
        expect(option).toHaveProperty('value');
      }
    }
    expect(filters.length).toBeGreaterThan(0);
  });

  it('mock filters khớp demo snapshot backend (param/control/min/max/tone)', () => {
    const snap = JSON.parse(
      readFileSync(resolve(process.cwd(), 'demo/snapshot.json'), 'utf-8'),
    ) as { filters: typeof filters };
    expect(filters).toEqual(snap.filters);
  });
});
