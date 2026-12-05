export interface Feedback {
  id: string;
  message: string;
  product_name?: string;
  created_at: string;
}

export const feedbackList: Feedback[] = [
  {
    id: 'fb_001',
    message: 'Mong có thêm sản phẩm hỗ trợ tiêu hóa cho mèo con.',
    product_name: 'Royal Canin Kitten',
    created_at: '2026-10-27T03:53:31Z',
  },
];