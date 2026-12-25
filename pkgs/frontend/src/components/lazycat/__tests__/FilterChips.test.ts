import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import FilterChips from '../FilterChips.svelte';

describe('FilterChips', () => {
  it('hiển thị 6 chip với hình ảnh và label', () => {
    const { getByText, getAllByAltText, container } = render(FilterChips);
    expect(getByText('Hôm nay Boss nhà bạn cần gì?')).toBeInTheDocument();
    // Nền chips (.lc-chips-bg) thuộc header, không nằm trong main/.lc-chips-wrap.
    expect(container.querySelector('.lc-chips-bg')).toBeNull();
    expect(container.querySelector('.lc-chips-wrap > .lc-chips-grid')).toBeInTheDocument();
    expect(getByText('Trị kén ăn')).toBeInTheDocument();
    expect(getByText('Bụng nhạy cảm')).toBeInTheDocument();
    expect(getByText('Pate, Súp thưởng')).toBeInTheDocument();
    expect(getByText('Ngừa sỏi thận')).toBeInTheDocument();
    expect(getByText('Mèo thừa cân')).toBeInTheDocument();
    expect(getByText('Hạt khô giòn rụm')).toBeInTheDocument();
    // Mỗi chip có hình ảnh
    expect(getAllByAltText('Trị kén ăn')).toHaveLength(1);
    expect(getAllByAltText('Ngừa sỏi thận')).toHaveLength(1);
  });

  it('chọn chip thì gọi onSelect', async () => {
    const selected = vi.fn();
    const { getByText } = render(FilterChips, {
      props: { onSelect: selected },
    });

    await fireEvent.click(getByText('Hạt khô giòn rụm'));
    expect(selected).toHaveBeenCalledWith('dry');
  });

  it('chip active có lớp styling khác', async () => {
    const selected = vi.fn();
    const { getByText, container } = render(FilterChips, {
      props: { onSelect: selected },
    });

    await fireEvent.click(getByText('Hạt khô giòn rụm'));
    const chip = container.querySelector('.lc-chip-active');
    expect(chip).toBeInTheDocument();
  });
});
