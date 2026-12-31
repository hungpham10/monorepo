import { describe, it, expect, beforeAll, afterAll, vi } from 'vitest';
import {
  selectNationalProducts,
  selectNationalStoreProducts,
  buildGoldRows,
  buildSummary,
  buildGoldRowsFromMarket,
  buildSummaryFromMarket,
  buildRegionRows,
  buildExchangeRates,
  buildWorldSummary,
  usdSellRateFromRows,
  formatTableDate,
  formatStamp,
  type Store,
  type HomeGoldRow,
} from '../findaily-home';

// Mốc thời gian cố định (giờ VN 2026-12-23 08:36 UTC) để test không phụ thuộc
// ngày chạy: NOW là "hôm nay", NOW - DAY là "hôm qua".
const NOW = 1798014963;
const DAY = 86400;

// `buildGoldRows`/`buildSummary` chia mốc ngày bằng `Date.now()`, nên phải
// ghim cả đồng hồ hệ thống tại NOW — chỉ khai báo hằng số là chưa đủ, chạy
// sang ngày khác thì "hôm qua" trôi.
beforeAll(() => {
  vi.useFakeTimers();
  vi.setSystemTime(NOW * 1000);
});

afterAll(() => {
  vi.useRealTimers();
});

function store(
  id: number,
  name: string,
  province: string,
  products: { name: string; buy: number; sell: number }[],
): Store {
  return {
    id,
    name,
    locations: [{ province }],
    products: {
      data: products.map((p) => ({
        id: 1000 + id,
        name: p.name,
        // giá lưu nguyên VND/lượng (ví dụ 152.800.000), goldUnitPrice sẽ đổi sang triệu/chỉ
        price: { buy: p.buy, sell: p.sell },
      })),
    },
  };
}

describe('selectNationalProducts', () => {
  it('dedeps by product name and keeps priority brands first', () => {
    const stores = [
      store(1, 'SJC', 'Hà Nội', [
        { name: 'Vàng miếng SJC', buy: 152_000_000, sell: 154_000_000 },
      ]),
      store(2, 'DOJI', 'Hồ Chí Minh', [
        { name: 'Vàng miếng SJC', buy: 151_000_000, sell: 153_000_000 },
        { name: 'Vàng nhẫn DOJI 24K', buy: 151_000_000, sell: 153_000_000 },
      ]),
      store(3, 'Lẻ', 'Hà Nội', [
        { name: 'Vàng lẻ không uy tín', buy: 100_000_000, sell: 101_000_000 },
      ]),
    ];
    const rows = selectNationalProducts(stores);
    expect(rows.map((r) => r.product.name)).toEqual([
      'Vàng miếng SJC',
      'Vàng nhẫn DOJI 24K',
      'Vàng lẻ không uy tín',
    ]);
    // cùng tên 'Vàng miếng SJC' → chỉ giữ tiệm đầu tiên theo ưu tiên (SJC trước DOJI)
    const sjc = rows.find((r) => r.product.name === 'Vàng miếng SJC');
    expect(sjc?.store.name).toBe('SJC');
  });

  it('bỏ qua sản phẩm không có giá dương', () => {
    const stores = [
      store(1, 'SJC', 'Hà Nội', [
        { name: 'Vàng SJC', buy: 0, sell: 154_000_000 },
        { name: 'Vàng SJC 2', buy: 152_000_000, sell: 0 },
        { name: 'Vàng SJC 3', buy: 152_000_000, sell: 154_000_000 },
      ]),
    ];
    const rows = selectNationalProducts(stores);
    expect(rows.map((r) => r.product.name)).toEqual(['Vàng SJC 3']);
  });

  it('giữ nguyên limit', () => {
    const stores = [
      store(1, 'A', 'Hà Nội', [{ name: 'Sản phẩm A', buy: 1, sell: 2 }]),
      store(2, 'B', 'Hà Nội', [{ name: 'Sản phẩm B', buy: 1, sell: 2 }]),
    ];
    expect(selectNationalProducts(stores, 1).length).toBe(1);
  });
});

describe('buildGoldRows', () => {
  it('đổi đơn vị VND/lượng sang triệu đồng/chỉ và tính diff/trend', () => {
    const items = [
      {
        product: { id: 1, name: 'Vàng miếng SJC', price: { buy: 142_500_000, sell: 146_500_000 } },
        store: { name: 'SJC' },
      },
    ];
    const history = new Map([
      [
        1,
        [
          { t: NOW - 6 * DAY, buy: 140_000_000, sell: 142_000_000 }, // 6 ngày trước
          { t: NOW - DAY, buy: 141_000_000, sell: 145_000_000 }, // hôm qua
          { t: NOW, buy: 142_500_000, sell: 146_500_000 }, // hôm nay
        ],
      ],
    ]);
    const rows = buildGoldRows(items, history);
    expect(rows.length).toBe(1);
    const row = rows[0];
    expect(row.buy).toBeCloseTo(14.25, 1);
    expect(row.sell).toBeCloseTo(14.65, 1);
    expect(row.yesterdayBuy).toBeCloseTo(14.1, 1);
    expect(row.diffBuyPct).toBeCloseTo(((14.25 - 14.1) / 14.1) * 100, 2);
    expect(row.trendData.length).toBeGreaterThan(0);
    // Xu hướng 7 ngày tính trên điểm cuối của ngày đã khép kì (hôm qua) so với cũ nhất.
    expect(row.trendPct).toBeCloseTo(((14.1 - 14.0) / 14.0) * 100, 2);
  });

  it('trả "—" tương ứng khi thiếu lịch sử (diffPct null, trendData rỗng)', () => {
    const items = [
      {
        product: { id: 2, name: 'Vàng X', price: { buy: 13_000_000, sell: 132_000_000 } },
        store: { name: 'X' },
      },
    ];
    const rows = buildGoldRows(items, new Map());
    expect(rows[0].yesterdayBuy).toBeNull();
    expect(rows[0].diffBuyPct).toBeNull();
    expect(rows[0].trendPct).toBeNull();
    expect(rows[0].trendData).toEqual([]);
  });
});

describe('buildSummary', () => {
  it('lấy sản phẩm SJC làm thẻ VN và tính diff từ lịch sử', () => {
    const items = [
      {
        product: { id: 1, name: 'Vàng miếng SJC', price: { buy: 142_500_000, sell: 146_500_000 } },
        store: { name: 'SJC' },
      },
    ];
    const history = new Map([
      [
        1,
        [{ t: NOW - DAY, buy: 141_000_000, sell: 145_000_000 }],
      ],
    ]);
    const summary = buildSummary(items, history);
    expect(summary.vn.buy).toBe('14,25');
    expect(summary.vn.sell).toBe('14,65');
    expect(summary.vn.diffBuy).toMatch(/▲/);
    expect(summary.vn.diffSell).toMatch(/▲/);
  });

  it('không có sản phẩm → toàn bộ là "—"', () => {
    const summary = buildSummary([], new Map());
    expect(summary.vn.buy).toBe('—');
    expect(summary.vn.sell).toBe('—');
    expect(summary.vn.diffBuy).toBe('—');
    expect(summary.world.price).toBe('-');
  });
});

describe('buildRegionRows', () => {
  it('nhóm theo tỉnh và sắp xếp theo ưu tiên thương hiệu', () => {
    const stores = [
      store(1, 'DOJI', 'Hà Nội', [{ name: 'Vàng nhẫn DOJI 24K', buy: 151_000_000, sell: 153_000_000 }]),
      store(2, 'SJC', 'Hà Nội', [{ name: 'Vàng miếng SJC', buy: 152_000_000, sell: 154_000_000 }]),
    ];
    const byProvince = buildRegionRows(stores);
    const rows = byProvince.get('Hà Nội')!;
    expect(rows.map((r) => r.product)).toEqual(['Vàng miếng SJC', 'Vàng nhẫn DOJI 24K']);
    expect(rows[0].buy).toBeCloseTo(15.2, 1);
  });
});

describe('buildExchangeRates', () => {
  it('lọc bỏ mã không có cash và định dạng 2 số lẻ', () => {
    const rows = [
      { currencyCode: 'USD', cash: '26090', sell: '26440' },
      { currencyCode: 'EUR', cash: '', sell: '' },
      { currencyCode: 'JPY', cash: 0, sell: 167 },
    ];
    const items = buildExchangeRates(rows as any);
    expect(items.map((i) => i.code)).toEqual(['USD']);
    expect(items[0].cash).toBe('26.090,00');
    expect(items[0].name).toBe('Đô la Mỹ');
  });
});

describe('world gold summary', () => {
  it('formats USD/oz, diff vs prev close and converts to VND/oz', () => {
    const world = buildWorldSummary(2032.5, 2000, 26440);
    expect(world.price).toBe('2,032.50');
    expect(world.diff).toBe('▲ 32.50');
    expect(world.percent).toBe('1.63%');
    expect(world.convertedVnd).toBe(
      Math.round(2032.5 * 26440).toLocaleString('vi-VN', { maximumFractionDigits: 0 }),
    );
  });

  it('keeps placeholders when candle price or USD rate is missing', () => {
    expect(buildWorldSummary(undefined, 2000, 26440)).toMatchObject({
      price: '-',
      diff: '-',
      percent: '0%',
      convertedVnd: '0',
    });
    expect(buildWorldSummary(2032.5, 2000, null).convertedVnd).toBe('0');
  });

  it('extracts USD sell rate from VCB rows', () => {
    expect(
      usdSellRateFromRows([
        { currencyCode: 'EUR', sell: '28700' },
        { currencyCode: 'USD', sell: '26,440.50' },
      ]),
    ).toBe(26440.5);
    expect(usdSellRateFromRows([{ currencyCode: 'EUR', sell: '28700' }])).toBeNull();
  });
});

describe('formatTableDate / formatStamp', () => {
  it('định dạng theo múi giờ địa phương của môi trường chạy', () => {
    const d = new Date(2026, 6, 5, 17, 16);
    expect(formatTableDate(d)).toMatch(/\d\/\d\/\d{4}/);
    expect(formatStamp(d)).toMatch(/^\d{2}:\d{2} - \d{1,2}\/\d{1,2}\/\d{4}$/);
  });
});
describe('GraphQL goldMarketList builders', () => {
  const market = [
    {
      product: 99005,
      type: 'Vàng SJC 1 lượng',
      description: 'Vàng SJC 1 lượng',
      buy: '15.28',
      sell: '15.48',
      yesterdayBuy: '15.24',
      yesterdaySell: '15.44',
      trend: '+1.2%',
      trendData: [15.1, 15.24, 15.28],
    },
    {
      product: 99004,
      type: 'Vàng nhẫn DOJI 24K',
      description: 'Vàng nhẫn DOJI 24K',
      buy: '15.17',
      sell: '15.35',
      yesterdayBuy: '15.14',
      yesterdaySell: '15.31',
      trend: '+0.5%',
      trendData: [15.05, 15.14, 15.17],
    },
    {
      // cùng tên SJC → bị dedupe
      product: 99001,
      description: 'Vàng SJC 1 lượng',
      buy: '15.3',
      sell: '15.5',
      trend: '+0.1%',
      trendData: [],
    },
  ];

  it('maps GraphQL market rows preserving unit, diff, trend and priority', () => {
    const rows = buildGoldRowsFromMarket(market);
    expect(rows.map((r) => r.productId)).toEqual([99005, 99004]);
    const sjc = rows[0];
    expect(sjc.name).toBe('Vàng SJC 1 lượng');
    expect(sjc.brandCode).toBe('SJC');
    expect(sjc.buy).toBeCloseTo(15.28, 2);
    expect(sjc.sell).toBeCloseTo(15.48, 2);
    expect(sjc.yesterdayBuy).toBeCloseTo(15.24, 2);
    expect(sjc.diffBuyPct).toBeCloseTo(((15.28 - 15.24) / 15.24) * 100, 2);
    expect(sjc.trendPct).toBeCloseTo(1.2, 2);
    expect(sjc.trendData).toEqual([15.1, 15.24, 15.28]);
  });

  it('builds VN summary from the SJC market row', () => {
    const summary = buildSummaryFromMarket(market);
    expect(summary.vn.buy).toBe('15,28');
    expect(summary.vn.sell).toBe('15,48');
    expect(summary.vn.diffBuy).toMatch(/▲/);
    expect(summary.world.price).toBe('-');
  });

  it('returns empty summary when no market entries', () => {
    const summary = buildSummaryFromMarket([]);
    expect(summary.vn.buy).toBe('—');
    expect(summary.vn.diffSell).toBe('—');
  });
});

describe('selectNationalStoreProducts', () => {
  it('keeps one flagship product per national brand/category', () => {
    const stores = [
      store(22, 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ PHÚ QUÝ', 'Hà Nội', [
        { name: 'Vàng miếng 9999', buy: 12_920_000, sell: 13_280_000 },
        { name: 'Vàng miếng 9999', buy: 12_920_000, sell: 13_280_000 },
        { name: 'Nhẫn tròn Phú Quý 999.9', buy: 12_920_000, sell: 13_280_000 },
        { name: 'Bạc thỏi Phú Quý 999', buy: 1_495_000, sell: 1_541_000 },
      ]),
      store(47, 'CÔNG TY TNHH BẢO TÍN MINH CHÂU', 'Hà Nội', [
        { name: 'Vàng miếng 9999', buy: 12_950_000, sell: 13_350_000 },
        { name: 'Trang sức 9999', buy: 12_000_000, sell: 13_000_000 },
      ]),
      store(9, 'Tiệm vàng thường', 'Hà Nội', [
        { name: 'Vàng miếng 9999', buy: 12_900_000, sell: 13_300_000 },
      ]),
    ];
    const items = selectNationalStoreProducts(stores as never, 10);
    const names = items.map((i) => i.product.name);
    expect(names).toContain('Vàng miếng 9999 Phú Quý');
    expect(names).toContain('Vàng miếng 9999 Bảo Tín');
    expect(names).toContain('Bạc thỏi Phú Quý 999');
    expect(names).not.toContain('Vàng miếng 9999');
    expect(items).toHaveLength(4);
    expect(items.find((i) => i.product.name?.includes('Bảo Tín'))?.store.name).toContain('BẢO TÍN');
  });

  it('bỏ trang sức/nữ trang và ưu tiên giá niêm yết hơn giá bán lẻ', () => {
    const stores = [
      store(3, 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ DOJI', 'Hà Nội', [
        { name: 'NỮ TRANG 9999 - BÁN LẺ', buy: 13_700_000, sell: 14_200_000 },
        { name: 'SJC -Bán Lẻ', buy: 14_550_000, sell: 14_850_000 },
        { name: 'VÀNG MIẾNG SJC', buy: 12_920_000, sell: 13_320_000 },
        { name: 'NHẪN TRÒN 9999 HƯNG THỊNH VƯỢNG', buy: 12_850_000, sell: 13_300_000 },
      ]),
      store(1, 'AJC - CÔNG TY CỔ PHẦN VÀNG BẠC ĐÁ QUÝ ASEAN', 'Hà Nội', [
        { name: 'Miếng SJC Hà Nội', buy: 12_920_000, sell: 13_320_000 },
      ]),
    ];
    const items = selectNationalStoreProducts(stores, 10);
    const names = items.map((i) => String(i.product.name));
    expect(names).toEqual(['VÀNG MIẾNG SJC', 'NHẪN TRÒN 9999 HƯNG THỊNH VƯỢNG DOJI']);
    expect(items.every((i) => !String(i.store.name).includes('AJC'))).toBe(true);
  });

  it('gộp cùng một sản phẩm thương hiệu bán ở nhiều tiệm, ưu tiên tiệm của thương hiệu', () => {
    const stores = [
      store(22, 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ PHÚ QUÝ', 'Hà Nội', [
        { name: 'Vàng miếng SJC', buy: 12_920_000, sell: 13_320_000 },
      ]),
      store(18, 'VÀNG MI HỒNG', 'Hà Nội', [
        { name: 'SJC', buy: 13_170_000, sell: 13_320_000 },
      ]),
      store(23, 'CÔNG TY VÀNG BẠC ĐÁ QUÝ SÀI GÒN - SJC', 'Hà Nội', [
        { name: 'Vàng SJC 1 lượng', buy: 12_900_000, sell: 13_300_000 },
      ]),
    ];
    const items = selectNationalStoreProducts(stores, 10);
    const sjcRows = items.filter((i) => String(i.product.name).toLowerCase().includes('sjc'));
    expect(sjcRows).toHaveLength(1);
    expect(sjcRows[0].store.name).toContain('SÀI GÒN');
  });

  it('bảng quốc gia với dữ liệu thật: vàng miếng, nhẫn, nguyên liệu, bạc và tiệm khác', () => {
    const stores = [
      store(3, 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ DOJI', 'Hà Nội', [
        { name: 'SJC -Bán Lẻ', buy: 14_550_000, sell: 14_850_000 },
        { name: 'VÀNG MIẾNG SJC', buy: 12_920_000, sell: 13_320_000 },
        { name: 'NHẪN TRÒN 9999 HƯNG THỊNH VƯỢNG', buy: 12_850_000, sell: 13_300_000 },
        { name: 'GIÁ NGUYÊN LIỆU 10K', buy: 4_450_000, sell: 5_450_000 },
        { name: 'NỮ TRANG 9999 - BÁN LẺ', buy: 13_700_000, sell: 14_200_000 },
      ]),
      store(22, 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ PHÚ QUÝ', 'Hà Nội', [
        { name: 'Phú Quý 1 Lượng 999.9', buy: 12_920_000, sell: 13_280_000 },
        { name: 'Bạc miếng Phú Quý 999 1 lượng', buy: 1_495_000, sell: 1_541_000 },
        { name: 'Vàng 999.9 phi SJC', buy: 11_500_000, sell: 13_050_000 },
      ]),
      store(18, 'VÀNG MI HỒNG', 'Hà Nội', [
        { name: '999', buy: 13_170_000, sell: 13_320_000 },
      ]),
    ];
    const rows = selectNationalStoreProducts(stores, 10);
    const names = rows.map((r) => String(r.product.name));
    expect(names).toContain('VÀNG MIẾNG SJC');
    expect(names.some((n) => n.includes('Bán Lẻ'))).toBe(false);
    expect(names.some((n) => n.includes('10K'))).toBe(false);
    expect(names.some((n) => n.includes('phi SJC'))).toBe(false);
    expect(names).toContain('Bạc miếng Phú Quý 999 1 lượng');
    expect(names).toContain('999 Mi Hồng');
    expect(rows.find((r) => String(r.product.name).startsWith('Bạc'))).toBeTruthy();
  });

  it('loại sản phẩm lệch thang giá (kg/chỉ) nhưng giữ dữ liệu theo lượng', () => {
    const stores = [
      store(2, 'ANCARAT', 'Hà Nội', [
        { name: 'Vàng Bắc Sư Tử 9999 (1 lượng)', buy: 133_400_000, sell: 129_400_000 },
      ]),
      store(3, 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ DOJI', 'Hà Nội', [
        { name: 'VÀNG MIẾNG SJC', buy: 12_920_000, sell: 13_320_000 },
      ]),
    ];
    const names = selectNationalStoreProducts(stores, 10).map((i) => String(i.product.name));
    expect(names).toEqual(['VÀNG MIẾNG SJC']);

    // Dữ liệu seed theo VND/lượng (~150 triệu) vẫn được giữ nguyên.
    const perLuong = [
      store(23, 'CÔNG TY VÀNG BẠC ĐÁ QUÝ SÀI GÒN - SJC', 'Hà Nội', [
        { name: 'Vàng SJC 1 lượng', buy: 152_800_000, sell: 154_800_000 },
      ]),
      store(3, 'TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ DOJI', 'Hà Nội', [
        { name: 'Vàng nhẫn DOJI 24K', buy: 151_900_000, sell: 153_700_000 },
      ]),
    ];
    expect(selectNationalStoreProducts(perLuong, 10)).toHaveLength(2);
  });
});
