import { defineConfig } from 'astro/config';
import svelte from '@astrojs/svelte';
import node from '@astrojs/node';

export default defineConfig({
  output: 'server',                 // SSR-everywhere (cache HTML do nginx đảm nhiệm)
  adapter: node({ mode: 'standalone' }),
  integrations: [svelte()],
  server: {
    host: '127.0.0.1',
    port: 4321,
  },
  vite: {
    // Vite dev chặn Host lạ (bảo vệ DNS rebinding) → phải cho phép host dev
    // `*.local` trong /etc/hosts (petverse.local, findaily.local). Image
    // production không chạy Vite dev nên cấu hình này chỉ ảnh hưởng dev.
    server: { allowedHosts: ['.local'] },
  },
  security: {
    // @astrojs/node chỉ dựng `Astro.url` từ Host khi Host khớp allowedDomains;
    // không khớp → fallback `http://localhost` → middleware Host→tenant luôn 404
    // (và mọi request rơi vào tenant của `localhost` nếu tenants.toml có host đó).
    //
    // Multi-tenant = danh sách Host động nằm trong tenants.toml (runtime, không
    // đóng băng vào build) nên không thể liệt kê tĩnh ở đây. Pattern rỗng `{}`
    // khớp mọi hostname/protocol/port: an toàn vì nginx là cổng duy nhất vào
    // Astro và rewrite `Host` + `X-Forwarded-Host` = $host (client không chèn
    // được X-Forwarded-Host giả). Tin `X-Forwarded-Proto: https` cũng cần pattern
    // này để `Astro.url.origin` khớp `Origin` của trình duyệt (origin-check POST).
    // Host lạ vẫn bị src/middleware.ts trả 404 vì không có tenant tương ứng.
    allowedDomains: [{}],
  },
});