import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, fireEvent, waitFor } from '@testing-library/svelte';
import ComparePicker from '../ComparePicker.svelte';
import { compareStore } from '../../../stores/compareStore';
import { closeCompareUi, openComparePicker } from '../../../stores/compareUiStore';

// Picker gọi fetchProducts khi mở; test chỉ kiểm tra layout + trạng thái nút OK.
vi.mock('../../../lib/api', () => ({
  createApiClient: () => undefined,
  fetchProducts: async () => ({
    items: [
      { id: 'p1', name: 'Royal Canin Hair & Skin', brand: 'Royal Canin', image_url: '/a.png', product_type: 'dry' },
      { id: 'p2', name: 'Catsrang All Stages', brand: 'Catsrang', image_url: '/b.png', product_type: 'dry' },
      { id: 'p3', name: 'Catsrang Kitten', brand: 'Catsrang', image_url: '/c.png', product_type: 'dry' },
    ],
    total: 3,
    limit: 50,
    offset: 0,
  }),
}));

describe('ComparePicker', () => {
  beforeEach(() => {
    compareStore.clear();
    closeCompareUi();
  });

  it('hiện lưới 2 cột thẻ và ảnh nhỏ khi mở popup', async () => {
    openComparePicker();
    const { container } = render(ComparePicker);

    expect(container.querySelector('.lc-picker')).not.toBeNull();
    await waitFor(() => {
      expect(container.querySelectorAll('.lc-picker-card').length).toBe(3);
    });
    expect(container.querySelectorAll('.lc-picker-img').length).toBe(3);
  });

  it('OK bị tắt khi chưa đủ 2 sản phẩm, bật khi chọn đủ 2', async () => {
    compareStore.add({ id: 'p1', product_type: 'dry' });
    openComparePicker();
    const { container } = render(ComparePicker);
    const ok = container.querySelector('.lc-picker-ok') as HTMLButtonElement;
    expect(ok.disabled).toBe(true);

    await waitFor(() => {
      expect(container.querySelectorAll('.lc-picker-toggle').length).toBe(3);
    });
    // Chọn thêm sản phẩm thứ 2 (thẻ thứ hai trong danh sách).
    const toggles = container.querySelectorAll('.lc-picker-toggle');
    await fireEvent.click(toggles[1] as HTMLElement);
    expect(ok.disabled).toBe(false);
  });
});
