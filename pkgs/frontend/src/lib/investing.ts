//! Client cho API investing của tenant findaily
//! (`/api/<slug>/v{1,2}/investing/*`): v1 là OHCL candles, v2 là
//! stores/prices/symbols và các bản ghi `sys_api_map`.
//!
//! SSR: gọi thẳng backend qua internal base (pattern `lib/graphql.ts`:
//! base-only env runtime, Host header = host tenant để nginx resolve đúng
//! tenant) — không qua origin công khai. Island (browser): gọi same-origin
//! `/api/<slug>/<version>/investing/*` (version do feature quyết định).
//!
//! Shape response giữ contract của algorithm (`{ohcl|stores|prices|query}`)
//! để port component từ finpathvn ít thay đổi nhất.

import { graphqlFetch } from './graphql';

const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;

/** Major của investing API: v1 = OHCL candles, v2 = stores/prices + rates. */
export type InvestingApiVersion = 'v1' | 'v2';

export interface Price {
  buy: number;
  sell: number;
  diff?: [number, number] | null;
  timestamp?: number | null;
}

export interface StoreLocation {
  address?: string | null;
  district?: string | null;
  province?: string | null;
  latitude?: number | null;
  longitude?: number | null;
}

export interface StoreProduct {
  id?: number | null;
  name?: string | null;
  price?: Price | null;
  symbol?: string | null;
}

export interface Store {
  id?: number | null;
  name?: string | null;
  price?: Price | null;
  locations?: StoreLocation[] | null;
  products?: { data?: StoreProduct[]; next_after?: number | null } | null;
}

export interface Candle {
  t: number;
  o: number;
  h: number;
  l: number;
  c: number;
  v: number;
}

export interface BankRate {
  bank: string;
  channel: number;
  rate_1?: number | null;
  rate_3?: number | null;
  rate_6?: number | null;
  rate_9?: number | null;
  rate_12?: number | null;
}

export interface ExchangeRateRow {
  currencyCode?: string;
  cash?: string | number;
  sell?: string | number;
  [key: string]: unknown;
}

/** Phản hồi endpoint `/prices/by-products/{ids}` (dùng poller trang chủ). */
export interface ByProductsResponse {
  prices: {
    data: Record<
      string,
      { buy: number; sell: number; diffBuyPct?: number; diffSellPct?: number }
    >;
  };
}

/** `1000000` → `1.000.000` (giá vàng Việt Nam không lấy phần thập phân). */
export function formatPrice(value: unknown): string {
  if (value === null || value === undefined || value === '') return '—';
  const n = Number(value);
  return Number.isNaN(n) ? '—' : n.toLocaleString('vi-VN');
}

/** Tỷ giá ngoại tệ: 2 số lẻ như bản gốc (`formatMoney` bên finpathvn). */
export function formatMoney(value: unknown): string {
  if (value === null || value === undefined || value === '') return '—';
  const n = Number(value);
  return Number.isNaN(n)
    ? String(value)
    : n.toLocaleString('vi-VN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

export function formatRate(value?: number | null): string {
  return value === null || value === undefined ? '—' : `${Number(value).toFixed(2)}%`;
}

/** Giá vàng lưu trong DB là VND/lượng. Bảng FinDaily hiển thị theo
 *  triệu đồng/chỉ (1 lượng = 10 chỉ) nên chia 10.000.000. */
export function goldUnitPrice(raw: unknown): number {
  const n = Number(raw);
  return Number.isFinite(n) ? n / 10_000_000 : 0;
}

/** Định dạng giá trị "triệu đồng/chỉ" (tối đa 2 số lẻ, vi-VN). */
export function formatGoldUnit(value: unknown): string {
  if (value === null || value === undefined || value === '') return '—';
  const n = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(n) || n === 0) return '—';
  return n.toLocaleString('vi-VN', { maximumFractionDigits: 2 });
}

/** Danh sách nguồn tiền tệ cho bảng tỷ giá (giống finpathvn). */
export const CURRENCY_NAMES: Record<string, string> = {
  USD: 'Đô la Mỹ',
  EUR: 'Euro',
  GBP: 'Bảng Anh',
  JPY: 'Yên Nhật',
  AUD: 'Đô la Úc',
  SGD: 'Đô la Singapore',
  THB: 'Baht Thái Lan',
  CAD: 'Đô la Canada',
  CHF: 'Franc Thụy Sĩ',
  HKD: 'Đô la Hồng Kông',
  CNY: 'Nhân dân tệ',
  DKK: 'Krone Đan Mạch',
  INR: 'Rupee Ấn Độ',
  KRW: 'Won Hàn Quốc',
  KWD: 'Dinar Kuwait',
  MYR: 'Ringgit Malaysia',
  NOK: 'Krone Na Uy',
  RUB: 'Rúp Nga',
  SAR: 'Riyal Ả Rập Xê Út',
  SEK: 'Krona Thụy Điển',
};

// ─── SSR fetch ───────────────────────────────────────────────────────────────

function internalBase(): string {
  return (
    runtimeEnv?.INTERNAL_API_URL ??
    runtimeEnv?.INTERNAL_GRAPHQL_URL ??
    'http://127.0.0.1:80'
  ).replace(/\/+$/, '');
}

/**
 * Fetch investing API ở server. Lỗi mạng/HTTP → `null` để page render
 * empty-state (không throw làm hỏng SSR như pattern Header/Footer).
 */
export async function serverInvestingFetch<T = unknown>(
  slug: string,
  host: string,
  path: string,
  init?: RequestInit,
  version: InvestingApiVersion = 'v1',
): Promise<T | null> {
  try {
    // Cùng pattern `lib/graphql.ts`: thay host của base bằng Host của request
    // để nginx resolve đúng tenant (Node fetch có thể bỏ header Host thủ công).
    const base = internalBase().replace(/^https?:\/\/[^/]+/, `http://${host}`);
    const res = await fetch(`${base}/api/${slug}/${version}/investing${path}`, {
      ...init,
      headers: init?.headers,
    });
    if (!res.ok) return null;
    return (await res.json()) as T;
  } catch {
    return null;
  }
}

const GOLD_STORE_FIELDS = `
  id name
  products { id name symbol price { buy sell timestamp } }
  locations { address district province }
`;

function gqlStore(raw: any): Store {
  return {
    id: raw?.id ?? null,
    name: raw?.name ?? null,
    products: {
      data: (raw?.products ?? []).map((pr: any) => ({
        id: pr.id ?? null,
        name: pr.name ?? null,
        symbol: pr.symbol ?? null,
        price: pr.price ?? null,
      })),
    },
    locations: raw?.locations ?? [],
  };
}

/** SSR qua GraphQL data surface (`goldStores`) — cùng transport với
 *  Header/fetchScreen; island phía client vẫn dùng REST same-origin. */
export async function fetchStores(
  slug: string,
  host: string,
  limit = 100,
): Promise<Store[]> {
  const res = await graphqlFetch(
    `query GoldStores($limit: Int) { goldStores(limit: $limit) { ${GOLD_STORE_FIELDS} } }`,
    { limit },
    { slug, host },
  );
  const rows = (res?.data?.goldStores ?? []) as any[];
  return rows.map(gqlStore);
}

export async function fetchStoreDetail(
  slug: string,
  host: string,
  store: string,
): Promise<Store | null> {
  const res = await graphqlFetch(
    `query GoldStore($name: String!) { goldStore(name: $name) { ${GOLD_STORE_FIELDS} } }`,
    { name: store },
    { slug, host },
  );
  return res?.data?.goldStore ? gqlStore(res.data.goldStore) : null;
}

export type StorePriceEntry = { buy: number; sell: number; timestamp?: number | null };

/** Bảng giá hiện tại của một tiệm (REST v2 `stores/<name>/price`). */
export async function fetchStorePrices(
  slug: string,
  host: string,
  store: string,
): Promise<Record<string, StorePriceEntry>> {
  const res = await serverInvestingFetch<{
    prices?: { data?: Record<string, StorePriceEntry> };
  }>(
    slug,
    host,
    `/stores/${encodeURIComponent(store)}/price`,
    undefined,
    'v2',
  );
  return res?.prices?.data ?? {};
}

/** Danh sách rút gọn mọi tiệm (REST v2 `stores`, không kèm locations/prices). */
export async function fetchStoreNames(
  slug: string,
  host: string,
  limit = 200,
): Promise<{ id?: number | null; name?: string | null }[]> {
  const res = await serverInvestingFetch<{
    stores?: { data?: { id?: number | null; name?: string | null }[] };
  }>(slug, host, `/stores?limit=${limit}`, undefined, 'v2');
  return res?.stores?.data ?? [];
}

export async function fetchCandles(
  slug: string,
  host: string,
  broker: string,
  symbol: string,
  resolution: string,
  from: number,
  to: number,
): Promise<Candle[]> {
  const res = await graphqlFetch(
    `query Candles($broker: String!, $symbol: String!, $resolution: String!, $from: Int!, $to: Int!, $limit: Int) {
       candles(broker: $broker, symbol: $symbol, resolution: $resolution, from: $from, to: $to, limit: $limit) { t o h l c v }
     }`,
    { broker, symbol, resolution, from, to, limit: 500 },
    { slug, host },
  );
  return (res?.data?.candles ?? []) as Candle[];
}

/** Một bản ghi lịch sử giá của một mã (dùng cho goldPriceHistory). */
export interface GoldPriceHistoryPoint {
  t: number;
  buy: number;
  sell: number;
}

/** Một mục trong phản hồi `goldPriceHistory`: id sản phẩm + mảng điểm lịch sử. */
export interface GoldPriceHistoryRow {
  product: number;
  points: GoldPriceHistoryPoint[];
}

/** Lịch sử giá của các mã vàng qua GraphQL `goldPriceHistory` (ohcl_price_history). */
export async function fetchPriceHistory(
  slug: string,
  host: string,
  productIds: number[],
  days = 7,
): Promise<GoldPriceHistoryRow[]> {
  const res = await graphqlFetch(
    `query GoldPriceHistory($productIds: [Int!]!, $days: Int) {
       goldPriceHistory(productIds: $productIds, days: $days) {
         product
         points { t buy sell }
       }
     }`,
    { productIds, days },
    { slug, host },
  );
  const rows = (res?.data?.goldPriceHistory ?? []) as any[];
  return rows.map((r) => ({
    product: Number(r.product),
    points: (r.points ?? []).map((p: any) => ({
      t: Number(p.t),
      buy: Number(p.buy),
      sell: Number(p.sell),
    })),
  }));
}

/** Lấy tỷ giá ngoại tệ qua GraphQL `exchangeRate` (theo api_map get-exchange-rate-from-vcb). */
export async function fetchExchangeRates(
  slug: string,
  host: string,
  date?: string,
): Promise<ExchangeRateRow[]> {
  const res = await graphqlFetch(
    `query ExchangeRate($date: String) {
       exchangeRate(date: $date) { currencyCode cash sell }
     }`,
    { date: date ?? '' },
    { slug, host },
  );
  return (res?.data?.exchangeRate ?? []) as ExchangeRateRow[];
}

export async function fetchBankRates(
  slug: string,
  host: string,
  channel: number,
  limit = 50,
): Promise<BankRate[]> {
  const res = await graphqlFetch(
    `query BankRates($channel: Int, $limit: Int) {
       bankRates(channel: $channel, limit: $limit) { bank channel rate1 rate3 rate6 rate9 rate12 }
     }`,
    { channel, limit },
    { slug, host },
  );
  return ((res?.data?.bankRates ?? []) as any[]).map((r) => ({
    bank: r.bank,
    channel: r.channel,
    rate_1: r.rate1 ?? null,
    rate_3: r.rate3 ?? null,
    rate_6: r.rate6 ?? null,
    rate_9: r.rate9 ?? null,
    rate_12: r.rate12 ?? null,
  }));
}

// ─── Client (browser island) ─────────────────────────────────────────────────

export async function clientInvestingFetch<T = unknown>(
  slug: string,
  path: string,
  init?: RequestInit,
): Promise<T | null> {
  return clientInvestingFetchVersioned<T>(slug, 'v1', path, init);
}

/** Browser island fetch cho endpoint v2 (`/api/<slug>/v2/investing/*`). */
export async function clientInvestingV2Fetch<T = unknown>(
  slug: string,
  path: string,
  init?: RequestInit,
): Promise<T | null> {
  return clientInvestingFetchVersioned<T>(slug, 'v2', path, init);
}

/**
 * Đọc một bản ghi `sys_api_map` theo tên (URL/parser/ttl nằm trong DB).
 * Query params được backend truyền positionally vào template URL.
 */
export async function clientInvestingApiFetch<T = unknown>(
  slug: string,
  apiName: string,
  params: Record<string, string> = {},
): Promise<T | null> {
  const qs = new URLSearchParams(params).toString();
  const suffix = qs ? `?${qs}` : '';
  return clientInvestingV2Fetch<T>(
    slug,
    `/api-map/${encodeURIComponent(apiName)}${suffix}`,
  );
}

async function clientInvestingFetchVersioned<T>(
  slug: string,
  version: InvestingApiVersion,
  path: string,
  init?: RequestInit,
): Promise<T | null> {
  try {
    const res = await fetch(`/api/${slug}/${version}/investing${path}`, init);
    if (!res.ok) return null;
    return (await res.json()) as T;
  } catch {
    return null;
  }
}

// ─── Candle chart geometry (thuần, có test) ──────────────────────────────────

export interface CandleRect {
  x: number;
  bodyY: number;
  bodyH: number;
  wickY1: number;
  wickY2: number;
  up: boolean;
  t: number;
}

/** Layout nến SVG: padding đều hai trục, thân nến rộng 60% bước. */
export function candleLayout(
  candles: Candle[],
  width: number,
  height: number,
  pad = 8,
): CandleRect[] {
  if (!candles.length) return [];
  const lo = Math.min(...candles.map((c) => c.l));
  const hi = Math.max(...candles.map((c) => c.h));
  const span = hi - lo || 1;
  const y = (v: number) => pad + ((hi - v) / span) * (height - pad * 2);
  const step = (width - pad * 2) / candles.length;
  return candles.map((c, i) => {
    const bodyTop = y(Math.max(c.o, c.c));
    const bodyBot = y(Math.min(c.o, c.c));
    return {
      x: pad + i * step + step * 0.2,
      bodyY: bodyTop,
      bodyH: Math.max(1, bodyBot - bodyTop),
      wickY1: y(c.h),
      wickY2: y(c.l),
      up: c.c >= c.o,
      t: c.t,
    };
  });
}
