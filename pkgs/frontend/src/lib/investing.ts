//! Client cho API investing của tenant findaily
//! (`/api/<slug>/v{1,2}/investing/*`): v1 là OHCL candles, v2 là
//! stores/prices/symbols, các bản ghi `sys_api_map` và GraphQL render.
//!
//! SSR: gọi thẳng backend qua GraphQL chung `POST /api/<slug>/v1/graphql`
//! (storefront + investing merged, loopback bypass ở nginx) cho store/gold;
//! fallback REST/storefront khi DB chưa có anchors. Island (browser): gọi same-origin `/api/<slug>/<version>/investing/*`
//! (version do feature quyết định) — GraphQL chỉ dùng cho render Astro.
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

/** Một phần tử của `GET .../prices/by-province/{province}` (contract algorithm).
 *  `data` key theo tên tiệm; mỗi dòng là sản phẩm vàng chủ lực của tiệm. */
export interface ProvincePricesResponse {
  prices?: {
    data?: Record<
      string,
      { buy?: number | string; sell?: number | string; product?: string | null }
    >;
    next_after?: number | string | null;
  };
}

export interface RegionalGoldPriceItem {
  /** Sản phẩm vàng đại diện của tiệm (vd "Vàng miếng SJC"). */
  product: string;
  /** Mã badge thương hiệu (SJC, DOJI, PQ, Ag…). */
  brandCode: string;
  buy: number;
  sell: number;
  store: string;
}

export interface RegionalGoldPricesResult {
  items: RegionalGoldPriceItem[];
  nextCursor: string | null;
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

/** Giá vàng lưu trong DB theo thang đồng/chỉ (ví dụ 12.920.000 → 12,92
 *  triệu đồng/chỉ), khớp `degree=1000000` của bản algorithm. */
export const GOLD_PRICE_DEGREE = 1_000_000;

/** Đổi giá thô trong DB sang "triệu đồng/chỉ" (chia `GOLD_PRICE_DEGREE`). */
export function goldUnitPrice(raw: unknown): number {
  const n = Number(raw);
  return Number.isFinite(n) ? n / GOLD_PRICE_DEGREE : 0;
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

export interface GoldMarketItem {
  product?: number | null;
  symbol?: number | null;
  type?: string | null;
  description?: string | null;
  livePrice?: string | null;
  buy?: string | null;
  sell?: string | null;
  diffBuy?: string | null;
  diffSell?: string | null;
  yesterdayBuy?: string | null;
  yesterdaySell?: string | null;
  trend?: string | null;
  trendData?: number[] | null;
}

export interface InvestingStorePrice {
  id?: number | null;
  name?: string | null;
  buy: number;
  sell: number;
  timestamp?: number | null;
}

export interface InvestingStoreDetail {
  name?: string | null;
  locations?: StoreLocation[] | null;
  prices?: InvestingStorePrice[] | null;
}

export interface InvestingStoreStatus {
  id: number;
  name: string;
  lastUpdated?: string | null;
}

/**
 * GraphQL SSR dùng chung `POST /api/<slug>/v1/graphql` (storefront + investing).
 * Route bảo vệ bằng auth + loopback bypass ở nginx; trả `null` khi lỗi để
 * caller fallback sang REST/storefront.
 */
export async function serverInvestingGraphql<T = Record<string, any>>(
  slug: string,
  host: string,
  query: string,
  variables?: Record<string, unknown>,
): Promise<T | null> {
  try {
    const base = internalBase().replace(/^https?:\/\/[^/]+/, `http://${host}`);
    const res = await fetch(`${base}/api/${slug}/v1/graphql`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ query, variables: variables ?? {} }),
    });
    if (!res.ok) return null;
    const json = (await res.json()) as {
      data?: T;
      errors?: Array<{ message?: string }>;
    };
    if (json?.errors?.length) return null;
    return json?.data ?? null;
  } catch {
    return null;
  }
}

/** `goldMarketList`: giá/bảng xu hướng theo symbol (degree mặc định 10^7 →
 *  triệu đồng/chỉ, khớp đơn vị UI). */
export async function fetchGoldMarket(
  slug: string,
  host: string,
  scopes: number[] = [1, 2],
  limit = 10,
  lookback = 7,
  degree = GOLD_PRICE_DEGREE,
): Promise<GoldMarketItem[]> {
  const scopeList = scopes.join(', ');
  const data = await serverInvestingGraphql<{ goldMarketList?: GoldMarketItem[] }>(
    slug,
    host,
    `query GoldMarket {
      goldMarketList(scopes: [${scopeList}], after: 0, limit: ${limit}, lookback: ${lookback}, degree: ${degree}) {
        product symbol type description livePrice
        buy sell diffBuy diffSell yesterdayBuy yesterdaySell trend trendData
      }
    }`,
  );
  return data?.goldMarketList ?? [];
}

async function fetchGraphqlStoreDetail(
  slug: string,
  host: string,
  name: string,
): Promise<InvestingStoreDetail | null> {
  const data = await serverInvestingGraphql<{ storeDetail?: InvestingStoreDetail | null }>(
    slug,
    host,
    `query StoreDetail($name: String!) {
      storeDetail(name: $name) {
        name
        locations { address district province latitude longitude }
        prices { id name buy sell timestamp }
      }
    }`,
    { name },
  );
  return data?.storeDetail ?? null;
}

function storeFromGraphqlDetail(
  id: number | null | undefined,
  detail: InvestingStoreDetail,
): Store {
  return {
    id: id ?? null,
    name: detail.name ?? null,
    locations: detail.locations ?? [],
    products: {
      data: (detail.prices ?? []).map((price, index) => ({
        id: price.id ?? index + 1,
        name: price.name ?? null,
        symbol: null,
        price: {
          buy: Number(price.buy) || 0,
          sell: Number(price.sell) || 0,
          timestamp: price.timestamp ?? null,
        },
      })),
    },
  };
}

/** Chạy tối đa `concurrency` promise song song (tránh fan-out 40+ detail). */
async function mapLimit<T, R>(
  items: T[],
  concurrency: number,
  fn: (item: T) => Promise<R>,
): Promise<R[]> {
  const results: R[] = new Array(items.length);
  let next = 0;
  const workers = Array.from({ length: Math.min(concurrency, items.length) }, async () => {
    while (next < items.length) {
      const index = next++;
      results[index] = await fn(items[index]);
    }
  });
  await Promise.all(workers);
  return results;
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

async function legacyFetchStores(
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

/** SSR danh sách tiệm + locations + bảng giá qua GraphQL chung
 *  (`storeList` + `storeDetail`), fallback `goldStores` storefront GraphQL.
 *  Island phía client vẫn dùng REST same-origin. */
export async function fetchStores(
  slug: string,
  host: string,
  limit = 100,
): Promise<Store[]> {
  const data = await serverInvestingGraphql<{
    storeList?: Array<{ id?: number | null; name?: string | null }>;
  }>(
    slug,
    host,
    `query StoreList($limit: Int) { storeList(limit: $limit) { id name } }`,
    { limit },
  );
  const names = data?.storeList ?? [];
  if (names.length > 0) {
    return mapLimit(names, 10, async (row) => {
      if (!row.name) {
        return { id: row.id ?? null, name: null, locations: [], products: { data: [] } };
      }
      const detail = await fetchGraphqlStoreDetail(slug, host, row.name);
      if (!detail) {
        return { id: row.id ?? null, name: row.name, locations: [], products: { data: [] } };
      }
      return storeFromGraphqlDetail(row.id, detail);
    });
  }
  return legacyFetchStores(slug, host, limit);
}

export async function fetchStoreDetail(
  slug: string,
  host: string,
  store: string,
): Promise<Store | null> {
  const detail = await fetchGraphqlStoreDetail(slug, host, store);
  if (detail) return storeFromGraphqlDetail(null, detail);

  const res = await graphqlFetch(
    `query GoldStore($name: String!) { goldStore(name: $name) { ${GOLD_STORE_FIELDS} } }`,
    { name: store },
    { slug, host },
  );
  return res?.data?.goldStore ? gqlStore(res.data.goldStore) : null;
}

/** Trạng thái cập nhật dữ liệu từng tiệm qua GraphQL `storeStatusList`. */
export async function fetchStoreStatuses(
  slug: string,
  host: string,
): Promise<InvestingStoreStatus[]> {
  const data = await serverInvestingGraphql<{ storeStatusList?: InvestingStoreStatus[] }>(
    slug,
    host,
    `query StoreStatus { storeStatusList { id name lastUpdated } }`,
  );
  return data?.storeStatusList ?? [];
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

/** Danh sách rút gọn mọi tiệm (GraphQL `storeList`, fallback REST v2 nếu lỗi). */
export async function fetchStoreNames(
  slug: string,
  host: string,
  limit = 200,
): Promise<{ id?: number | null; name?: string | null }[]> {
  const data = await serverInvestingGraphql<{
    storeList?: { id?: number | null; name?: string | null }[];
  }>(
    slug,
    host,
    `query StoreList($limit: Int) { storeList(limit: $limit) { id name } }`,
    { limit },
  );
  if (data?.storeList?.length) return data.storeList;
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

/** Mã badge ngắn của thương hiệu vàng (SJC, DOJI, PQ, MH, BT, PNJ, ACR);
 *  bạc → 'Ag', không rõ thương hiệu → 'AU'. */
export function goldBrandCode(name: unknown): string {
  const l = String(name ?? '').toLowerCase();
  // Chỉ bạc thỏi/miếng/trang sức mới là bạc; "vàng bạc đá quý" là tên tiệm.
  if (/^\s*bạc\b|bạc (thỏi|miếng|trang sức|mỹ nghệ)|đồng bạc/.test(l)) return 'Ag';
  if (l.includes('phi sjc')) return 'AU';
  if (l.includes('sjc') || l.includes('sài gòn')) return 'SJC';
  if (l.includes('doji')) return 'DOJI';
  if (l.includes('phú quý')) return 'PQ';
  if (l.includes('mi hồng')) return 'MH';
  if (l.includes('bảo tín')) return 'BT';
  if (l.includes('pnj')) return 'PNJ';
  if (l.includes('ancarat')) return 'ACR';
  return 'AU';
}

/** Badge bảng vùng miền: bạc → 'Ag'; tiệm thuộc thương hiệu quốc gia → mã
 *  thương hiệu của tiệm; còn lại theo sản phẩm (SJC, DOJI…). */
export function regionalBrandCode(storeName: unknown, productName: unknown): string {
  const productCode = goldBrandCode(productName);
  if (productCode === 'Ag') return 'Ag';
  return goldStoreBrandCode(storeName) || productCode;
}

/** Mã badge của tiệm khi tiệm thuộc thương hiệu vàng quốc gia
 *  (SJC, DOJI, PQ, MH, BT, PNJ, ACR); tiệm khác trả '' để caller dùng
 *  thương hiệu của sản phẩm. */
export function goldStoreBrandCode(storeName: unknown): string {
  const l = String(storeName ?? '').toLowerCase();
  if (l.includes('sjc') || l.includes('sài gòn')) return 'SJC';
  if (l.includes('doji')) return 'DOJI';
  if (l.includes('phú quý')) return 'PQ';
  if (l.includes('mi hồng')) return 'MH';
  if (l.includes('bảo tín')) return 'BT';
  if (l.includes('pnj')) return 'PNJ';
  if (l.includes('ancarat')) return 'ACR';
  return '';
}

/** Giá đại diện của một tiệm: mua cao nhất, bán cao nhất trong các sản phẩm
 *  có giá (bỏ sản phẩm tính theo kg/kilo và dòng lệch quá 3× trung vị của
 *  tỉnh — `scaleProducts` là toàn bộ sản phẩm trong tỉnh). `product` là sản
 *  phẩm ứng với giá bán cao nhất. Cùng quy tắc với backend
 *  `prices/by-province` để SSR và API hiển thị giống nhau. */
export function aggregateStorePrices(
  products: StoreProduct[],
  scaleProducts: StoreProduct[] = products,
): { buy: number; sell: number; product: string } | null {
  const priced: { name: string; buy: number; sell: number }[] = [];
  for (const product of products) {
    const name = String(product.name ?? '').trim();
    if (!name || /kg|kilo/i.test(name)) continue;
    const buy = Number(product.price?.buy ?? 0);
    const sell = Number(product.price?.sell ?? 0);
    if (!(buy > 0) && !(sell > 0)) continue;
    priced.push({ name, buy, sell });
  }
  if (priced.length === 0) return null;

  const median = (values: number[]) => {
    const sorted = values.filter((v) => v > 0).sort((a, b) => a - b);
    return sorted.length > 0 ? sorted[(sorted.length - 1) >> 1] : 0;
  };
  const reference = scaleProducts
    .filter((product) => !/kg|kilo/i.test(String(product.name ?? '')))
    .map((product) => ({
      buy: Number(product.price?.buy ?? 0),
      sell: Number(product.price?.sell ?? 0),
    }));
  const medianBuy = median(reference.map((p) => p.buy));
  const medianSell = median(reference.map((p) => p.sell));
  const valid = priced.filter(
    (p) =>
      (p.sell === 0 || medianSell === 0 || p.sell <= medianSell * 3) &&
      (p.buy === 0 || medianBuy === 0 || p.buy <= medianBuy * 3),
  );
  if (valid.length === 0) return null;

  const top = [...valid].sort((a, b) => b.sell - a.sell || b.buy - a.buy)[0];
  return {
    buy: Math.max(...valid.map((p) => p.buy)),
    sell: Math.max(...valid.map((p) => p.sell)),
    product: top.name,
  };
}

const REGIONAL_GOLD_DEGREE = GOLD_PRICE_DEGREE;

/** Chuẩn hoá phản hồi `prices/by-province` về items mà bảng vùng miền dùng. */
export function parseProvincePrices(raw: unknown): RegionalGoldPricesResult {
  const rows = Array.isArray(raw) ? (raw as ProvincePricesResponse[]) : [];
  const first = rows[0];
  const data = first?.prices?.data ?? {};
  const items = Object.entries(data).map(([store, price]) => {
    const product = String(price?.product ?? '').trim() || store;
    return {
      product,
      brandCode: regionalBrandCode(store, product),
      buy: Number(price?.buy ?? 0),
      sell: Number(price?.sell ?? 0),
      store,
    };
  });
  const nextAfter = first?.prices?.next_after;
  return {
    items,
    nextCursor:
      nextAfter === null || nextAfter === undefined || nextAfter === ''
        ? null
        : String(nextAfter),
  };
}

/** Path v2 cho giá vàng theo tỉnh; `degree=10^7` trả về triệu đồng/chỉ. */
export function goldPricesByRegionPath(
  region: string,
  cursor?: string | null,
  pageSize = 5,
  degree = REGIONAL_GOLD_DEGREE,
): string {
  const params = new URLSearchParams({
    limit: String(pageSize),
    degree: String(degree),
  });
  if (cursor) params.set('after', cursor);
  return `/prices/by-province/${encodeURIComponent(region)}?${params.toString()}`;
}

/** Gọi API danh sách cửa hàng + giá vàng theo vùng (browser island). */
export async function getGoldPricesByRegion(
  slug: string,
  region: string,
  cursor?: string | null,
  pageSize = 5,
): Promise<RegionalGoldPricesResult> {
  const raw = await clientInvestingV2Fetch<ProvincePricesResponse[]>(
    slug,
    goldPricesByRegionPath(region, cursor, pageSize),
  );
  return parseProvincePrices(raw);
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
