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

  it('mỗi chip có màu nền riêng theo Figma', () => {
    const { container } = render(FilterChips);
    const buttons = Array.from(container.querySelectorAll('.lc-chip-tile'));
    const colors = buttons.map((btn) => (btn as HTMLElement).style.getPropertyValue('--chip-bg').trim().toUpperCase());
    expect(colors).toEqual(['#FCF0DD', '#DDFCEB', '#F2DDFC', '#E7E9FF', '#FFE7E7', '#FFEFE7']);
  });

  it('chip từ GraphQL/bundle không có color vẫn nhận màu theo value', () => {
    const { container } = render(FilterChips, {
      props: { items: [{ label: 'Ngừa sỏi thận', value: 'kidney' }] },
    });
    const button = container.querySelector('.lc-chip-tile') as HTMLElement;
    expect(button.style.getPropertyValue('--chip-bg').trim().toUpperCase()).toBe('#E7E9FF');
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
    const chip = container.querySelector('.lc-chip-tile-active');
    expect(chip).toBeInTheDocument();
  });
});
