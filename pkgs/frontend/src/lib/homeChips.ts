//! Chip gợi ý nhu cầu trên trang chủ — nội dung UI (không phải dữ liệu tenant),
//! nằm ngoài `lib/mocks/` để bundle production không kéo mock catalog theo.
export interface HomeChip {
  label: string;
  value: string;
  image_url?: string;
}

// Ảnh chip nằm trong S3 (petverse/catalog/chip-*.svg), mở qua /img/products/.
export const homeChips: HomeChip[] = [
  { label: 'Trị kén ăn', value: 'appetite', image_url: '/img/products/chip-appetite.svg' },
  { label: 'Bụng nhạy cảm', value: 'sensitive', image_url: '/img/products/chip-sensitive.svg' },
  { label: 'Pate, Súp thưởng', value: 'wet_treat', image_url: '/img/products/chip-wet.svg' },
  { label: 'Ngừa sỏi thận', value: 'kidney', image_url: '/img/products/chip-kidney.svg' },
  { label: 'Mèo thừa cân', value: 'weight', image_url: '/img/products/chip-weight.svg' },
  { label: 'Hạt khô giòn rụm', value: 'dry', image_url: '/img/products/chip-dry.svg' },
];

/** Chip home → query trang /search. `wet_treat` là tổ hợp UI → `type=wet,treat`. */
export function homeChipSearchQuery(value: string): string {
  if (value === 'wet_treat') return '?type=wet,treat';
  if (value === 'dry') return '?type=dry';
  return `?health_need=${value}`;
}
