import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/svelte';
import ProductCard from '../ProductCard.svelte';

describe('ProductCard', () => {
  it('hiển thị đúng tên, giá, DMB/CARB', () => {
    const product = {
      id: 'p1',
      name: 'Royal Canin Hair & Skin',
      price: '~ 230.000đ/1kg',
      protein_pct: 71.4,
      carb_pct: 1.4,
      image_url: '/img.jpg',
      product_type: 'dry',
      life_stage: 'adult',
      health_needs: ['skin'],
      description: 'test',
    };
    const { getByText } = render(ProductCard, { props: { product } });

    expect(getByText('Royal Canin Hair & Skin')).toBeInTheDocument();
    expect(getByText('~ 230.000đ/1kg')).toBeInTheDocument();
    expect(getByText('🥩 ĐẠM (DMB) 71.4%')).toBeInTheDocument();
    expect(getByText('🌾 CARB (DMB) 1.4%')).toBeInTheDocument();
  });
});