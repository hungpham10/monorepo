import { describe, it, expect, beforeEach } from 'vitest';
import { render } from '@testing-library/svelte';
import CompareBadge from '../CompareBadge.svelte';
import { compareStore } from '../../stores/compareStore';

describe('CompareBadge', () => {
  beforeEach(() => {
    compareStore.clear();
  });

  it('không hiển thị khi không có sản phẩm', () => {
    const { container } = render(CompareBadge);
    expect(container.querySelector('.lc-compare-badge')).toBeNull();
  });

  it('hiển thị số lượng sản phẩm', () => {
    compareStore.add('p1');
    compareStore.add('p2');
    const { getByText } = render(CompareBadge);
    expect(getByText('2')).toBeInTheDocument();
  });
});
