export interface FilterOption {
  label: string;
  value: string;
  image_url?: string;
}

export interface FilterCategory {
  category: string;
  /** Nhãn hiển thị (Figma: "Loại thức ăn", "Độ tuổi", ...) */
  title?: string;
  options: FilterOption[];
}

export const filters: FilterCategory[] = [
  {
    category: 'product_type',
    title: 'Loại thức ăn',
    options: [
      { label: 'Hạt khô', value: 'dry' },
      { label: 'Thức ăn ướt', value: 'wet' },
      { label: 'Bánh thưởng', value: 'treat' },
    ],
  },
  {
    category: 'life_stage',
    title: 'Độ tuổi',
    options: [
      { label: 'Mèo con', value: 'kitten' },
      { label: 'Mèo trưởng thành', value: 'adult' },
      { label: 'Mèo lớn tuổi', value: 'senior' },
      { label: 'Mọi lứa tuổi', value: 'all' },
    ],
  },
  {
    category: 'species',
    title: 'Loại thú cưng',
    options: [
      { label: 'Mèo', value: 'cat' },
      { label: 'Chó', value: 'dog' },
    ],
  },
  {
    category: 'health_need',
    title: 'Nhu cầu sức khỏe',
    options: [
      { label: 'Hỗ trợ thận', value: 'kidney' },
      { label: 'Hỗ trợ tiết niệu', value: 'urinary' },
      { label: 'Kiểm soát cân nặng', value: 'weight' },
      { label: 'Hạn chế búi lông', value: 'hairball' },
      { label: 'Hỗ trợ tiêu hoá', value: 'digestive' },
      { label: 'Da và lông', value: 'skin' },
      { label: 'Mèo triệt sản', value: 'neutered' },
    ],
  },
  {
    // Figma: 4 khoảng giá VND; value là bucket FE, map sang price_min/max.
    category: 'price',
    title: 'Mức giá',
    options: [
      { label: 'Dưới 50.000đ', value: 'lt-50k' },
      { label: '50.000đ - 150.000đ', value: '50k-150k' },
      { label: '150.000đ - 350.000đ', value: '150k-350k' },
      { label: '350.000đ - 700.000đ', value: '350k-700k' },
    ],
  },
  {
    /* Figma: nhóm "thương hiệu" (18 thương hiệu, nằm cuối sidebar) */
    category: 'brand',
    title: 'Thương hiệu',
    options: [
      { label: 'Royal Canin', value: 'royal-canin' },
      { label: 'Catsrang', value: 'catsrang' },
      { label: 'Reflex', value: 'reflex' },
      { label: 'Orijen', value: 'orijen' },
      { label: 'Nutrience', value: 'nutrience' },
      { label: 'Taste of the Wild', value: 'taste-of-the-wild' },
      { label: 'Snappy Tom', value: 'snappy-tom' },
      { label: 'Whiskas', value: 'whiskas' },
      { label: "Cat's Eye", value: 'cats-eye' },
      { label: 'Me-O', value: 'me-o' },
      { label: "Today's Dinner", value: 'todays-dinner' },
      { label: 'Minino', value: 'minino' },
      { label: "Cat's On", value: 'cats-on' },
      { label: 'Nutri Plan', value: 'nutri-plan' },
      { label: 'Maxime', value: 'maxime' },
      { label: 'Silver Spoon', value: 'silver-spoon' },
      { label: 'Bite of Wild', value: 'bite-of-wild' },
      { label: 'TEB! City', value: 'teb-city' },
    ],
  },
];
