import { describe, it, expect } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

/**
 * Regression test: mỗi tenant dùng bộ CSS/theme riêng, không load chung
 * class/token của petverse. Base Tailwind/reset nằm ở global.css, còn token
 * màu/font/class component nằm ở styles/themes/<slug>.css và chỉ layout của
 * tenant đó import.
 */

const read = (rel: string) => readFileSync(resolve(process.cwd(), rel), 'utf8');

const globalCss = read('src/styles/global.css');
const petverseCss = read('src/styles/themes/petverse.css');
const findailyCss = read('src/styles/themes/findaily.css');
const findailyLayout = read('src/components/findaily/FindailyLayout.astro');

function listAstro(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(resolve(process.cwd(), dir), { withFileTypes: true })) {
    const rel = `${dir}/${entry.name}`;
    if (entry.isDirectory()) out.push(...listAstro(rel));
    else if (entry.name.endsWith('.astro')) out.push(rel);
  }
  return out;
}

describe('tenant themes — CSS isolation', () => {
  it('global.css chỉ là base dùng chung, không chứa token/class petverse', () => {
    expect(globalCss).not.toMatch(/\.lc-[a-z-]+/);
    expect(globalCss).not.toMatch(/--lc-ink\s*:/);
    expect(globalCss).not.toMatch(/--font-sans\s*:/);
  });

  it('theme petverse có token/class riêng, không lẫn findaily', () => {
    expect(petverseCss).toMatch(/--font-sans:\s*Lato/);
    expect(petverseCss).toMatch(/\.lc-header\s*\{/);
    expect(petverseCss).not.toMatch(/#0069A8|#F8FAFC/);
  });

  it('theme findaily có token/font riêng, không chứa class petverse', () => {
    expect(findailyCss).toMatch(/--font-sans:.*\bInter\b/);
    expect(findailyCss).toMatch(/--color-primary:\s*#0069A8/);
    expect(findailyCss).not.toMatch(/\.lc-[a-z-]+\s*\{/);
    expect(findailyCss).not.toMatch(/Lato/);
  });

  it('FindailyLayout chỉ import base + theme findaily', () => {
    expect(findailyLayout).toContain("styles/global.css");
    expect(findailyLayout).toContain("styles/themes/findaily.css");
    expect(findailyLayout).not.toContain('petverse.css');
  });

  it('mọi page petverse import theme petverse, không import theme findaily', () => {
    const findailyOwned = ['src/pages/findaily/'];
    // 404 dùng FindailyLayout cho findaily và fallback neutral cho tenant khác.
    const dispatcherPages = new Set(['src/pages/404.astro']);
    const pages = listAstro('src/pages')
      .filter((p) => !findailyOwned.some((prefix) => p.startsWith(prefix)))
      .filter((p) => !dispatcherPages.has(p));
    for (const page of pages) {
      const src = read(page);
      expect(src, `${page} phải import petverse.css`).toContain('styles/themes/petverse.css');
      expect(src, `${page} không được import findaily.css`).not.toContain('findaily.css');
    }
  });

  it('các page findaily dùng FindailyLayout, không import theme petverse', () => {
    const findailyPages = listAstro('src/pages').filter((p) =>
      p.startsWith('src/pages/findaily/'),
    );
    expect(findailyPages.length).toBeGreaterThanOrEqual(4);
    for (const page of findailyPages) {
      const src = read(page);
      expect(src, `${page} phải dùng FindailyLayout`).toContain('FindailyLayout');
      expect(src, `${page} không được import petverse.css`).not.toContain('petverse.css');
    }
  });
});
