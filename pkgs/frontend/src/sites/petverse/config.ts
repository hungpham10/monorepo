//! Phần TRÌNH BÀY của tenant petverse (hosts/slug/brand nằm trong bundle.json).
//! Theme tokens lấy từ bundle (theme.tokens) và render thành CSS variables
//! lúc request (xem components/shared/ThemeVars.astro) — KHÔNG hard-code trong code
//! để thêm site mới chỉ cần backend export bundle + reload.

/// Nhãn hiển thị cho route dùng chung `/category/[slug]`.
/// (Không map sang URL khác: `/meo`, `/cho` không tồn tại → tránh link chết.)
export const categoryLabels: Record<string, string> = {
  meo: 'Mèo',
  cho: 'Chó',
};
