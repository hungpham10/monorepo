import { vi } from 'vitest';

export function mockFetch(data: any, status = 200) {
  global.fetch = vi.fn(() =>
    Promise.resolve(
      new Response(JSON.stringify(data), {
        status,
        headers: { 'Content-Type': 'application/json' },
      })
    )
  ) as any;
}