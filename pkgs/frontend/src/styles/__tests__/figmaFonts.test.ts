import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

/**
 * Regression test: các class phải mang đúng font theo Figma (Lato).
 * Đọc trực tiếp file CSS/Svelte scoped style — không cần mount component
 * (tránh lỗi mount() của Svelte 5 + @testing-library).
 */

const read = (rel: string) => readFileSync(resolve(process.cwd(), rel), 'utf8');

/** Lấy nội dung block của rule đầu tiên khớp selector. */
function block(css: string, selector: string): string {
  const i = css.indexOf(selector + ' {');
  if (i === -1) throw new Error(`Không tìm thấy selector: ${selector}`);
  const start = css.indexOf('{', i);
  const end = css.indexOf('}', start);
  return css.slice(start + 1, end);
}

function expectFont(
  css: string,
  selector: string,
  spec: { size: number; weight: number; lineHeight: number },
) {
  const b = block(css, selector);
  expect(b, `${selector} font-size`).toMatch(new RegExp(`font-size:\\s*${spec.size}px`));
  expect(b, `${selector} font-weight`).toMatch(new RegExp(`font-weight:\\s*${spec.weight}`));
  expect(b, `${selector} line-height`).toMatch(
    new RegExp(`line-height:\\s*${spec.lineHeight}(px)?`),
  );
  expect(b, `${selector} font-family Lato`).toMatch(/font-family:\s*var\(--font-lato\)|Lato/);
}

const globalCss = read('src/styles/themes/petverse.css');
const productCard = read('src/components/lazycat/ProductCard.svelte');
const searchBox = read('src/components/lazycat/SearchBox.svelte');
const filterPanel = read('src/components/lazycat/FilterPanel.svelte');

describe('Figma font tokens — global.css', () => {
  it('input tìm kiếm: Lato 400 14px/21px', () => {
    expectFont(globalCss, '.lc-search-input', { size: 14, weight: 400, lineHeight: 21 });
  });

  it('nút "Lọc": Lato 500 14px/21px', () => {
    expectFont(globalCss, '.lc-search-outline-btn', { size: 14, weight: 500, lineHeight: 21 });
  });

  it('nút "Tìm Kiếm": Lato 500 14px/21px', () => {
    expectFont(globalCss, '.lc-search-main-btn', { size: 14, weight: 500, lineHeight: 21 });
  });

  it('label chip Home ("Trị kén ăn"): Lato 600 16px/24px', () => {
    expectFont(globalCss, '.lc-chip-label', { size: 16, weight: 600, lineHeight: 24 });
  });

  it('heading "Hôm nay Boss...": Lato 600 20px/26px', () => {
    expectFont(globalCss, '.lc-section-title', { size: 20, weight: 600, lineHeight: 26 });
  });

  it('title "Bộ Lọc": Lato 600 16px/24px', () => {
    expectFont(globalCss, '.lc-filter-title', { size: 16, weight: 600, lineHeight: 24 });
  });

  it('text phụ: Lato 400 14px/21px', () => {
    expectFont(globalCss, '.lc-text-subtle', { size: 14, weight: 400, lineHeight: 21 });
  });

  it('text footer: Lato 400 14px/21px', () => {
    expectFont(globalCss, '.lc-footer-text', { size: 14, weight: 400, lineHeight: 21 });
  });
});

describe('Figma layout — tokens (global.css)', () => {
  it('số lượng kết quả "N Sản phẩm": Lato 400 14px/21px', () => {
    expectFont(globalCss, '.lc-results-count', { size: 14, weight: 400, lineHeight: 21 });
  });

  it('footer nền cream #FCF0DD', () => {
    expect(block(globalCss, '.lc-footer')).toMatch(/background:\s*var\(--lc-cream/);
  });

  it('lưới kết quả: 2 cột 164px', () => {
    const b = block(globalCss, '.lc-product-grid');
    expect(b).toMatch(/grid-template-columns:\s*repeat\(2,\s*164px\)/);
  });
});

describe('Figma font tokens — ProductCard', () => {
  it('thương hiệu: Lato 400 12px/18px', () => {
    expectFont(productCard, '.lc-product-brand', { size: 12, weight: 400, lineHeight: 18 });
  });
  it('tên sản phẩm: Lato 600 16px/24px', () => {
    expectFont(productCard, '.lc-product-card-title', { size: 16, weight: 600, lineHeight: 24 });
  });

  it('giá: Lato 400 14px/21px', () => {
    expectFont(productCard, '.lc-product-card-price', { size: 14, weight: 400, lineHeight: 21 });
  });

  it('meta ĐẠM/CARB: 12px/18px để mỗi dòng nằm trên một hàng', () => {
    expectFont(productCard, '.lc-product-card-meta', { size: 12, weight: 400, lineHeight: 18 });
  });

  it('nút "So sánh": Lato 500 14px/21px', () => {
    expectFont(productCard, '.lc-compare-btn', { size: 14, weight: 500, lineHeight: 21 });
  });
});

describe('Figma font tokens — SearchBox / FilterPanel', () => {
  it('chip lọc đang chọn: Lato 400 12px/18px', () => {
    expectFont(searchBox, '.lc-chip-active', { size: 12, weight: 400, lineHeight: 18 });
  });

  it('link "Xoá lọc": Lato 500 14px/21px', () => {
    expectFont(searchBox, '.lc-chip-clear', { size: 14, weight: 500, lineHeight: 21 });
  });

  it('title panel "Bộ Lọc": Lato 600 16px/24px', () => {
    expectFont(filterPanel, '.lc-filter-title', { size: 16, weight: 600, lineHeight: 24 });
  });

  it('label checkbox trong panel: Lato 400 14px/21px', () => {
    expectFont(filterPanel, '.lc-filter-label', { size: 14, weight: 400, lineHeight: 21 });
  });
});

describe('Figma layout — brand grid & panel', () => {
  it('panel rộng 340px (Figma)', () => {
    expect(block(filterPanel, '.lc-filter-panel')).toMatch(/width:\s*340px/);
  });

  it('thương hiệu: lưới 4 cột, ô 64×64, gap 12px', () => {
    const grid = block(filterPanel, '.lc-brand-grid');
    expect(grid).toMatch(/grid-template-columns:\s*repeat\(4,\s*64px\)/);
    expect(grid).toMatch(/gap:\s*12px/);
    const tile = block(filterPanel, '.lc-brand-tile');
    expect(tile).toMatch(/width:\s*64px/);
    expect(tile).toMatch(/height:\s*64px/);
  });
});

describe('Figma layout — nhóm filter (global.css)', () => {
  it('các dòng cách nhau 12px (pitch 33px = 21 + 12)', () => {
    const b = block(globalCss, '.lc-filter-options');
    expect(b).toMatch(/gap:\s*12px/);
    expect(b).not.toMatch(/space-y-2/);
  });

  it('dòng checkbox KHÔNG có border và không có padding', () => {
    const b = block(globalCss, '.lc-filter-option');
    expect(b).toMatch(/border:\s*0/);
    expect(b).toMatch(/padding:\s*0/);
    expect(b).toMatch(/min-height:\s*21px/);
    expect(b).toMatch(/gap:\s*8px/);
  });

  it('nhóm cách nhau 12px trên/dưới (không dùng margin 16px)', () => {
    const b = block(globalCss, '.lc-filter-section');
    expect(b).toMatch(/padding:\s*12px 0/);
  });
});
