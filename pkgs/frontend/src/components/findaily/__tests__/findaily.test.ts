import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, fireEvent, cleanup, waitFor } from '@testing-library/svelte';
import StoreDirectory from '../StoreDirectory.svelte';
import CandleChart from '../CandleChart.svelte';
import ExchangeRateTable from '../ExchangeRateTable.svelte';
import RegionalPriceTable from '../RegionalPriceTable.svelte';
import GoldPriceTable from '../home/GoldPriceTable.svelte';

const stores = [
  {
    id: 1,
    name: 'SJC',
    locations: [{ province: 'Hồ Chí Minh' }, { province: 'Hà Nội' }],
    products: { data: [{ id: 1, name: 'Vàng SJC', price: { buy: 100, sell: 120 } }] },
  },
  {
    id: 2,
    name: 'DOJI',
    locations: [{ province: 'Hà Nội' }],
    products: { data: [] },
  },
];

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('StoreDirectory', () => {
  it('renders SSR stores and filters by search + province', async () => {
    const { container, findByText } = render(StoreDirectory, {
      props: { stores, provinces: ['Hà Nội', 'Hồ Chí Minh'] },
    });
    expect(await findByText('SJC')).toBeTruthy();
    expect(container.textContent).toContain('DOJI');

    const input = container.querySelector('#search') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'doji' } });
    expect(container.textContent).not.toContain('SJC');
    expect(container.textContent).toContain('DOJI');

    await fireEvent.input(input, { target: { value: '' } });
    const select = container.querySelector('#province-filter') as HTMLSelectElement;
    await fireEvent.change(select, { target: { value: 'Hồ Chí Minh' } });
    expect(container.textContent).toContain('SJC');
    expect(container.textContent).not.toContain('DOJI');
  });
});

describe('CandleChart', () => {
  it('renders SSR candles as SVG rects without fetching', async () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    const { container, findByText } = render(CandleChart, {
      props: {
        slug: 'findaily',
        initialCandles: [
          { t: 1, o: 10, h: 20, l: 0, c: 15, v: 1 },
          { t: 2, o: 15, h: 18, l: 5, c: 8, v: 1 },
        ],
      },
    });
    expect(await findByText(/Đóng:/)).toBeTruthy();
    expect(container.querySelectorAll('svg rect').length).toBe(2);
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it('reloads via investing REST when resolution changes', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: async () => ({ ohcl: [{ t: 3, o: 5, h: 9, l: 4, c: 7, v: 2 }] }),
    } as Response);
    const { container, findByText } = render(CandleChart, {
      props: { slug: 'findaily', initialCandles: [{ t: 1, o: 10, h: 20, l: 0, c: 15, v: 1 }] },
    });
    const select = container.querySelectorAll('select')[1] as HTMLSelectElement;
    await fireEvent.change(select, { target: { value: '1D' } });
    expect(await findByText(/Đóng:/)).toBeTruthy();
    const [url] = vi.mocked(fetch).mock.calls[0];
    expect(String(url)).toContain('/api/findaily/v1/investing/ohcl/candles/simplefx/XAUUSD');
    expect(String(url)).toContain('resolution=1D');
  });
});

describe('ExchangeRateTable', () => {
  it('loads rates from investing endpoint and renders rows', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: async () => ({ query: [{ currencyCode: 'USD', cash: '26000', sell: '26368' }] }),
    } as Response);
    const { findByText } = render(ExchangeRateTable, { props: { slug: 'findaily' } });
    expect(await findByText('USD')).toBeTruthy();
    expect(await findByText('26.368,00')).toBeTruthy();
    const [url] = vi.mocked(fetch).mock.calls[0];
    expect(String(url)).toContain(
      '/api/findaily/v2/investing/api-map/get-exchange-rate-from-vcb',
    );
  });
});


describe('RegionalPriceTable', () => {
  it('calls by-province API on mount and region change, with cursor pagination', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: async () => [
        {
          prices: {
            data: {
              'VÀNG MI HỒNG': { buy: 1.317, sell: 1.332, product: 'SJC' },
            },
            next_after: 99002,
          },
        },
      ],
    } as Response);

    const { container, findByText, findAllByText } = render(RegionalPriceTable, {
      props: {
        slug: 'findaily',
        regions: ['Hà Nội', 'Hồ Chí Minh'],
        initialStores: [],
      },
    });

    expect(await findByText('VÀNG MI HỒNG')).toBeTruthy();
    expect(await findAllByText('SJC')).not.toHaveLength(0);
    expect(container.textContent).toContain('1,32');
    const firstUrl = String(vi.mocked(fetch).mock.calls[0][0]);
    expect(firstUrl).toContain(
      `/api/findaily/v2/investing/prices/by-province/${encodeURIComponent('Hồ Chí Minh')}`,
    );
    expect(firstUrl).toContain('limit=5');
    expect(firstUrl).toContain('degree=10000000');

    const select = container.querySelector('select') as HTMLSelectElement;
    await fireEvent.change(select, { target: { value: 'Hà Nội' } });
    await waitFor(() => expect(vi.mocked(fetch).mock.calls.length).toBe(2));
    const regionUrl = String(vi.mocked(fetch).mock.calls[1][0]);
    expect(regionUrl).toContain(encodeURIComponent('Hà Nội'));
    expect(regionUrl).not.toContain('after=');

    const buttons = container.querySelectorAll('button');
    const nextButton = buttons[buttons.length - 1] as HTMLButtonElement;
    await fireEvent.click(nextButton);
    await waitFor(() => expect(vi.mocked(fetch).mock.calls.length).toBe(3));
    expect(String(vi.mocked(fetch).mock.calls[2][0])).toContain('after=99002');
  });
});

describe('GoldPriceTable', () => {
  const rows = Array.from({ length: 7 }, (_, i) => ({
    productId: i + 1,
    store: 'SJC',
    brandCode: i === 6 ? 'Ag' : 'SJC',
    name: `Sản phẩm ${i + 1}`,
    buy: 13 + i / 10,
    sell: 13.3 + i / 10,
    yesterdayBuy: null,
    yesterdaySell: null,
    diffBuyPct: null,
    diffSellPct: null,
    trendPct: null,
    trendData: [],
  }));

  it('phân trang 5 dòng/trang và giữ badge thương hiệu', async () => {
    const { container, findByText } = render(GoldPriceTable, {
      props: { slug: 'findaily', rows, productIds: [], host: 'findaily.local' },
    });
    expect(await findByText('Sản phẩm 1')).toBeTruthy();
    expect(container.textContent).toContain('Trang 1 trên 2');
    expect(container.textContent).not.toContain('Sản phẩm 6');

    await fireEvent.click(await findByText('Sau'));
    expect(await findByText('Sản phẩm 6')).toBeTruthy();
    expect(container.textContent).not.toContain('Sản phẩm 1');
    expect(container.textContent).toContain('Ag');
  });
});
