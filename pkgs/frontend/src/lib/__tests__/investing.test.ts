import { describe, expect, it } from 'vitest';
import {
  candleLayout,
  formatMoney,
  formatPrice,
  formatRate,
  goldPricesByRegionPath,
  parseProvincePrices,
  pickStoreFlagshipProduct,
  goldProductRank,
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
      '/prices/by-province/H%E1%BB%93%20Ch%C3%AD%20Minh?limit=5&degree=10000000',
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

describe('gold product ranking', () => {
  it('prefers bullion over jewellery and silver', () => {
    expect(goldProductRank('VÀNG MIẾNG SJC')).toBeLessThan(goldProductRank('Vàng 999.9 phi SJC'));
    expect(goldProductRank('Nhẫn tròn Phú Quý 999.9')).toBeLessThan(
      goldProductRank('Nguyên liệu 99.99'),
    );
    expect(goldProductRank('Bạc miếng Phú Quý 999')).toBeLessThan(
      goldProductRank('NỮ TRANG 9999'),
    );
    expect(goldBrandCode('Bạc thỏi Phú Quý 999')).toBe('Ag');
    expect(goldBrandCode('Bạc miếng Phú Quý 999 1 lượng')).toBe('Ag');
    expect(goldBrandCode('Vàng 999.9 phi SJC')).toBe('AU');
    // Tên tiệm có "vàng bạc đá quý" không phải là bạc.
    expect(goldBrandCode('CÔNG TY VÀNG BẠC ĐÁ QUÝ SÀI GÒN - SJC')).toBe('SJC');
    expect(goldBrandCode('TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ DOJI')).toBe('DOJI');
  });

  it('picks one flagship product with a positive price', () => {
    const products = [
      { id: 1, name: 'NỮ TRANG 9999', price: { buy: 12_000_000, sell: 13_000_000 } },
      { id: 2, name: 'VÀNG MIẾNG SJC', price: { buy: 12_920_000, sell: 13_320_000 } },
      { id: 3, name: 'Nguyên liệu 99.99', price: { buy: 13_200_000, sell: 13_400_000 } },
      { id: 4, name: 'Không có giá', price: { buy: 0, sell: 0 } },
    ];
    expect(pickStoreFlagshipProduct(products)?.id).toBe(2);
    expect(pickStoreFlagshipProduct([])).toBeNull();
  });
});
