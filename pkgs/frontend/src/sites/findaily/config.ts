/*! Phần TRÌNH BÀY của tenant findaily (hosts/slug/brand/theme nằm trong bundle).
 * Trang chủ `/`, `/gia-vang`, `/gia-vang-the-gioi`, `/lai-suat` port từ
 * algorithm `pkgs/frontend/finpathvn`, gate theo `site.slug === 'findaily'`.
 * `/` của tenant này được middleware rewrite sang `/findaily/home`, nên layout
 * findaily không bị lẫn theme petverse.
 */

/**
 * Bật/tắt từng khối của tenant. `false` = ẩn khỏi menu, bỏ khối trên trang
 * chủ và route trả 404. Home hiện bật bảng giá quốc gia + tỷ giá
 * Vietcombank (khối design 2:298 / 2:499); trang Tiệm Vàng (`/gia-vang`,
 * `/gia-vang/[store]`) bật để tra cứu giá vàng theo từng tiệm; các trang
 * chi tiết khác đang tắt để chưa mở route.
 */
export const findailyFeatures = {
  goldPriceTable: true,
  exchangeRate: true,
  technicalAnalysis: false,
  bankRates: false,
  storeDirectory: true,
};

export type FindailyFeature = keyof typeof findailyFeatures;

interface NavItem {
  label: string;
  href: string;
  feature?: FindailyFeature;
}

const NAV: NavItem[] = [
  { label: 'Trang Chủ', href: '/' },
  { label: 'Bảng Giá Vàng', href: '/#prices', feature: 'goldPriceTable' },
  { label: 'Tỷ giá ngân hàng', href: '/#exchange-rates', feature: 'exchangeRate' },
  { label: 'Phân Tích Kỹ Thuật', href: '/gia-vang-the-gioi', feature: 'technicalAnalysis' },
  { label: 'Lãi suất ngân hàng', href: '/lai-suat', feature: 'bankRates' },
  { label: 'Tiệm Vàng', href: '/gia-vang', feature: 'storeDirectory' },
];

export const findailyNav = NAV.filter(
  (item) => !item.feature || findailyFeatures[item.feature],
).map(({ label, href }) => ({ label, href }));

/** Prefix route đang trả 404 theo cờ trên — `sitemap.xml` bỏ các URL này. */
export const findailyHiddenPrefixes: string[] = [
  ...(findailyFeatures.storeDirectory ? [] : ['/gia-vang']),
  ...(findailyFeatures.bankRates ? [] : ['/lai-suat']),
  ...(findailyFeatures.technicalAnalysis ? [] : ['/gia-vang-the-gioi']),
];
