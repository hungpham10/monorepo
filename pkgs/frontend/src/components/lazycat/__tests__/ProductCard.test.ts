import { describe, it, expect, beforeEach } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import ProductCard from '../ProductCard.svelte';
import { compareStore } from '../../../stores/compareStore';

const product = {
  id: 'p1',
  name: 'Royal Canin Hair & Skin',
  price: '~ 230.000đ/1kg',
  brand: 'Royal Canin',
  protein_pct: 71.4,
  carb_pct: 1.4,
  image_url: '/images/prod_001.svg',
  product_type: 'dry',
  life_stage: 'adult',
  health_needs: ['skin'],
  description: 'test',
};

describe('ProductCard', () => {
  beforeEach(() => {
    compareStore.clear();
  });

  it('hiển thị đúng thương hiệu, tên, giá, ảnh, DMB/CARB', () => {
    const { getByText, getByAltText } = render(ProductCard, { props: { product } });

    expect(getByText('Royal Canin')).toBeInTheDocument();
    expect(getByText('Royal Canin Hair & Skin')).toBeInTheDocument();
    expect(getByText('~ 230.000đ/1kg')).toBeInTheDocument();
    expect(getByAltText('Royal Canin Hair & Skin')).toBeInTheDocument();
    expect(getByText('🥩 ĐẠM (DMB) 71.4%')).toBeInTheDocument();
    expect(getByText('🌾 CARB (DMB) 1.4%')).toBeInTheDocument();
    expect(getByText('So sánh')).toBeInTheDocument();
  });

  it('trạng thái "Đã chọn" persistent theo store, click để bỏ', async () => {
    compareStore.add('p1');
    const { getByText, getByRole } = render(ProductCard, { props: { product } });

    expect(getByText('Đã chọn')).toBeInTheDocument();
    await fireEvent.click(getByRole('button', { name: 'Đã chọn' }));
    expect(getByText('So sánh')).toBeInTheDocument();
    expect(compareStore.has('p1')).toBe(false);
  });
});