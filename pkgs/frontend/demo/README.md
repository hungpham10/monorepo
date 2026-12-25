# Demo snapshot — fixture/test (app mặc định live/API)

App mặc định live: SSR và island gọi API/GraphQL trực tiếp, không embed snapshot.
`demo/snapshot.json` chỉ còn cho test/fixture và mock tường minh
(`PUBLIC_USE_MOCK='true'`); không còn `<DemoData>` nhúng JSON vào trang.

- `src/lib/demoSnapshot.ts` / `demoSnapshot.server.ts`: shape/loader cho test
  và mock tường minh.
- `src/lib/api.ts`, `graphql.ts`, `fetchScreen.ts`: nhánh mock chỉ chạy khi
  `PUBLIC_USE_MOCK='true'`; mặc định (không set hoặc `'false'`) là live.
- Muốn chạy offline/mock: `PUBLIC_USE_MOCK=true npm run dev` (chủ yếu cho
  test/unit; không còn snapshot nhúng vào DOM nên island mock fallback TS
  mocks). Dev live nên dùng host đã map trong bundle (`petverse.local`,
  `findaily.local`), không dùng `localhost` cũ.
- Production/dev mặc định: `PUBLIC_USE_MOCK` không set hoặc `'false'` → API.