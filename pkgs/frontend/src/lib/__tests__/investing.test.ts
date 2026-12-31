import { describe, expect, it } from 'vitest';
import {
  candleLayout,
  formatMoney,
  formatPrice,
  formatRate,
  goldPricesByRegionPath,
  parseProvincePrices,
  aggregateStorePrices,
  goldBrandCode,
} from '../investing';

describe('format helpers', () => {
  it('formats gold price vi-VN without decimals', () => {
    expect(formatPrice(1_000_000)).toBe('1.000.000');
    expect(formatPrice(null)).toBe('—');
    expect(formatPrice(undefined)).toBe('—');
  });

  it('formats exchange money with 2 decimals', () => {
    expect(formatMoney('26368')).toBe('26.368,00');
  });

  it('formats bank rates or dash', () => {
    expect(formatRate(4.5)).toBe('4.50%');
    expect(formatRate(null)).toBe('—');
  });
});

describe('candleLayout', () => {
  it('maps high to top and low to bottom within padding', () => {
    const rects = candleLayout(
      [
        { t: 1, o: 10, h: 20, l: 0, c: 15, v: 1 },
        { t: 2, o: 15, h: 18, l: 5, c: 8, v: 1 },
      ],
      200,
      100,
      10,
    );
    expect(rects).toHaveLength(2);
    expect(rects[0].wickY1).toBeCloseTo(10);
    expect(rects[0].wickY2).toBeCloseTo(90);
    expect(rects[0].up).toBe(true);
    expect(rects[1].up).toBe(false);
    expect(rects[1].x).toBeGreaterThan(rects[0].x);
  });

  it('returns empty for no candles', () => {
    expect(candleLayout([], 100, 100)).toEqual([]);
  });
});


describe('regional gold prices API helpers', () => {
  it('builds by-province path with encoded region, pagination and degree', () => {
    expect(goldPricesByRegionPath('Hồ Chí Minh', null, 5)).toBe(
      '/prices/by-province/H%E1%BB%93%20Ch%C3%AD%20Minh?limit=5&degree=1000000',
    );
    expect(goldPricesByRegionPath('Hà Nội', '99002', 5)).toContain('&after=99002');
  });

  it('parses algorithm array response into table items and next cursor', () => {
    const parsed = parseProvincePrices([
      {
        prices: {
          data: {
            SJC: { buy: 15.28, sell: 15.48 },
            DOJI: { buy: '15.2', sell: '15.4' },
          },
          next_after: 99002,
        },
      },
    ]);
    expect(parsed.items).toEqual([
      { product: 'SJC', brandCode: 'SJC', buy: 15.28, sell: 15.48, store: 'SJC' },
      { product: 'DOJI', brandCode: 'DOJI', buy: 15.2, sell: 15.4, store: 'DOJI' },
    ]);
    expect(parsed.nextCursor).toBe('99002');
    expect(parseProvincePrices(null)).toEqual({ items: [], nextCursor: null });
  });

  it('keeps the highlighted product name and brand badge per store', () => {
    const parsed = parseProvincePrices([
      {
        prices: {
          data: {
            'VÀNG MI HỒNG': { buy: 1.317, sell: 1.332, product: 'SJC' },
            'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ PHÚ QUÝ': {
              buy: 0.1495,
              sell: 0.1541,
              product: 'Bạc miếng Phú Quý 999 1 lượng',
            },
            'TIỆM VÀNG HỒNG NGA': { buy: 1.29, sell: 1.32, product: 'Vàng miếng SJC' },
          },
          next_after: null,
        },
      },
    ]);
    expect(parsed.items[0]).toMatchObject({ store: 'VÀNG MI HỒNG', product: 'SJC', brandCode: 'MH' });
    expect(parsed.items[1]).toMatchObject({
      store: 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ PHÚ QUÝ',
      product: 'Bạc miếng Phú Quý 999 1 lượng',
      brandCode: 'Ag',
    });
    // Tiệm không thuộc thương hiệu quốc gia: badge theo sản phẩm.
    expect(parsed.items[2]).toMatchObject({ store: 'TIỆM VÀNG HỒNG NGA', brandCode: 'SJC' });
  });
});

describe('store price aggregation', () => {
  it('lấy giá mua/bán cao nhất trong các sản phẩm của tiệm', () => {
    const products = [
      { id: 1, name: 'Vàng miếng SJC', price: { buy: 15_260_000, sell: 15_460_000 } },
      { id: 2, name: 'SJC -Bán Lẻ', price: { buy: 15_500_000, sell: 15_900_000 } },
      { id: 3, name: 'NỮ TRANG 9999', price: { buy: 15_200_000, sell: 15_700_000 } },
    ];
    expect(aggregateStorePrices(products)).toEqual({
      buy: 15_500_000,
      sell: 15_900_000,
      product: 'SJC -Bán Lẻ',
    });
    expect(aggregateStorePrices([])).toBeNull();
  });

  it('bỏ sản phẩm tính theo kg và dòng lệch thang giá quá 3× trung vị', () => {
    const products = [
      { id: 1, name: 'Vàng miếng SJC', price: { buy: 15_260_000, sell: 15_460_000 } },
      { id: 2, name: 'Bạc thỏi 1Kilo', price: { buy: 39_866_568, sell: 41_093_232 } },
      { id: 3, name: 'Vàng 1KG', price: { buy: 1_290_000_000, sell: 1_320_000_000 } },
      { id: 4, name: 'NỮ TRANG 2 lượng', price: { buy: 155_000_000, sell: 159_000_000 } },
    ];
    expect(aggregateStorePrices(products)).toEqual({
      buy: 15_260_000,
      sell: 15_460_000,
      product: 'Vàng miếng SJC',
    });
  });
});
