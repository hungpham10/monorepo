//! Chip gợi ý nhu cầu trên trang chủ — nội dung UI (không phải dữ liệu tenant),
//! nằm ngoài `lib/mocks/` để bundle production không kéo mock catalog theo.
export interface HomeChip {
  label: string;
  value: string;
  image_url?: string;
  color?: string;
}

// Màu nền từng chip theo Figma Home frame (3826:864).
export const homeChipColors: Record<string, string> = {
  appetite: '#FCF0DD',
  sensitive: '#DDFCEB',
  wet_treat: '#F2DDFC',
  kidney: '#E7E9FF',
  weight: '#FFE7E7',
  dry: '#FFEFE7',
};

/** Màu nền chip: ưu tiên `chip.color`, fallback theo value cho GraphQL/bundle. */
export function homeChipColor(chip: Pick<HomeChip, 'value' | 'color'>): string {
  return chip.color ?? homeChipColors[chip.value] ?? '#FCF0DD';
}

// Ảnh chip nằm trong S3 (petverse/catalog/chip-*.svg), mở qua /img/products/.
export const homeChips: HomeChip[] = [
  { label: 'Trị kén ăn', value: 'appetite', image_url: '/img/products/chip-appetite.svg', color: homeChipColors.appetite },
  { label: 'Bụng nhạy cảm', value: 'sensitive', image_url: '/img/products/chip-sensitive.svg', color: homeChipColors.sensitive },
  { label: 'Pate, Súp thưởng', value: 'wet_treat', image_url: '/img/products/chip-wet.svg', color: homeChipColors.wet_treat },
  { label: 'Ngừa sỏi thận', value: 'kidney', image_url: '/img/products/chip-kidney.svg', color: homeChipColors.kidney },
  { label: 'Mèo thừa cân', value: 'weight', image_url: '/img/products/chip-weight.svg', color: homeChipColors.weight },
  { label: 'Hạt khô giòn rụm', value: 'dry', image_url: '/img/products/chip-dry.svg', color: homeChipColors.dry },
];

/** Nhãn dự phòng cho value chip Home khi catalog chưa có vocabulary. */
export const homeChipLabels: Record<string, string> = Object.fromEntries(
  homeChips.map((chip) => [chip.value, chip.label]),
);

/** Chip home → query trang /search. `wet_treat` là tổ hợp UI → `type=wet,treat`. */
export function homeChipSearchQuery(value: string): string {
  if (value === 'wet_treat') return '?type=wet,treat';
  if (value === 'dry') return '?type=dry';
  return `?health_need=${value}`;
}
