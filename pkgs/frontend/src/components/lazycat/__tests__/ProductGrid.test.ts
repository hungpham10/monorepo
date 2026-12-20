import { describe, it, expect, beforeEach } from 'vitest';
import { render } from '@testing-library/svelte';
import ProductGrid from '../ProductGrid.svelte';
import { searchStore } from '../../../stores/searchStore';
import type { Product } from '../../../lib/mocks/products';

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

describe('ProductGrid', () => {
  beforeEach(() => {
    searchStore.set({ results: [], searched: false, total: 0 });
  });

  it('không hiển thị gì khi chưa search', () => {
    const { container } = render(ProductGrid);
    expect(container.querySelector('.lc-product-grid')).toBeNull();
  });

  it('hiển thị sản phẩm + "N Sản phẩm" sau khi search', () => {
    searchStore.set({ results: [mockProduct], searched: true, total: 1 });
    const { getByText } = render(ProductGrid);
    expect(getByText('Royal Canin Hair & Skin')).toBeInTheDocument();
    expect(getByText('~ 230.000đ/1kg')).toBeInTheDocument();
    expect(getByText('1 Sản phẩm')).toBeInTheDocument();
  });

  it('hiển thị initialProducts + initialTotal khi SSR (chưa searched)', () => {
    searchStore.set({ results: [], searched: false, total: 0 });
    const { getByText } = render(ProductGrid, {
      props: { initialProducts: [mockProduct], initialTotal: 24 },
    });
    expect(getByText('Royal Canin Hair & Skin')).toBeInTheDocument();
    expect(getByText('24 Sản phẩm')).toBeInTheDocument();
  });

  it('hiển thị thông báo khi kết quả rỗng', () => {
    searchStore.set({ results: [], searched: true, total: 0 });
    const { getByText } = render(ProductGrid);
    expect(getByText('Chưa có sản phẩm nào phù hợp.')).toBeInTheDocument();
  });
});
