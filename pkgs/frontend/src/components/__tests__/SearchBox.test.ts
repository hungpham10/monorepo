import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import SearchBox from '../SearchBox.svelte';
import { mockFetch } from '../../test/mockApi';
import { searchStore } from '../../stores/searchStore';

describe('SearchBox', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    searchStore.set({ results: [], searched: false });
  });

  it('gọi search khi nhấn nút Tìm Kiếm', async () => {
    mockFetch({ items: [], total: 0, limit: 20, offset: 0 });
    const { getByPlaceholderText, getByRole } = render(SearchBox);

    const input = getByPlaceholderText('Nhập tên hạt, pate...');
    await fireEvent.input(input, { target: { value: 'hạt' } });
    await fireEvent.click(getByRole('button', { name: 'Tìm Kiếm' }));

    // USE_MOCK: kết quả lấy từ mock layer, không gọi mạng
    let searched = false;
    searchStore.subscribe((s) => (searched = s.searched))();
    expect(searched).toBe(true);
  });

  it('không gọi search khi ô trống', async () => {
    mockFetch({ items: [] });
    const { getByRole } = render(SearchBox);
    await fireEvent.click(getByRole('button', { name: 'Tìm Kiếm' }));
    expect(fetch).not.toHaveBeenCalled();
  });

  it('hiển thị empty state khi không có kết quả', async () => {
    mockFetch({ items: [], total: 0 });
    const { getByPlaceholderText, getByRole, getByText } = render(SearchBox);
    const input = getByPlaceholderText('Nhập tên hạt, pate...');
    await fireEvent.input(input, { target: { value: 'xyz' } });
    await fireEvent.click(getByRole('button', { name: 'Tìm Kiếm' }));
    expect(await getByText('Chưa tìm thấy loại hạt/pâté bạn cần?')).toBeInTheDocument();
  });
});