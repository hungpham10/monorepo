/*! Phần TRÌNH BÀY của tenant findaily (hosts/slug/brand/theme nằm trong bundle).
 * Investing pages (`/gia-vang`, `/lai-suat`, trading chart) port từ
 * algorithm `pkgs/frontend/finpathvn` sẽ gate theo `site.slug === 'findaily'`
 * ở phase sau; hiện tại tenant này lên sóng qua bundle + API investing,
 * route dùng chung chỉ render mặc định.
 */
export const findailyNav = [
  { href: '/gia-vang', label: 'Giá vàng' },
  { href: '/gia-vang-the-gioi', label: 'Giá vàng thế giới' },
  { href: '/lai-suat', label: 'Lãi suất' },
];
