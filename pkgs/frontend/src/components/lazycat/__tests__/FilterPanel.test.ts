import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, fireEvent, screen } from '@testing-library/svelte';
import SearchBox from '../SearchBox.svelte';
import { filterStore } from '../../../stores/filterStore';
import { resetFilterCatalog } from '../../../stores/filterCatalogStore';

// Fixture/mock cho unit test; app mặc định live/API.
vi.stubEnv('PUBLIC_USE_MOCK', 'true');

describe('Sidebar bộ lọc (trang /search)', () => {
  beforeEach(() => {
    filterStore.set({ open: false, selected: [] });
    resetFilterCatalog();
  });

  it('bấm nút "Lọc" thì sidebar hiện ra', async () => {
    const { container } = render(SearchBox, { props: { showFilter: true } });

    expect(container.querySelector('.lc-filter-panel')).toBeNull();

    await fireEvent.click(screen.getByRole('button', { name: 'Lọc' }));

    expect(container.querySelector('.lc-filter-panel')).not.toBeNull();
    expect(screen.getByText('Bộ Lọc')).toBeTruthy();
  });

  it('bấm X thì sidebar đóng', async () => {
    const { container } = render(SearchBox, { props: { showFilter: true } });

    await fireEvent.click(screen.getByRole('button', { name: 'Lọc' }));
    expect(container.querySelector('.lc-filter-panel')).not.toBeNull();

    await fireEvent.click(screen.getByRole('button', { name: 'Đóng' }));
    expect(container.querySelector('.lc-filter-panel')).toBeNull();
  });

  it('trang home (showFilter=false) không có nút Lọc', () => {
    render(SearchBox, { props: { showFilter: false } });
    expect(screen.queryByRole('button', { name: 'Lọc' })).toBeNull();
  });

  it('sidebar hiển thị các nhóm filter tải từ API', async () => {
    render(SearchBox, { props: { showFilter: true } });
    await fireEvent.click(screen.getByRole('button', { name: 'Lọc' }));

    // chờ loadFilters() (mock async)
    await screen.findByText('Loại thức ăn');
    expect(screen.getByText('Độ tuổi')).toBeTruthy();
    expect(screen.getByText('Nhu cầu sức khỏe')).toBeTruthy();
    expect(screen.getByText('Mức giá')).toBeTruthy();
    expect(screen.getByText('Thương hiệu')).toBeTruthy();
  });
});
