// Trang chủ FinDaily — lớp dữ liệu thuần túy (pure), tái sử dụng cho SSR
// và viết lại theo thiết kế Figma (sources/findaily.json, frame 2:110):
// hero + 2 thẻ tổng quan, bảng giá quốc gia (HÔM NAY / HÔM QUA / XU HƯỚNG),
// bảng theo vùng miền, tỷ giá Vietcombank.
//
// Đây là bản viết lại của `buildHomeGoldRows`/`buildHomeSummary` cũ: số liệu
// giờ lấy từ giá thật (goldStores) cộng lịch sử giá (ohcl_price_history qua
// GraphQL `goldPriceHistory`) thay vì hard-code '● 0' / '---' / trendData phẳng.
// Tất cả hàm là pure (không side effect) để kiểm thử dễ dàng.

import {
  formatGoldUnit,
  formatMoney,
  goldBrandCode,
  goldUnitPrice,
  type GoldMarketItem,
  type ExchangeRateRow,
  type Store,
} from './investing';

export interface PricePoint {
  t: number; // epoch seconds (UTC)
  buy: number; // VND/lượng
  sell: number; // VND/lượng
}

export interface HomeGoldRow {
  productId: number;
  store: string;
  brandCode: string;
  name: string;
  buy: number; // triệu đồng/chỉ
  sell: number; // triệu đồng/chỉ
  yesterdayBuy: number | null; // triệu đồng/chỉ
  yesterdaySell: number | null; // triệu đồng/chỉ
  diffBuyPct: number | null; // % so hôm qua (buy)
  diffSellPct: number | null; // % so hôm qua (sell)
  trendPct: number | null; // % xu hướng 7 ngày (buy)
  trendData: number[]; // 7 điểm giá buy (triệu đồng/chỉ)
}

export interface HomeSummary {
  vn: {
    buy: string; // triệu đồng/chỉ
    sell: string;
    diffBuy: string; // '▲ +0.32%' / '▼ -0.18%' / '—'
    diffSell: string;
  };
  world: WorldGoldSummary;
}

export interface WorldGoldSummary {
  price: string; // USD/ounce
  diff: string; // '▲ +12.34'
  percent: string; // '+1.23%'
  convertedVnd: string; // VND/ounce (giá * tỷ giá USD/VND), '0' khi thiếu tỷ giá
  prevClose?: number | null; // giá đóng cửa hôm trước (USD/ounce) để tính diff/percent
  usdRate?: number | null; // tỷ giá USD/VND dùng quy đổi
}

export interface HomeRegionRow {
  store: string;
  brandCode: string;
  product: string;
  buy: number; // triệu đồng/chỉ
  sell: number; // triệu đồng/chỉ
}

export interface ExchangeRateItem {
  code: string;
  name: string;
  cash: string; // 2 số lẻ
  sell: string;
}

/** Nhóm ưu tiên hiển thị trên bảng giá quốc gia (theo thiết kế): các thương
 *  hiệu quốc gia / sản phẩm chính trước, sau đó theo tên. */
const PRIORITY = ['sjc', 'doji', 'phú quý', 'mi hồng', 'bảo tín', 'ancarat', 'pnj', 'ajc'];

function brandRank(name: string): number {
  const l = String(name ?? '').toLowerCase();
  const idx = PRIORITY.findIndex((p) => l.includes(p));
  return idx === -1 ? PRIORITY.length : idx;
}

/** Mã nhãn hiển thị trên ô tương tác (ví dụ SJC, PQ, DOJI, Ag). */
function brandCodeFor(description: string): string {
  return goldBrandCode(description);
}

/** Chỉ lấy sản phẩm có giá mua/bán dương; dedupe theo tên sản phẩm (khác
 *  tiệm nhưng cùng tên → chỉ giữ tiệm đầu tiên theo thứ tự ưu tiên). */
export function selectNationalProducts(
  stores: Store[],
  limit = 10,
): { product: StoreProduct; store: Store }[] {
  const candidates: { product: StoreProduct; store: Store }[] = [];
  for (const store of stores) {
    const products = store.products?.data ?? [];
    for (const product of products) {
      const price = product.price;
      if (!isPositive(price?.buy) || !isPositive(price?.sell)) continue;
      candidates.push({ product, store });
    }
  }

  candidates.sort((a, b) => {
    const ra = brandRank(a.product.name ?? '');
    const rb = brandRank(b.product.name ?? '');
    return ra - rb || (a.product.name ?? '').localeCompare(b.product.name ?? '', 'vi');
  });

  const seen = new Set<string>();
  const rows: { product: StoreProduct; store: Store }[] = [];
  for (const item of candidates) {
    const name = item.product.name ?? '';
    if (!name || seen.has(name)) continue;
    seen.add(name);
    rows.push(item);
    if (rows.length >= limit) break;
  }
  return rows;
}

/** Thương hiệu vàng quốc gia: nhãn hiển thị trên tiệm và mã trên ô badge.
 *  Tiệm không khớp danh sách này (AJC, Huy Thanh, Kim Tín…) không lên bảng
 *  quốc gia vì sản phẩm SJC/9999 của họ trùng với giá của chính thương hiệu. */
const NATIONAL_STORE_BRANDS: { label: string; test: (name: string) => boolean }[] = [
  { label: 'SJC', test: (n) => n.includes('sjc') || n.includes('sài gòn') },
  { label: 'DOJI', test: (n) => n.includes('doji') },
  { label: 'Phú Quý', test: (n) => n.includes('phú quý') },
  { label: 'Mi Hồng', test: (n) => n.includes('mi hồng') },
  { label: 'Bảo Tín', test: (n) => n.includes('bảo tín') },
  { label: 'PNJ', test: (n) => n.includes('pnj') },
  { label: 'ANCARAT', test: (n) => n.includes('ancarat') },
];

/** Trang sức/nữ trang/mỹ nghệ/tượng/set quà không phải giá vàng niêm yết. */
const JEWELLERY_RE = /trang sức|nữ trang|mỹ nghệ|thần tài|kim tt|tượng|\bset |combo/;

/** Vàng tây/trang sức (10K–18K, 585/610/750…) không phải vàng thương hiệu. */
const KARAT_RE = /\b([89]|1[0-9])k\b|\b(750|680|610|585|580|416|410|375)\b/;

/** Sản phẩm bán theo chỉ/phân có giá trị theo trọng lượng, không quy được về
 *  "triệu đồng/chỉ" của bảng (khác thang với vàng 1 lượng). */
const WEIGHT_RE = /\d+([.,]\d+)?\s*(chỉ|phân)/;

/** Tên thương hiệu ngắn từ tên tiệm ('' nếu tiệm không thuộc thương hiệu quốc gia). */
export function brandShortName(storeName: string): string {
  const l = String(storeName ?? '').toLowerCase();
  return NATIONAL_STORE_BRANDS.find((brand) => brand.test(l))?.label ?? '';
}

/** Thương hiệu được nêu ngay trong tên sản phẩm ("Vàng miếng SJC",
 *  "Nhẫn tròn Phú Quý 999.9"), tính cả tiệm khác bán hàng thương hiệu đó. */
function brandInProductName(name: string): string {
  const l = String(name ?? '').toLowerCase();
  if (l.includes('phi sjc')) return '';
  return NATIONAL_STORE_BRANDS.find((brand) => brand.test(l))?.label ?? '';
}

/** Tên hiển thị quốc gia: gắn thương hiệu khi tên sản phẩm chưa chứa nó
 *  (vd "Vàng miếng 9999" của Phú Quý → "Vàng miếng 9999 Phú Quý"). */
export function nationalDisplayName(productName: string, storeName: string): string {
  const name = String(productName ?? '').trim();
  if (!name || brandInProductName(name)) return name;
  const brand = brandShortName(storeName);
  return brand ? `${name} ${brand}` : name;
}

/** Một dòng cho mỗi tiệm × loại vàng: vàng miếng SJC, vàng miếng 9999,
 *  nhẫn, nguyên liệu, bạc thỏi, còn lại gộp vào 'khac'. */
function nationalCategory(name: string): string {
  const l = String(name ?? '').toLowerCase();
  if (l.includes('bạc')) return 'bac';
  if (l.includes('nhẫn')) return 'nhan';
  if (l.includes('nguyên liệu')) return 'nguyenlieu';
  // "VÀNG MIẾNG SJC" và "SJC -Bán Lẻ" là cùng một loại vàng SJC của tiệm.
  if (l.includes('sjc') && !l.includes('phi sjc')) return 'sjc';
  if (l.includes('miếng') || l.includes('1 lượng')) return 'mieng';
  return 'khac';
}

const NATIONAL_CATEGORY_RANK: Record<string, number> = {
  sjc: 0,
  mieng: 1,
  nhan: 2,
  nguyenlieu: 3,
  bac: 4,
  khac: 5,
};

/** Độ tinh khiết càng cao (9999) điểm càng thấp; 0 khi không ghi tuổi vàng. */
function goldPurityScore(name: string): number {
  const l = String(name ?? '').toLowerCase();
  if (l.includes('9999') || l.includes('999.9') || l.includes('99,99')) return 0;
  const threeDigits = l.match(/\b(9\d{2})\b/);
  if (threeDigits) {
    const fineness = Number(threeDigits[1]);
    return fineness >= 999 ? 2 : fineness >= 980 ? 5 : 7;
  }
  if (/\b99\b/.test(l)) return 6;
  if (/\b98\b/.test(l)) return 8;
  if (/\b9[0-7]\b/.test(l)) return 9;
  return 1;
}

/** Điểm càng thấp càng được chọn làm dòng đại diện của tiệm/loại. */
function nationalProductScore(name: string): number {
  const l = String(name ?? '').toLowerCase();
  let score = goldPurityScore(name);
  if (l.includes('miếng') || l.includes('1 lượng') || l.includes('1l')) score -= 2;
  if (l.includes('bán lẻ')) score += 5; // giá bán lẻ, không phải giá niêm yết
  if (l.includes('kg') || l.includes('kilo')) score += 4; // giá theo kg, lệch thang
  if (JEWELLERY_RE.test(l)) score += 20;
  return score;
}

/** Sản phẩm chủ lực của các thương hiệu quốc gia từ `storeDetail` — dùng để
 *  bổ sung bảng quốc gia khi `goldMarketList` (anchor scope 1/2 trong DB cũ)
 *  chỉ còn vài dòng SJC/DOJI/bạc. Chỉ giữ tiệm thuộc thương hiệu quốc gia,
 *  bỏ trang sức/nữ trang, gộp sản phẩm cùng thương hiệu bán ở nhiều tiệm và
 *  chọn sản phẩm tốt nhất cho mỗi (thương hiệu/tiệm × loại vàng). Giá lệch
 *  thang quá xa mặt bằng (sản phẩm tính theo kg, theo chỉ…) bị loại để bảng
 *  không trộn đơn vị. */
export function selectNationalStoreProducts(
  stores: Store[],
  limit = 10,
): { product: StoreProduct; store: Store }[] {
  type Candidate = {
    product: StoreProduct;
    store: Store;
    displayName: string;
    category: string;
    score: number;
    key: string;
    buy: number;
    silver: boolean;
  };
  const candidates: Candidate[] = [];
  for (const store of stores) {
    const storeBrand = brandShortName(store.name ?? '');
    if (!storeBrand) continue;
    for (const product of store.products?.data ?? []) {
      const name = String(product.name ?? '').trim();
      const lowerName = name.toLowerCase();
      // Bỏ trang sức/vàng tây và vàng "phi SJC" (không phải thương hiệu).
      if (
        !name ||
        JEWELLERY_RE.test(lowerName) ||
        KARAT_RE.test(lowerName) ||
        WEIGHT_RE.test(lowerName) ||
        lowerName.includes('phi sjc')
      ) {
        continue;
      }
      const buy = Number(product.price?.buy ?? 0);
      const sell = Number(product.price?.sell ?? 0);
      if (!isPositive(buy) || !isPositive(sell)) continue;
      const productBrand = brandInProductName(name);
      const category = nationalCategory(name);
      // Cùng một sản phẩm thương hiệu bán ở nhiều tiệm → một dòng, ưu tiên
      // tiệm của chính thương hiệu.
      const score =
        nationalProductScore(name) + (productBrand && productBrand !== storeBrand ? 1 : 0);
      candidates.push({
        product: { ...product, name: nationalDisplayName(name, store.name ?? '') },
        store,
        displayName: nationalDisplayName(name, store.name ?? ''),
        category,
        score,
        key: productBrand ? `${productBrand}|${category}` : `${store.name ?? ''}|${category}`,
        buy,
        silver: name.toLowerCase().includes('bạc'),
      });
    }
  }

  // Giá vàng trong DB có thể theo lượng hoặc theo chỉ tuỳ nguồn; so với
  // trung vị để loại dòng lệch thang (kg, chỉ) thay vì chặn bằng ngưỡng cứng.
  const goldBuys = candidates.filter((c) => !c.silver).map((c) => c.buy).sort((a, b) => a - b);
  const median = goldBuys.length > 0 ? goldBuys[(goldBuys.length - 1) >> 1] : 0;
  const plausible = (c: Candidate) =>
    c.silver || median === 0 || (c.buy >= median / 4 && c.buy <= median * 4);

  const picked = new Map<string, Candidate>();
  for (const candidate of candidates) {
    if (!plausible(candidate)) continue;
    const current = picked.get(candidate.key);
    if (
      !current ||
      candidate.score < current.score ||
      (candidate.score === current.score &&
        candidate.displayName.localeCompare(current.displayName, 'vi') < 0)
    ) {
      picked.set(candidate.key, candidate);
    }
  }

  return [...picked.values()]
    .sort((a, b) => {
      const ra = brandRank(`${a.store.name ?? ''} ${a.displayName}`);
      const rb = brandRank(`${b.store.name ?? ''} ${b.displayName}`);
      if (ra !== rb) return ra - rb;
      const ca = NATIONAL_CATEGORY_RANK[a.category] ?? 5;
      const cb = NATIONAL_CATEGORY_RANK[b.category] ?? 5;
      return ca - cb || a.displayName.localeCompare(b.displayName, 'vi');
    })
    .slice(0, limit)
    .map(({ product, store }) => ({ product, store }));
}

interface StoreProduct {
  id?: number | null;
  name?: string | null;
  symbol?: string | null;
  price: { buy: number; sell: number; timestamp?: number | null } | null;
}

/** Tính % thay đổi của `current` so với `previous`. */
function pctChange(current: number | null, previous: number | null): number | null {
  if (current == null || previous == null || previous === 0) return null;
  return ((current - previous) / previous) * 100;
}

/** Trừ và làm tròn phân ticks để tránh sai số số học. */
function round(v: number): number {
  return Math.round(v * 100) / 100;
}

/** Giây UTC của 00:00 hôm nay theo múi giờ Việt Nam (UTC+7).
 *  Công thức thuần số học để không phụ thuộc TZ của máy chạy (server UTC). */
function startOfTodayVnSec(): number {
  const nowSec = Math.floor(Date.now() / 1000);
  return Math.floor((nowSec + 7 * 3600) / 86400) * 86400 - 7 * 3600;
}

/** Nhóm lịch sử giá theo ngày (múi giờ VN): mỗi ngày giữ điểm cuối cùng,
 *  trả về mảng { t (giây UTC), buy } đủ 7 ngày, cũ nhất → mới nhất. */
function trendSeries(
  points: PricePoint[],
  count: number,
): { t: number; buy: number }[] {
  const todaySec = startOfTodayVnSec();
  const byDay = new Map<number, PricePoint>();
  for (const p of points) {
    const daySec = Math.floor((p.t + 7 * 3600) / 86400) * 86400 - 7 * 3600;
    if (daySec >= todaySec) continue; // bỏ ngày hôm nay (chưa khép kì)
    const existing = byDay.get(daySec);
    if (!existing || p.t > existing.t) byDay.set(daySec, p);
  }
  return Array.from(byDay.values())
    .sort((a, b) => a.t - b.t)
    .slice(-count);
}

/** Xây dựng dữ liệu bảng giá quốc gia từ các sản phẩm được lọc + lịch sử giá. */
export function buildGoldRows(
  items: { product: StoreProduct; store: Store }[],
  history: Map<number, PricePoint[]>,
): HomeGoldRow[] {
  const rows: HomeGoldRow[] = [];
  for (const { product, store } of items) {
    const price = product.price;
    if (!price) continue;
    const productId = Number(product.id ?? 0);
    const buyRaw = price.buy;
    const sellRaw = price.sell;
    const buy = goldUnitPrice(buyRaw);
    const sell = goldUnitPrice(sellRaw);

    const points = history.get(productId) ?? [];
    const yesterdaySec = startOfTodayVnSec();
    const yesterday = points
      .slice()
      .reverse()
      .find((p) => p.t < yesterdaySec);

    const series = trendSeries(points, 7);
    const trendData = series.map((p) => goldUnitPrice(p.buy));
    const trendPct =
      series.length >= 2
        ? pctChange(series[series.length - 1].buy, series[0].buy)
        : null;

    rows.push({
      productId,
      store: store.name ?? '',
      brandCode: brandCodeFor(product.name ?? ''),
      name: product.name ?? '',
      buy,
      sell,
      yesterdayBuy: yesterday ? goldUnitPrice(yesterday.buy) : null,
      yesterdaySell: yesterday ? goldUnitPrice(yesterday.sell) : null,
      diffBuyPct: yesterday ? pctChange(buy, yesterdayBuyValue(yesterday)) : null,
      diffSellPct: yesterday ? pctChange(sell, yesterdaySellValue(yesterday)) : null,
      trendPct,
      trendData,
    });
  }
  return rows;
}

function yesterdayBuyValue(p: PricePoint): number {
  return goldUnitPrice(p.buy);
}
function yesterdaySellValue(p: PricePoint): number {
  return goldUnitPrice(p.sell);
}

/** Xây dựng thẻ tổng quan VN từ sản phẩm SJC (hoặc sản phẩm đầu tiên có giá). */
export function buildSummary(
  items: { product: StoreProduct; store: Store }[],
  history: Map<number, PricePoint[]>,
): HomeSummary {
  const sjc =
    items.find((i) => String(i.product.name ?? '').toLowerCase().includes('sjc')) ??
    items[0];
  const first = sjc ?? items[0];

  let buy = 0;
  let sell = 0;
  let diffBuyPct: number | null = null;
  let diffSellPct: number | null = null;

  if (first) {
    const price = first.product.price;
    buy = price ? goldUnitPrice(price.buy) : 0;
    sell = price ? goldUnitPrice(price.sell) : 0;
    const points = history.get(Number(first.product.id ?? 0)) ?? [];
    const yesterdaySec = startOfTodayVnSec();
    const yesterday = points
      .slice()
      .reverse()
      .find((p) => p.t < yesterdaySec);
    if (yesterday) {
      const yBuy = goldUnitPrice(yesterday.buy);
      const ySell = goldUnitPrice(yesterday.sell);
      diffBuyPct = pctChange(buy, yBuy);
      diffSellPct = pctChange(sell, ySell);
    }
  }

  const fmt = (n: number) => (n > 0 ? n.toLocaleString('vi-VN', { maximumFractionDigits: 2 }) : '—');
  const pctStr = (v: number | null) => {
    if (v == null) return '—';
    const abs = Math.abs(v);
    return `${v >= 0 ? '▲' : '▼'} ${abs.toFixed(2)}%`;
  };

  return {
    vn: {
      buy: fmt(buy),
      sell: fmt(sell),
      diffBuy: pctStr(diffBuyPct),
      diffSell: pctStr(diffSellPct),
    },
    world: {
      price: '-',
      diff: '-',
      percent: '0%',
      convertedVnd: '0',
    },
  };
}

function marketNumber(value: unknown): number | null {
  if (value === null || value === undefined || value === '') return null;
  const n = Number(String(value).replace(',', '.'));
  return Number.isFinite(n) ? n : null;
}

function marketTrendPct(entry: GoldMarketItem, series: number[]): number | null {
  const raw = String(entry.trend ?? '').replace('%', '').replace(',', '.').trim();
  if (raw !== '') {
    const n = Number(raw);
    if (Number.isFinite(n)) return n;
  }
  return series.length >= 2 ? pctChange(series[series.length - 1], series[0]) : null;
}

/** Lọc/dedupe/sắp xếp `goldMarketList` giống bảng giá quốc gia. Đơn vị giá
 *  phụ thuộc `degree` của query (home dùng 10^7 → triệu đồng/chỉ). */
export function selectNationalMarket(
  entries: GoldMarketItem[],
  limit = 10,
): GoldMarketItem[] {
  const candidates: { entry: GoldMarketItem; name: string }[] = [];
  for (const entry of entries) {
    const name = String(entry.description ?? entry.type ?? '').trim();
    if (!name) continue;
    const buy = marketNumber(entry.buy);
    const sell = marketNumber(entry.sell);
    if (!(buy !== null && buy > 0) || !(sell !== null && sell > 0)) continue;
    candidates.push({ entry, name });
  }
  candidates.sort(
    (a, b) =>
      brandRank(a.name) - brandRank(b.name) || a.name.localeCompare(b.name, 'vi'),
  );
  const seen = new Set<string>();
  const rows: GoldMarketItem[] = [];
  for (const item of candidates) {
    if (seen.has(item.name)) continue;
    seen.add(item.name);
    rows.push(item.entry);
    if (rows.length >= limit) break;
  }
  return rows;
}

/** Dựng `HomeGoldRow` từ GraphQL `goldMarketList` (đã có sẵn yesterday/trend). */
export function buildGoldRowsFromMarket(
  entries: GoldMarketItem[],
  limit = 10,
): HomeGoldRow[] {
  const rows: HomeGoldRow[] = [];
  for (const entry of selectNationalMarket(entries, limit)) {
    const name = String(entry.description ?? entry.type ?? '').trim();
    const buy = marketNumber(entry.buy) ?? 0;
    const sell = marketNumber(entry.sell) ?? 0;
    const yesterdayBuy = marketNumber(entry.yesterdayBuy);
    const yesterdaySell = marketNumber(entry.yesterdaySell);
    const trendData = (entry.trendData ?? [])
      .map((v) => Number(v))
      .filter((v) => Number.isFinite(v));
    rows.push({
      productId: Number(entry.product ?? 0),
      store: '',
      brandCode: brandCodeFor(name),
      name,
      buy,
      sell,
      yesterdayBuy,
      yesterdaySell,
      diffBuyPct: pctChange(buy, yesterdayBuy),
      diffSellPct: pctChange(sell, yesterdaySell),
      trendPct: marketTrendPct(entry, trendData),
      trendData,
    });
  }
  return rows;
}

function formatSummaryFromRow(row: HomeGoldRow | undefined): HomeSummary {
  const fmt = (n: number | null | undefined) =>
    n != null && n > 0 ? n.toLocaleString('vi-VN', { maximumFractionDigits: 2 }) : '—';
  const pctStr = (v: number | null) => {
    if (v == null) return '—';
    return `${v >= 0 ? '▲' : '▼'} ${Math.abs(v).toFixed(2)}%`;
  };
  return {
    vn: {
      buy: fmt(row?.buy),
      sell: fmt(row?.sell),
      diffBuy: pctStr(row?.diffBuyPct ?? null),
      diffSell: pctStr(row?.diffSellPct ?? null),
    },
    world: {
      price: '-',
      diff: '-',
      percent: '0%',
      convertedVnd: '0',
    },
  };
}

/** Thẻ tổng quan VN từ GraphQL `goldMarketList` (ưu tiên SJC, fallback dòng đầu). */
export function buildSummaryFromMarket(entries: GoldMarketItem[]): HomeSummary {
  const rows = buildGoldRowsFromMarket(entries);
  const sjc =
    rows.find((row) => row.name.toLowerCase().includes('sjc')) ?? rows[0];
  return formatSummaryFromRow(sjc);
}

function parsePositiveNumber(value: unknown): number | null {
  if (value === null || value === undefined || value === '') return null;
  const n = Number(String(value).replace(/,/g, ''));
  return Number.isFinite(n) && n > 0 ? n : null;
}

/** Tỷ giá bán USD/VND từ bảng tỷ giá Vietcombank (null nếu chưa có). */
export function usdSellRateFromRows(rows: ExchangeRateRow[]): number | null {
  const usd = rows.find(
    (row) => String(row.currencyCode ?? '').trim().toUpperCase() === 'USD',
  );
  return parsePositiveNumber(usd?.sell);
}

/** Thẻ Vàng thế giới: định dạng giá USD/ounce, diff/percent so với đóng cửa
 *  hôm trước và quy đổi VND/ounce = giá USD/ounce × tỷ giá bán USD/VND. */
export function buildWorldSummary(
  priceUsdOz: unknown,
  prevClose?: unknown,
  usdRate?: unknown,
): WorldGoldSummary {
  const price = parsePositiveNumber(priceUsdOz);
  const prev = parsePositiveNumber(prevClose);
  const rate = parsePositiveNumber(usdRate);
  if (price === null) {
    return {
      price: '-',
      diff: '-',
      percent: '0%',
      convertedVnd: '0',
      prevClose: prev,
      usdRate: rate,
    };
  }
  const priceText = price.toLocaleString('en-US', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  let diff = '-';
  let percent = '0%';
  if (prev !== null) {
    const d = price - prev;
    diff = `${d >= 0 ? '▲' : '▼'} ${Math.abs(d).toFixed(2)}`;
    percent = `${((d / prev) * 100).toFixed(2)}%`;
  }
  const convertedVnd =
    rate !== null
      ? Math.round(price * rate).toLocaleString('vi-VN', { maximumFractionDigits: 0 })
      : '0';
  return {
    price: priceText,
    diff,
    percent,
    convertedVnd,
    prevClose: prev,
    usdRate: rate,
  };
}

/** Nhóm hàng theo tỉnh thành từ locations của tiệm. */
export function buildRegionRows(stores: Store[]): Map<string, HomeRegionRow[]> {
  const byProvince = new Map<string, HomeRegionRow[]>();
  const seen = new Set<string>();
  for (const store of stores) {
    const provinces = (store.locations ?? []).map((l) => l.province).filter(Boolean) as string[];
    for (const province of provinces) {
      for (const product of store.products?.data ?? []) {
        const name = product.name ?? '';
        const price = product.price;
        const key = `${store.id ?? store.name}:${name}`;
        if (!name || !price || !isPositive(price.buy) || !isPositive(price.sell) || seen.has(key)) {
          continue;
        }
        seen.add(key);
        const row: HomeRegionRow = {
          store: store.name ?? '',
          brandCode: brandCodeFor(name),
          product: name,
          buy: goldUnitPrice(price.buy),
          sell: goldUnitPrice(price.sell),
        };
        for (const province of provinces) {
          if (!byProvince.has(province)) byProvince.set(province, []);
          byProvince.get(province)!.push(row);
        }
      }
    }
  }
  for (const rows of byProvince.values()) {
    rows.sort((a, b) => brandRank(a.product) - brandRank(b.product) || a.product.localeCompare(b.product, 'vi'));
  }
  return byProvince;
}

export function buildExchangeRates(
  rows: ExchangeRateRow[],
): ExchangeRateItem[] {
  const items: ExchangeRateItem[] = [];
  for (const item of rows) {
    const code = String(item.currencyCode ?? '');
    const cashVal = parseFloat(String(item.cash ?? ''));
    const sellVal = parseFloat(String(item.sell ?? ''));
    if (!code || !Number.isFinite(cashVal) || cashVal === 0) continue;
    items.push({
      code,
      name: CURRENCY_NAMES[code] || 'Ngoại tệ khác',
      cash: formatMoney(cashVal),
      sell: formatMoney(sellVal),
    });
  }
  return items;
}

function isPositive(v: unknown): boolean {
  return Number.isFinite(Number(v)) && Number(v) > 0;
}

const CURRENCY_NAMES: Record<string, string> = {
  USD: 'Đô la Mỹ',
  EUR: 'Euro',
  GBP: 'Bảng Anh',
  JPY: 'Yên Nhật',
  AUD: 'Đô la Úc',
  SGD: 'Đô la Singapore',
};

/** Ngày bảng giá: d/M/yyyy (ví dụ 5/7/2026). */
export function formatTableDate(date: Date): string {
  return `${date.getDate()}/${date.getMonth() + 1}/${date.getFullYear()}`;
}

/** Đãn thời gian: HH:mm - dd/mm/yyyy. */
export function formatStamp(date: Date): string {
  const hh = date.getHours().toString().padStart(2, '0');
  const mm = date.getMinutes().toString().padStart(2, '0');
  const dd = date.getDate().toString().padStart(2, '0');
  const MM = (date.getMonth() + 1).toString().padStart(2, '0');
  const yyyy = date.getFullYear();
  return `${hh}:${mm} - ${dd}/${MM}/${yyyy}`;
}
