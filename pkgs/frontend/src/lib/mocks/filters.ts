// Generated-shape mirror of the backend filter catalog (demo snapshot).
// Live app lấy catalog từ API; file này chỉ là fallback mock khi PUBLIC_USE_MOCK='true'.
import type { FilterCategory } from '../filterTypes';
export type { FilterCategory, FilterOption } from '../filterTypes';

export const filters: FilterCategory[] = [
  {
    "category": "product_type",
    "title": "Loại thức ăn",
    "options": [
      {
        "label": "Hạt khô",
        "value": "dry",
        "bg": "#E8F0FE",
        "fg": "#2456A6"
      },
      {
        "label": "Thức ăn ướt",
        "value": "wet",
        "bg": "#FCE8D5",
        "fg": "#9A4D16"
      },
      {
        "label": "Bánh thưởng",
        "value": "treat",
        "bg": "#F9E2E7",
        "fg": "#A83252"
      }
    ],
    "param": "type",
    "control": "multi"
  },
  {
    "category": "life_stage",
    "title": "Độ tuổi",
    "options": [
      {
        "label": "Mèo con / Chó con",
        "value": "kitten",
        "bg": "#E4F2E8",
        "fg": "#315D43"
      },
      {
        "label": "Trưởng thành",
        "value": "adult",
        "bg": "#EDF3EE",
        "fg": "#315D43"
      },
      {
        "label": "Lớn tuổi",
        "value": "senior",
        "bg": "#E8EDE7",
        "fg": "#526357"
      },
      {
        "label": "Mọi lứa tuổi",
        "value": "all",
        "bg": "#F0F3F0",
        "fg": "#526357"
      }
    ],
    "param": "life_stage",
    "control": "multi"
  },
  {
    "category": "species",
    "title": "Loại thú cưng",
    "options": [
      {
        "label": "Mèo",
        "value": "cat"
      },
      {
        "label": "Chó",
        "value": "dog"
      }
    ],
    "param": "species",
    "control": "multi"
  },
  {
    "category": "health_need",
    "title": "Nhu cầu sức khỏe",
    "options": [
      {
        "label": "Da & lông",
        "value": "skin",
        "bg": "#FCE8D5",
        "fg": "#9A4D16"
      },
      {
        "label": "Tiêu hóa",
        "value": "digestive",
        "bg": "#EAF3EF",
        "fg": "#416B59"
      },
      {
        "label": "Tiết niệu",
        "value": "urinary",
        "bg": "#E8F0FE",
        "fg": "#2456A6"
      },
      {
        "label": "Thận",
        "value": "kidney",
        "bg": "#F0ECF8",
        "fg": "#68518D"
      },
      {
        "label": "Búi lông",
        "value": "hairball",
        "bg": "#F7EBEF",
        "fg": "#92536A"
      },
      {
        "label": "Răng miệng",
        "value": "dental"
      },
      {
        "label": "Khớp",
        "value": "joint"
      },
      {
        "label": "Cân nặng",
        "value": "weight",
        "bg": "#FBF0DF",
        "fg": "#89652E"
      },
      {
        "label": "Tim mạch",
        "value": "heart"
      },
      {
        "label": "Đề kháng",
        "value": "immunity"
      },
      {
        "label": "Kích thích ăn uống",
        "value": "appetite"
      },
      {
        "label": "Bụng nhạy cảm",
        "value": "sensitive"
      },
      {
        "label": "Mèo triệt sản",
        "value": "neutered",
        "bg": "#F9E2E7",
        "fg": "#A83252"
      }
    ],
    "param": "health_need",
    "control": "multi"
  },
  {
    "category": "price",
    "title": "Mức giá",
    "options": [
      {
        "label": "Dưới 50.000đ",
        "value": "lt-50k",
        "min": 0,
        "max": 50000
      },
      {
        "label": "50.000đ - 150.000đ",
        "value": "50k-150k",
        "min": 50000,
        "max": 150000
      },
      {
        "label": "150.000đ - 350.000đ",
        "value": "150k-350k",
        "min": 150000,
        "max": 350000
      },
      {
        "label": "350.000đ - 700.000đ",
        "value": "350k-700k",
        "min": 350000,
        "max": 700000
      }
    ],
    "param": "price",
    "control": "single"
  },
  {
    "category": "brand",
    "title": "Thương hiệu",
    "options": [
      {
        "label": "Cesar",
        "value": "Cesar"
      },
      {
        "label": "Diamond",
        "value": "Diamond"
      },
      {
        "label": "Ganador",
        "value": "Ganador"
      },
      {
        "label": "Happy Dog",
        "value": "Happy Dog"
      },
      {
        "label": "Hill's",
        "value": "Hill's"
      },
      {
        "label": "Me-O",
        "value": "Me-O"
      },
      {
        "label": "Nutrience",
        "value": "Nutrience"
      },
      {
        "label": "Pedigree",
        "value": "Pedigree"
      },
      {
        "label": "Purina Pro Plan",
        "value": "Purina Pro Plan"
      },
      {
        "label": "Royal Canin",
        "value": "Royal Canin"
      },
      {
        "label": "SmartHeart",
        "value": "SmartHeart"
      },
      {
        "label": "Whiskas",
        "value": "Whiskas"
      }
    ],
    "param": "brand",
    "control": "tiles"
  }
];
