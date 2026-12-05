import { describe, it, expect } from 'vitest';
import {
  selectedByCategory,
  labelFor,
  applyFiltersToResults,
} from '../filterLogic';
import type { Product } from '../mocks/products';
import { filters } from '../mocks/filters';

const mk = (over: Partial<Product>): Product => ({
  id: 'p',
  name: 'p',
  image_url: '',
  price: '~ 100.000đ/1kg',
  brand: 'royal-canin',
  product_type: 'dry',
  life_stage: 'adult',
  health_needs: [],
  description: '',
  ...over,
});

const products: Product[] = [
  mk({ id: 'dry-adult-skin', product_type: 'dry', life_stage: 'adult', health_needs: ['skin'] }),
  mk({ id: 'wet-adult-kidney', product_type: 'wet', life_stage: 'adult', health_needs: ['kidney'], brand: 'whiskas' }),
  mk({ id: 'dry-senior-hairball', product_type: 'dry', life_stage: 'senior', health_needs: ['hairball'], brand: 'orijen' }),
];

describe('filterLogic', () => {
  it('selectedByCategory gom giá trị theo category', () => {
    expect(selectedByCategory(['dry', 'adult'], filters)).toEqual({
      product_type: ['dry'],
      life_stage: ['adult'],
    });
  });

  it('selectedByCategory trả object rỗng khi không chọn gì', () => {
    expect(selectedByCategory([], filters)).toEqual({});
  });

  it('labelFor đổi value sang nhãn hiển thị', () => {
    expect(labelFor('dry', filters)).toBe('Hạt khô');
    expect(labelFor('adult', filters)).toBe('Mèo trưởng thành');
    expect(labelFor('hairball', filters)).toBe('Hạn chế búi lông');
  });

  it('labelFor trả nguyên value nếu không tìm thấy', () => {
    expect(labelFor('khong-ton-tai', filters)).toBe('khong-ton-tai');
  });

  it('không chọn filter → trả nguyên danh sách', () => {
    expect(applyFiltersToResults(products, [], filters)).toHaveLength(3);
  });

  it('lọc theo product_type', () => {
    const r = applyFiltersToResults(products, ['wet'], filters);
    expect(r.map((p) => p.id)).toEqual(['wet-adult-kidney']);
  });

  it('lọc theo life_stage', () => {
    const r = applyFiltersToResults(products, ['senior'], filters);
    expect(r.map((p) => p.id)).toEqual(['dry-senior-hairball']);
  });

  it('lọc theo health_need (khớp phần tử trong mảng)', () => {
    const r = applyFiltersToResults(products, ['kidney'], filters);
    expect(r.map((p) => p.id)).toEqual(['wet-adult-kidney']);
  });

  it('kết hợp nhiều filter (AND giữa category, OR trong category)', () => {
    const r = applyFiltersToResults(products, ['dry', 'wet', 'adult'], filters);
    expect(r.map((p) => p.id)).toEqual(['dry-adult-skin', 'wet-adult-kidney']);
  });

  it('lọc theo brand (thương hiệu)', () => {
    expect(applyFiltersToResults(products, ['whiskas'], filters).map((p) => p.id)).toEqual(['wet-adult-kidney']);
    expect(applyFiltersToResults(products, ['orijen'], filters).map((p) => p.id)).toEqual(['dry-senior-hairball']);
  });

  it('kết hợp brand với loại thức ăn', () => {
    expect(
      applyFiltersToResults(products, ['royal-canin', 'dry'], filters).map((p) => p.id),
    ).toEqual(['dry-adult-skin']);
  });

  it('nhóm thương hiệu có đủ 18 brand (Figma) và nằm cuối', () => {
    const last = filters[filters.length - 1];
    expect(last.category).toBe('brand');
    expect(last.options).toHaveLength(18);
    expect(last.options[0].label).toBe('Royal Canin');
    expect(last.options[17].label).toBe('TEB! City');
  });

  it('labelFor trả nhãn thương hiệu', () => {
    expect(labelFor('royal-canin', filters)).toBe('Royal Canin');
    expect(labelFor('teb-city', filters)).toBe('TEB! City');
  });

  it('filter không khớp → danh sách rỗng', () => {
    expect(applyFiltersToResults(products, ['kitten'], filters)).toEqual([]);
  });
});
