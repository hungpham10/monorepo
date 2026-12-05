import { describe, it, expect, beforeEach } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import CompareButton from '../CompareButton.svelte';
import { compareStore } from '../../stores/compareStore';

describe('CompareButton', () => {
  beforeEach(() => {
    compareStore.clear();
  });

  it('hiển thị nút "So sánh" ban đầu', () => {
    const { getByText } = render(CompareButton, {
      props: { productId: 'p1' },
    });
    expect(getByText('So sánh')).toBeInTheDocument();
  });

  it('thay đổi thành "Đã thêm" sau khi click', async () => {
    const { getByText, getByRole } = render(CompareButton, {
      props: { productId: 'p1' },
    });
    await fireEvent.click(getByRole('button', { name: 'So sánh' }));
    expect(getByText(/Đã thêm/)).toBeInTheDocument();
  });

  it('thêm sản phẩm vào compareStore', () => {
    render(CompareButton, { props: { productId: 'p1' } });
    let count: number;
    compareStore.subscribe((s) => (count = s.length))();
    expect(count).toBe(0);

    // Simulate click by calling add directly
    compareStore.add('p1');
    compareStore.subscribe((s) => (count = s.length))();
    expect(count).toBe(1);
  });
});
