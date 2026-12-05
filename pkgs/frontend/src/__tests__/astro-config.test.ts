import { describe, it, expect, beforeAll } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';

// Regression guard cho multi-tenant Host resolution.
//
// @astrojs/node dựng `Astro.url` từ Host header CHỈ KHI Host khớp
// `security.allowedDomains`; không khớp → fallback `http://localhost`.
// Hệ quả khi danh sách rỗng:
//   - `Astro.url.hostname === 'localhost'` → middleware Host→tenant trả 404 cho
//     mọi host thật (petverse.vn, www.petverse.vn) → toàn site 404.
//   - nếu tenants.toml có host `localhost` thì MỌI host lạ lại render tenant đó.
// Danh sách Host là dữ liệu runtime (tenants.toml) nên phải dùng pattern rỗng
// `{}` (khớp mọi host/protocol/port) — không thể liệt kê tĩnh ở build.
//
// Đọc file dạng text (không import) để test không kéo cả toolchain Astro vào.
let configSource = '';

beforeAll(() => {
  configSource = fs.readFileSync(path.resolve(process.cwd(), 'astro.config.mjs'), 'utf-8');
});

describe('astro.config security.allowedDomains', () => {
  it('declares a security.allowedDomains block', () => {
    expect(configSource).toMatch(/security\s*:\s*\{/);
    expect(configSource).toMatch(/allowedDomains\s*:\s*\[/);
  });

  it('contains a catch-all `{}` pattern (not an empty list)', () => {
    const match = configSource.match(/allowedDomains\s*:\s*\[([^\]]*)\]/);
    expect(match, 'allowedDomains không tìm thấy trong astro.config.mjs').toBeTruthy();
    const body = match![1];
    // [] hoặc [ ] → rỗng → adapter bỏ qua Host header (bug 404 toàn site).
    expect(body.replace(/\/\*[\s\S]*?\*\//g, '').trim()).not.toBe('');
    // phải có ít nhất một pattern rỗng = khớp mọi host
    expect(body).toMatch(/\{\s*\}/);
  });
});
