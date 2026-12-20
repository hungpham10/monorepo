import { describe, it, expect, beforeEach } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import CompareBar from '../CompareBar.svelte';
import { compareStore } from '../../../stores/compareStore';
import { compareUiStore, openCompareConflict, closeCompareUi } from '../../../stores/compareUiStore';

describe('CompareBar', () => {
  beforeEach(() => {
    compareStore.clear();
    closeCompareUi();
  });

  it('không hiện thanh khi chưa chọn sản phẩm nào', () => {
    const { container } = render(CompareBar);
    expect(container.querySelector('.lc-compare-bar')).toBeNull();
  });

  it('hiện "So Sánh Ngay" khi đã chọn ≥1 sản phẩm', () => {
    compareStore.add({ id: 'p1', product_type: 'dry' });
    const { getByText } = render(CompareBar);
    expect(getByText('So Sánh Ngay')).toBeInTheDocument();
  });

  it('popup khác loại hiện khi mở conflict, đóng bằng "Đã Hiểu"', async () => {
    openCompareConflict();
    const { getByText, getByRole } = render(CompareBar);

    expect(getByText('Không thể so sánh khác loại')).toBeInTheDocument();
    expect(getByText('Bạn chỉ có thể so sánh các sản phẩm cùng loại (Ví dụ: Hạt với Hạt hoặc Pate với Pate)')).toBeInTheDocument();

    await fireEvent.click(getByRole('button', { name: 'Đã Hiểu' }));
    let open = true;
    compareUiStore.subscribe((s) => (open = s.conflictOpen))();
    expect(open).toBe(false);
  });
});
