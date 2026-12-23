/*! Phần TRÌNH BÀY của tenant findaily (hosts/slug/brand/theme nằm trong bundle).
 * Trang chủ `/`, `/gia-vang`, `/gia-vang-the-gioi`, `/lai-suat` port từ
 * algorithm `pkgs/frontend/finpathvn`, gate theo `site.slug === 'findaily'`.
 * `/` của tenant này được middleware rewrite sang `/findaily/home`, nên layout
 * findaily không bị lẫn theme petverse.
 */
export const findailyNav = [
  { label: 'Trang Chủ', href: '/' },
  { label: 'Bảng Giá Vàng', href: '/#prices' },
  { label: 'Tỷ giá ngân hàng', href: '/#exchange-rates' },
  { label: 'Phân Tích Kỹ Thuật', href: '/gia-vang-the-gioi' },
  { label: 'Lãi suất ngân hàng', href: '/lai-suat' },
  { label: 'Tiệm Vàng', href: '/gia-vang' },
];
