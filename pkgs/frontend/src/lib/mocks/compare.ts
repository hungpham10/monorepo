export interface NutritionProfile {
  protein: number;
  fat: number;
  fiber: number;
  moisture: number;
  calcium: number;
  phosphorus: number;
  carb?: number; // backend: required f64 (thiếu phía Sheet → 0.0); optional ở TS cho mock cũ
}

export interface CompareProduct {
  id: string;
  name: string;
  image_url: string;
  price: string;
  product_type: 'dry' | 'wet' | 'treat';
  life_stage: 'kitten' | 'adult' | 'senior' | 'all';
  health_needs: string[];
  nutrition: NutritionProfile;
}

export const compareProducts: CompareProduct[] = [
  {
    id: 'prod_001',
    name: 'Royal Canin Hair & Skin',
    image_url: '/images/royal-canin-hair-skin.jpg',
    price: '~ 230.000đ/1kg',
    product_type: 'dry',
    life_stage: 'adult',
    health_needs: ['skin'],
    nutrition: { protein: 71.4, fat: 20.0, fiber: 5.0, moisture: 8.0, calcium: 1.2, phosphorus: 0.9 },
  },
  {
    id: 'prod_002',
    name: 'Pate cho mèo Royal Canin Adult Instinctive Loaf in Sauce',
    image_url: '/images/royal-canin-adult-instinctive-loaf.jpg',
    price: '~ 41.000đ/1 lon',
    product_type: 'wet',
    life_stage: 'adult',
    health_needs: [],
    nutrition: { protein: 45.0, fat: 30.0, fiber: 2.0, moisture: 82.0, calcium: 0.8, phosphorus: 0.6 },
  },
  {
    id: 'prod_003',
    name: 'Thức ăn ướt cho mèo Royal Canin Aging 12+ Thin Slices',
    image_url: '/images/royal-canin-aging-12-plus.jpg',
    price: '~ 32.000đ/1 lon',
    product_type: 'wet',
    life_stage: 'senior',
    health_needs: ['kidney'],
    nutrition: { protein: 50.0, fat: 25.0, fiber: 3.0, moisture: 80.0, calcium: 0.9, phosphorus: 0.7 },
  },
];
