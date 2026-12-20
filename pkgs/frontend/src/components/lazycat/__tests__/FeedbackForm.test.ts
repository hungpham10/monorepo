import { describe, it, expect } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import FeedbackForm from '../FeedbackForm.svelte';
import { mockFetch } from '../../../test/mockApi';

describe('FeedbackForm', () => {
  it('chỉ có 1 ô nhập (Figma: không tách ô tên sản phẩm)', async () => {
    const { getAllByRole } = render(FeedbackForm);
    expect(getAllByRole('textbox')).toHaveLength(1);
  });

  it('gửi thành công hiển thị thông báo', async () => {
    mockFetch({ id: 'fb_1', message: 'ok', created_at: '2026-10-27T00:00:00Z' });
    const { getByPlaceholderText, getByRole, getByText } = render(FeedbackForm);

    await fireEvent.input(getByPlaceholderText('Nhập góp ý, tên sản phẩm bạn cần...'), {
      target: { value: 'Thêm sản phẩm mới' },
    });
    await fireEvent.click(getByRole('button', { name: 'Gửi Ngay' }));

    expect(await getByText('Đã gửi góp ý thành công.')).toBeInTheDocument();
  });
});
