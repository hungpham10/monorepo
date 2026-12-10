//! Theme token → CSS variables (dùng bởi ThemeVars.astro).
//!
//! Bundle tokens đã là key `--lc-*` (docs/06); key trần (không có `--`)
//! được thêm tiền tố `--lc-`. Chỉ nhận key an toàn ([a-z0-9-]) và value
//! không rỗng để không thể chèn CSS lạ từ file config.

export function themeVarName(key: string): string {
  return key.startsWith('--') ? key : `--lc-${key}`;
}

export function isSafeThemeKey(key: string): boolean {
  return /^(--)?[a-z0-9-]+$/i.test(key);
}

/** Render `:root{...}` declarations từ theme tokens, bỏ qua entry không an toàn. */
export function themeVarsCss(tokens: Record<string, string>): string {
  return Object.entries(tokens)
    .filter(([key, value]) => isSafeThemeKey(key) && typeof value === 'string' && value.length > 0)
    .map(([key, value]) => `${themeVarName(key)}: ${value};`)
    .join(' ');
}
