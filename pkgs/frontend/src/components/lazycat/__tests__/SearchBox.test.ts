import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import SearchBox from '../SearchBox.svelte';
import { mockFetch } from '../../../test/mockApi';
import { searchStore } from '../../../stores/searchStore';
import { filterStore } from '../../../stores/filterStore';
import { resetFilterCatalog } from '../../../stores/filterCatalogStore';
import { products } from '../../../lib/mocks/products';

describe('SearchBox', () => {
  beforeEach(() => {
    vi.stubEnv('PUBLIC_USE_MOCK', 'true');
    vi.clearAllMocks();
    searchStore.set({ results: [], searched: false, total: 0 });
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

  // jsdom cấm redefine Location.assign → stub cả window.location.
  function stubLocation() {
    const assign = vi.fn();
    const original = window.location;
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { href: original.href, pathname: '/', search: '', assign },
    });
    return { assign, restore: () => Object.defineProperty(window, 'location', { configurable: true, value: original }) };
  }

  it('submitTo: điều hướng sang /search thay vì tìm tại chỗ (home)', async () => {
    const { assign, restore } = stubLocation();
    const { getByPlaceholderText, getByRole, queryByText, container } = render(SearchBox, {
      props: { submitTo: '/search' },
    });
    // Chips "Hôm nay Boss..." render ở main (FilterChips), không nằm trong SearchBox/header.
    expect(queryByText('Hôm nay Boss nhà bạn cần gì?')).toBeNull();
    expect(container.querySelector('.lc-chips-bg')).toBeNull();

    const input = getByPlaceholderText('Nhập tên hạt, pate...');
    await fireEvent.input(input, { target: { value: 'hạt' } });
    await fireEvent.click(getByRole('button', { name: 'Tìm Kiếm' }));

    expect(assign).toHaveBeenCalledWith('/search?q=h%E1%BA%A1t');
    let searched = false;
    searchStore.subscribe((s) => (searched = s.searched))();
    expect(searched).toBe(false);
    restore();
  });

  it('submitTo + ô trống → không điều hướng', async () => {
    const { assign, restore } = stubLocation();
    const { getByRole } = render(SearchBox, { props: { submitTo: '/search' } });
    await fireEvent.click(getByRole('button', { name: 'Tìm Kiếm' }));
    expect(assign).not.toHaveBeenCalled();
    restore();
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

// /search: filter đổi (thêm/bỏ chip/Xoá lọc) phải tự tính lại kết quả ngay;
// không còn filter nào → hiển thị tất cả sản phẩm (mock: 5 sp, kidney → 1).
describe('SearchBox auto-apply filter (/search)', () => {
  const tick = (ms = 450) => new Promise((r) => setTimeout(r, ms));
  const state = () => {
    let s: any;
    searchStore.subscribe((v) => (s = v))();
    return s;
  };

  beforeEach(() => {
    vi.clearAllMocks();
    resetFilterCatalog();
    filterStore.set({ open: false, selected: [] });
    searchStore.set({ results: [], searched: false, total: 0 });
  });

  it('vào /search không param → hiển thị tất cả sản phẩm', async () => {
    render(SearchBox, { props: { showFilter: true } });
    await vi.waitFor(() => expect(state().searched).toBe(true));
    expect(state().results).toHaveLength(products.length);
    expect(state().total).toBe(products.length);
  });

  it('/search ẩn nút Tìm Kiếm, vẫn có nút Lọc và tìm bằng Enter', async () => {
    const { queryByRole, getByRole, getByPlaceholderText } = render(SearchBox, {
      props: { showFilter: true },
    });
    expect(queryByRole('button', { name: 'Tìm Kiếm' })).toBeNull();
    expect(getByRole('button', { name: 'Lọc' })).toBeInTheDocument();

    searchStore.set({ results: [], searched: false, total: 0 });
    const input = getByPlaceholderText('Nhập tên hạt, pate...');
    await fireEvent.input(input, { target: { value: 'Royal' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    await vi.waitFor(() => expect(state().searched).toBe(true));
  });

  it('thêm filter tự tính lại; bỏ chip × cuối cùng → hiện tất cả', async () => {
    const { getAllByRole } = render(SearchBox, { props: { showFilter: true } });
    await vi.waitFor(() => expect(state().searched).toBe(true));

    filterStore.update((s) => ({ ...s, selected: ['kidney'] }));
    await tick();
    expect(state().results).toHaveLength(1);
    expect(state().results[0].id).toBe('prod_003');

    await fireEvent.click(getAllByRole('button', { name: 'Bỏ lọc' })[0]);
    await tick();
    expect(state().results).toHaveLength(products.length);
    expect(state().total).toBe(products.length);
  });

  it('“Xoá lọc” khi có nhiều filter → hiện tất cả', async () => {
    const { getByText } = render(SearchBox, { props: { showFilter: true } });
    await vi.waitFor(() => expect(state().searched).toBe(true));

    filterStore.update((s) => ({ ...s, selected: ['kidney', 'skin'] }));
    await tick();
    expect(state().results).toHaveLength(2);

    await fireEvent.click(getByText('Xoá lọc'));
    await tick();
    expect(state().results).toHaveLength(products.length);
  });
});