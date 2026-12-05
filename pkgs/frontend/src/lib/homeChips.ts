//! Chip gợi ý nhu cầu trên trang chủ — nội dung UI (không phải dữ liệu tenant),
//! nằm ngoài `lib/mocks/` để bundle production không kéo mock catalog theo.
export interface HomeChip {
  label: string;
  value: string;
  image_url?: string;
}

export const homeChips: HomeChip[] = [
  { label: 'Trị kén ăn', value: 'appetite', image_url: '/images/chip-appetite.jpg' },
  { label: 'Bụng nhạy cảm', value: 'sensitive', image_url: '/images/chip-sensitive.jpg' },
  { label: 'Pate, Súp thưởng', value: 'wet_treat', image_url: '/images/chip-wet.jpg' },
  { label: 'Ngừa sỏi thận', value: 'kidney', image_url: '/images/chip-kidney.jpg' },
  { label: 'Mèo thừa cân', value: 'weight', image_url: '/images/chip-weight.jpg' },
  { label: 'Hạt khô giòn rụm', value: 'dry', image_url: '/images/chip-dry.jpg' },
];
