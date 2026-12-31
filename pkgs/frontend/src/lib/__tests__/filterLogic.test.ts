import { describe, it, expect } from 'vitest';
import {
  selectedByCategory,
  labelFor,
  priceRangeFor,
  parsePriceValue,
  matchesPrice,
  paramsFromSelection,
  searchPageUrl,
  mergeUrlFilters,
  activeSelectionForDisplay,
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

describe('mergeUrlFilters', () => {
  it('mergeUrlFilters đổ giá trị URL không có trong catalog vào byCat', () => {
    const byCat = selectedByCategory([], filters);
    // catalog thiếu `appetite` nhưng URL có → vẫn phải gửi lên server.
    const out = mergeUrlFilters(byCat, {
      health_need: 'appetite',
      type: 'wet',
    });
    expect(out.health_need).toEqual(['appetite']);
    expect(out.product_type).toEqual(['wet']);
  });

  it('mergeUrlFilters giữ giá trị đã chọn từ catalog trước', () => {
    const byCat = selectedByCategory(['dry'], filters);
    const out = mergeUrlFilters(byCat, { type: 'wet' });
    // selected (dry) đã có product_type → không bị URL (wet) ghi đè.
    expect(out.product_type).toEqual(['dry']);
  });

  it('mergeUrlFilters giữ value lạ cùng nhóm URL composite (wet,treat)', () => {
    const byCat = selectedByCategory(['wet'], filters);
    const out = mergeUrlFilters(byCat, { type: 'wet,treat' });
    expect(out.product_type).toEqual(['wet', 'treat']);
  });

  it('mergeUrlFilters bỏ qua param lọc rỗng', () => {
    const byCat = selectedByCategory([], filters);
    const out = mergeUrlFilters(byCat, { health_need: '' });
    expect(out.health_need).toBeUndefined();
  });
});

describe('activeSelectionForDisplay', () => {
  it('hiện value URL lạ (appetite) như chip active', () => {
    // Catalog không có appetite nhưng URL có → phải vẫn hiện chip để giải thích
    // vì sao kết quả rỗng, thay vì trông như "không lọc".
    const out = activeSelectionForDisplay([], { health_need: 'appetite', type: 'wet' });
    expect(out).toEqual(['appetite', 'wet']);
  });

  it('giữ catalog trước, không lặp value', () => {
    const out = activeSelectionForDisplay(['dry', 'kidney'], { health_need: 'kidney' });
    expect(out).toEqual(['dry', 'kidney']);
  });

  it('bỏ qua param rỗng và q', () => {
    const out = activeSelectionForDisplay([], { health_need: '', type: '', q: 'mèo' });
    expect(out).toEqual([]);
  });

  it('không hiện URL value xung đột với category đã chọn', () => {
    const out = activeSelectionForDisplay(['kidney'], { health_need: 'sensitive' }, filters);
    expect(out).toEqual(['kidney']);
  });

  it('labelFor lấy nhãn từ catalog backend cho mọi value (kể cả chip home cũ)', () => {
    expect(labelFor('sensitive', filters)).toBe('Bụng nhạy cảm');
    // Snapshot/backend label cho appetite là "Kích thích ăn uống".
    expect(labelFor('appetite', filters)).toBe('Kích thích ăn uống');
    // Value không có trong catalog → raw value (không fallback hardcode nào).
    expect(labelFor('khong-co', filters)).toBe('khong-co');
  });
});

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
    expect(labelFor('adult', filters)).toBe('Trưởng thành');
    expect(labelFor('hairball', filters)).toBe('Búi lông');
  });

  it('labelFor trả nguyên value nếu không tìm thấy', () => {
    expect(labelFor('khong-ton-tai', filters)).toBe('khong-ton-tai');
  });

  it('priceRangeFor đọc min/max từ option trong catalog', () => {
    expect(priceRangeFor('lt-50k', filters)).toEqual({ min: 0, max: 50000 });
    expect(priceRangeFor('50k-150k', filters)).toEqual({ min: 50000, max: 150000 });
    expect(priceRangeFor('150k-350k', filters)).toEqual({ min: 150000, max: 350000 });
    expect(priceRangeFor('350k-700k', filters)).toEqual({ min: 350000, max: 700000 });
    expect(priceRangeFor('nope', filters)).toBeUndefined();
    // Không catalog → không map cứng, trả undefined.
    expect(priceRangeFor('lt-50k')).toBeUndefined();
  });

  it('parsePriceValue lấy số đầu tiên, bỏ "/1kg"', () => {
    expect(parsePriceValue('~ 230.000đ/1kg')).toBe(230000);
    expect(parsePriceValue('230.000đ')).toBe(230000);
    expect(parsePriceValue('~ 41.000đ/1 lon')).toBe(41000);
    expect(parsePriceValue('')).toBeUndefined();
  });

  it('matchesPrice đúng cận dưới, loại cận trên', () => {
    const range = priceRangeFor('50k-150k', filters)!;
    expect(matchesPrice('50.000đ', range)).toBe(true);
    expect(matchesPrice('149.000đ', range)).toBe(true);
    expect(matchesPrice('150.000đ', range)).toBe(false);
    expect(matchesPrice('41.000đ', range)).toBe(false);
  });

  it('nhóm thương hiệu khớp demo snapshot backend và nằm cuối', () => {
    const last = filters[filters.length - 1];
    expect(last.category).toBe('brand');
    expect(last.options).toHaveLength(12);
    expect(last.options[0].label).toBe('Cesar');
    expect(last.options[11].label).toBe('Whiskas');
  });

  it('labelFor trả nhãn thương hiệu', () => {
    expect(labelFor('Royal Canin', filters)).toBe('Royal Canin');
    expect(labelFor('Whiskas', filters)).toBe('Whiskas');
  });

  it('paramsFromSelection gom q + filter (OR bằng dấu phẩy, price 1 bucket)', () => {
    expect(paramsFromSelection(' mèo ', ['dry', 'wet', 'kidney', '50k-150k'], filters)).toEqual({
      q: 'mèo',
      type: 'dry,wet',
      health_need: 'kidney',
      price: '50k-150k',
    });
    expect(paramsFromSelection('', [], filters)).toEqual({});
  });

  it('searchPageUrl dựng URL /search cho home submit', () => {
    expect(searchPageUrl('/search', 'hạt', [], filters)).toBe('/search?q=h%E1%BA%A1t');
    expect(searchPageUrl('/search', '', ['kidney'], filters)).toBe('/search?health_need=kidney');
    expect(searchPageUrl('/search', '', [], filters)).toBe('/search');
  });
});
