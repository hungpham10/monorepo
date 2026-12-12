import { describe, it, expect, beforeEach } from 'vitest';
import { searchStore } from '../searchStore';
import type { Product } from '../../lib/mocks/products';

const mockProduct: Product = {
  id: 'p1',
  name: 'Royal Canin Hair & Skin',
  image_url: '/img.jpg',
  price: '~ 230.000đ/1kg',
  product_type: 'dry',
  life_stage: 'adult',
  health_needs: ['skin'],
  protein_pct: 71.4,
  carb_pct: 1.4,
  description: 'test',
};

describe('searchStore', () => {
  beforeEach(() => {
    searchStore.set({ results: [], searched: false, total: 0 });
  });

  it('initial state is empty and not searched', () => {
    let state: any;
    searchStore.subscribe((s) => (state = s))();
    expect(state.results).toEqual([]);
    expect(state.searched).toBe(false);
  });

  it('update sets results and searched=true', () => {
    searchStore.update(() => ({ results: [mockProduct], searched: true, total: 1 }));
    let state: any;
    searchStore.subscribe((s) => (state = s))();
    expect(state.results).toHaveLength(1);
    expect(state.results[0].id).toBe('p1');
    expect(state.searched).toBe(true);
  });

  it('update can clear results', () => {
    searchStore.update(() => ({ results: [mockProduct], searched: true, total: 1 }));
    searchStore.update(() => ({ results: [], searched: false, total: 0 }));
    let state: any;
    searchStore.subscribe((s) => (state = s))();
    expect(state.results).toEqual([]);
    expect(state.searched).toBe(false);
  });
});
