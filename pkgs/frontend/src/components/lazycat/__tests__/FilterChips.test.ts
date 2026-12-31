import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import FilterChips, { type HomeChipItem } from '../FilterChips.svelte';

// Items đúng shape bundle/GraphQL (`content.items`) — chip là dữ liệu, không
// còn danh sách hardcode trong component.
const items: HomeChipItem[] = [
  { label: 'Trị kén ăn', value: 'appetite', image_url: '/img/products/chip-appetite.svg', bg: '#FCF0DD', query: 'health_need=appetite' },
  { label: 'Bụng nhạy cảm', value: 'sensitive', image_url: '/img/products/chip-sensitive.svg', bg: '#DDFCEB', query: 'health_need=sensitive' },
  { label: 'Pate, Súp thưởng', value: 'wet_treat', image_url: '/img/products/chip-wet.svg', bg: '#F2DDFC', query: 'type=wet,treat' },
  { label: 'Ngừa sỏi thận', value: 'kidney', image_url: '/img/products/chip-kidney.svg', bg: '#E7E9FF', query: 'health_need=kidney' },
  { label: 'Mèo thừa cân', value: 'weight', image_url: '/img/products/chip-weight.svg', bg: '#FFE7E7', query: 'health_need=weight' },
  { label: 'Hạt khô giòn rụm', value: 'dry', image_url: '/img/products/chip-dry.svg', bg: '#FFEFE7', query: 'type=dry' },
];

describe('FilterChips', () => {
  it('hiển thị 6 chip từ items (dữ liệu) với hình ảnh và label', () => {
    const { getByText, getAllByAltText, container } = render(FilterChips, { props: { items } });
    expect(getByText('Hôm nay Boss nhà bạn cần gì?')).toBeInTheDocument();
    expect(container.querySelector('.lc-chips-bg')).toBeNull();
    expect(container.querySelector('.lc-chips-wrap > .lc-chips-grid')).toBeInTheDocument();
    expect(getByText('Trị kén ăn')).toBeInTheDocument();
    expect(getByText('Bụng nhạy cảm')).toBeInTheDocument();
    expect(getByText('Pate, Súp thưởng')).toBeInTheDocument();
    expect(getByText('Ngừa sỏi thận')).toBeInTheDocument();
    expect(getByText('Mèo thừa cân')).toBeInTheDocument();
    expect(getByText('Hạt khô giòn rụm')).toBeInTheDocument();
    expect(getAllByAltText('Trị kén ăn')).toHaveLength(1);
    expect(getAllByAltText('Ngừa sỏi thận')).toHaveLength(1);
  });

  it('không có items → không render (không fallback hardcode)', () => {
    const { container } = render(FilterChips);
    expect(container.querySelector('.lc-chips-wrap')).toBeNull();
    const empty = render(FilterChips, { props: { items: [] } });
    expect(empty.container.querySelector('.lc-chips-wrap')).toBeNull();
  });

  it('mỗi chip có màu nền riêng từ dữ liệu items', () => {
    const { container } = render(FilterChips, { props: { items } });
    const buttons = Array.from(container.querySelectorAll('.lc-chip-tile'));
    const colors = buttons.map((btn) => (btn as HTMLElement).style.getPropertyValue('--chip-bg').trim().toUpperCase());
    expect(colors).toEqual(['#FCF0DD', '#DDFCEB', '#F2DDFC', '#E7E9FF', '#FFE7E7', '#FFEFE7']);
  });

  it('chip không khai bg/color dùng màu nền mặc định chung', () => {
    const { container } = render(FilterChips, {
      props: { items: [{ label: 'Ngừa sỏi thận', value: 'kidney' }] },
    });
    const button = container.querySelector('.lc-chip-tile') as HTMLElement;
    expect(button.style.getPropertyValue('--chip-bg').trim().toUpperCase()).toBe('#FCF0DD');
  });

  it('chọn chip thì gọi onSelect', async () => {
    const selected = vi.fn();
    const { getByText } = render(FilterChips, {
      props: { items, onSelect: selected },
    });

    await fireEvent.click(getByText('Hạt khô giòn rụm'));
    expect(selected).toHaveBeenCalledWith('dry');
  });

  it('chip active có lớp styling khác', async () => {
    const selected = vi.fn();
    const { getByText, container } = render(FilterChips, {
      props: { items, onSelect: selected },
    });

    await fireEvent.click(getByText('Hạt khô giòn rụm'));
    const chip = container.querySelector('.lc-chip-tile-active');
    expect(chip).toBeInTheDocument();
  });
});
