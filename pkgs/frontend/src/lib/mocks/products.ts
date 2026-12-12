export interface Product {
  id: string;
  name: string;
  image_url: string;
  price: string;
  brand: string;
  species?: string; // 'cat' | 'dog' | 'all' (D5 — demo snapshot; backend cột Sheet khi Phase A)
  product_type: 'dry' | 'wet' | 'treat';
  life_stage: 'kitten' | 'adult' | 'senior' | 'all';
  health_needs: string[];
  protein_pct?: number;
  carb_pct?: number;
  nutrition?: NutritionProfile;
  description: string;
  /** Detail-only (Figma tabs); list responses omit them (docs/08 §3.1). */
  ingredients?: string;
  highlights?: string[];
  warnings?: string[];
  similar_products?: Product[];
}

export interface NutritionProfile {
  protein: number;
  fat: number;
  fiber: number;
  moisture: number;
  calcium: number;
  phosphorus: number;
  carb?: number; // backend: required f64 (thiếu phía Sheet → 0.0); optional ở TS cho mock cũ
}

export const products: Product[] = [
  {
    id: 'prod_001',
    name: 'Royal Canin Hair & Skin',
    image_url: '/images/royal-canin-hair-skin.jpg',
    price: '~ 230.000đ/1kg',
    brand: 'royal-canin',
    product_type: 'dry',
    life_stage: 'adult',
    health_needs: ['skin'],
    protein_pct: 71.4,
    carb_pct: 1.4,
    description:
      'Thức ăn hạt hỗ trợ da và lông cho mèo trưởng thành. Công thức cân đối giúp giảm rụng lông và nuôi dưỡng bộ lông mềm mượt.',
    similar_products: [],
  },
  {
    id: 'prod_002',
    name: 'Pate cho mèo Royal Canin Adult Instinctive Loaf in Sauce',
    image_url: '/images/royal-canin-adult-instinctive-loaf.jpg',
    price: '~ 41.000đ/1 lon',
    brand: 'royal-canin',
    product_type: 'wet',
    life_stage: 'adult',
    health_needs: [],
    protein_pct: 71.4,
    carb_pct: 1.4,
    description:
      'Pate mềm với nước sốt, phù hợp cho mèo trưởng thành. Dễ tiêu hóa, hấp dẫn khẩu vị.',
    similar_products: [],
  },
  {
    id: 'prod_003',
    name: 'Thức ăn ướt cho mèo Royal Canin Aging 12+ Thin Slices',
    image_url: '/images/royal-canin-aging-12-plus.jpg',
    price: '~ 32.000đ/1 lon',
    brand: 'royal-canin',
    product_type: 'wet',
    life_stage: 'senior',
    health_needs: ['kidney'],
    protein_pct: 71.4,
    carb_pct: 1.4,
    description:
      'Thức ăn ướt dành cho mèo lớn tuổi từ 12 tuổi trở lên, hỗ trợ chức năng thận và sức khỏe tổng thể.',
    similar_products: [],
  },
  {
    id: 'prod_004',
    name: 'Royal Canin Urinary Care',
    image_url: '/images/royal-canin-urinary-care.jpg',
    price: '~ 215.000đ/1kg',
    brand: 'royal-canin',
    product_type: 'dry',
    life_stage: 'adult',
    health_needs: ['urinary'],
    protein_pct: 68.2,
    carb_pct: 12.6,
    description:
      'Hỗ trợ đường tiết niệu, giúp giảm nguy cơ hình thành sỏi thận và sỏi bàng quang ở mèo.',
    similar_products: [],
  },
  {
    id: 'prod_005',
    name: 'Royal Canin Hairball Care',
    image_url: '/images/royal-canin-hairball-care.jpg',
    price: '~ 198.000đ/1kg',
    brand: 'royal-canin',
    product_type: 'dry',
    life_stage: 'adult',
    health_needs: ['hairball'],
    protein_pct: 69.5,
    carb_pct: 14.2,
    description:
      'Hỗ trợ hạn chế búi lông, thúc đẩy quá trình đào thải lông qua đường tiêu hóa.',
    similar_products: [],
  },
];