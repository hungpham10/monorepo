import type { FilterCategory } from './mocks/filters';
import type { Product } from './mocks/products';

/** Gom các giá trị filter đã chọn theo từng category (vd: product_type → ['dry']). */
export function selectedByCategory(
  selected: string[],
  cats: FilterCategory[] = [],
): Record<string, string[]> {
  const byCat: Record<string, string[]> = {};
  for (const cat of cats) {
    const vals = cat.options.map((o) => o.value).filter((v) => selected.includes(v));
    if (vals.length) byCat[cat.category] = vals;
  }
  return byCat;
}

/** Đổi value filter → nhãn hiển thị (vd: 'dry' → 'Hạt khô'). */
export function labelFor(value: string, cats: FilterCategory[] = []): string {
  for (const cat of cats) {
    const found = cat.options.find((o) => o.value === value);
    if (found) return found.label;
  }
  return value;
}

/** Lọc danh sách sản phẩm theo các filter đã chọn (mock, không cần API). */
export function applyFiltersToResults(
  products: Product[],
  selected: string[],
  cats: FilterCategory[] = [],
): Product[] {
  if (!selected.length) return products;

  const byCat = selectedByCategory(selected, cats);
  const types = byCat['product_type'] ?? [];
  const stages = byCat['life_stage'] ?? [];
  const healths = byCat['health_need'] ?? [];
  const brands = byCat['brand'] ?? [];

  return products.filter((p) => {
    const okType = types.length === 0 || types.includes(p.product_type);
    const okStage = stages.length === 0 || stages.includes(p.life_stage);
    const okHealth = healths.length === 0 || healths.some((h) => p.health_needs.includes(h));
    const okBrand = brands.length === 0 || brands.includes(p.brand);
    return okType && okStage && okHealth && okBrand;
  });
}
