import { describe, it, expect, beforeAll } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { enrichSnapshot } from '../demoSnapshot';
import type { DemoSnapshot } from '../demoSnapshot';

const SNAPSHOT = path.join(process.cwd(), 'demo', 'snapshot.json');

// Chốt hợp đồng copy với docs/design.json (file 8h6oYge9OqXEed6FULlBUm).
// Mỗi kỳ vọng là một string xuất hiện trong frame "Home" / "Search" / detail.
describe('design contract: copy trong snapshot khớp Figma', () => {
  let snap: DemoSnapshot;

  beforeAll(() => {
    snap = enrichSnapshot(JSON.parse(fs.readFileSync(SNAPSHOT, 'utf8')) as DemoSnapshot);
  });

  it('footer đúng design: "© 2026 LazyCatPetverse. All rights reserved."', () => {
    expect(snap.site_info.copyright).toBe('© 2026 LazyCatPetverse. All rights reserved.');
  });

  it('announcement giữ nguyên nội dung Figma', () => {
    expect(snap.site_info.announcement).toContain(
      '*Mọi thông tin trên website mang tính chất tham khảo dinh dưỡng',
    );
    expect(snap.site_info.announcement).toContain('bác sĩ thú y.');
  });

  it('navigation khớp menu footer Figma', () => {
    const labels = snap.navigation.map((n) => n.label);
    for (const expected of ['Trang chủ', 'Mèo', 'Chó', 'Kiến thức', 'Lazy Cat']) {
      expect(labels, `navigation thiếu "${expected}"`).toContain(expected);
    }
  });

  it('mỗi sản phẩm có đủ trường cho card và detail', () => {
    expect(snap.products.length).toBeGreaterThan(0);
    for (const p of snap.products) {
      for (const field of [
        'id', 'name', 'image_url', 'price', 'brand', 'product_type',
        'life_stage', 'health_needs', 'description', 'nutrition',
      ]) {
        expect(p, `product ${p.id} thiếu ${field}`).toHaveProperty(field);
      }
      // Detail page render "Sản phẩm khác từ" từ similar_products.
      expect(p.similar_products?.length ?? 0, `product ${p.id} cần similar_products`).toBeGreaterThan(0);
    }
  });

  it('similar_products hợp lệ: không trùng id, cùng brand khi có', () => {
    for (const p of snap.products) {
      const related = p.similar_products ?? [];
      expect(related.length, `${p.id} cần ≥1 related`).toBeGreaterThan(0);
      for (const s of related) {
        expect(s.id, `${p.id} không được liệt kê chính nó`).not.toBe(p.id);
        const brandSiblings = snap.products.filter(
          (x) => x.id !== p.id && x.brand === p.brand,
        ).length;
        if (brandSiblings > 0) {
          expect(s.brand, `${s.id} phải cùng brand ${p.brand}`).toBe(p.brand);
        }
      }
    }
  });
});
