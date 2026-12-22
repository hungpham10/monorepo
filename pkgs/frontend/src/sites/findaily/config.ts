/*! Phần TRÌNH BÀY của tenant findaily (hosts/slug/brand/theme nằm trong bundle).
 * Investing page (`/gia-vang`) port từ algorithm `pkgs/frontend/finpathvn`,
 * gate theo `site.slug === 'findaily'`.
 * `/gia-vang-the-gioi` và `/lai-suat` tạm gỡ khỏi nav + sitemap (route đã
 * xoá); component CandleChart, ExchangeRateTable và seed screen `gold-chart`
 * vẫn giữ để bật lại sau.
 */
export const findailyNav = [
  { label: 'Trang Chủ', href: '/' },
  { label: 'Bảng Giá Vàng', href: '/#prices' },
  { label: 'Tỷ giá ngân hàng', href: '/#exchange-rates' },
  { label: 'Tiệm Vàng', href: '/gia-vang' },
];
