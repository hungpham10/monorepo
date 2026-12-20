import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import FilterCheckbox from '../FilterCheckbox.svelte';
import type { FilterOption } from '../../../lib/mocks/filters';

const options: FilterOption[] = [
  { label: 'Hỗ trợ thận', value: 'kidney' },
  { label: 'Hỗ trợ tiết niệu', value: 'urinary' },
  { label: 'Hạn chế búi lông', value: 'hairball' },
];

describe('FilterCheckbox', () => {
  it('hiển thị danh sách checkbox', () => {
    const { getByText, getAllByRole } = render(FilterCheckbox, {
      props: { category: 'Nhu cầu sức khỏe', options },
    });
    expect(getByText('Nhu cầu sức khỏe')).toBeInTheDocument();
    expect(getAllByRole('checkbox')).toHaveLength(3);
  });

  it('toggle checkbox thì gọi onSelect', async () => {
    const onToggle = vi.fn();
    const { getByRole } = render(FilterCheckbox, {
      props: { category: 'Test', options, onToggle },
    });

    await fireEvent.click(getByRole('checkbox', { name: 'Hỗ trợ thận' }));
    expect(onToggle).toHaveBeenCalledWith('kidney');
  });
});
