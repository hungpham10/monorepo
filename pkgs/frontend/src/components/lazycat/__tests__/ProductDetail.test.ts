import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent, screen } from '@testing-library/svelte';
import ProductDetail from '../ProductDetail.svelte';

// Fixture/mock cho unit test; app mặc định live/API.
vi.stubEnv('PUBLIC_USE_MOCK', 'true');

describe('ProductDetail (CSR)', () => {
  it('hiển thị breadcrumb, tên, giá và chip loại sau khi tải', async () => {
    const { findByText, findByRole } = render(ProductDetail, { props: { id: 'prod_001' } });

    expect(
      await findByRole('heading', { level: 1, name: 'Royal Canin Hair & Skin' }),
    ).toBeInTheDocument();
    expect(await findByText('Trang Chủ')).toBeInTheDocument();
    expect(await findByText('Hạt khô')).toBeInTheDocument();
    expect(await findByText('Mèo trưởng thành')).toBeInTheDocument();
  });

  it('chuyển tab Thành Phần / Thông tin sản phẩm', async () => {
    const { findByRole, findByText, getByRole } = render(ProductDetail, {
      props: { id: 'prod_001' },
    });
    await findByRole('heading', { level: 1, name: 'Royal Canin Hair & Skin' });

    await fireEvent.click(getByRole('tab', { name: /Thành Phần/ }));
    expect(await findByText('Chưa có thông tin thành phần.')).toBeInTheDocument();

    await fireEvent.click(getByRole('tab', { name: /Thông tin sản phẩm/ }));
    expect(
      await findByText(/Thức ăn hạt hỗ trợ da và lông/),
    ).toBeInTheDocument();
  });

  it('detail không có nút/thanh so sánh (Figma)', async () => {
    const { findByRole, queryByRole, queryByText } = render(ProductDetail, {
      props: { id: 'prod_001' },
    });
    await findByRole('heading', { level: 1, name: 'Royal Canin Hair & Skin' });

    expect(queryByRole('button', { name: 'So sánh' })).toBeNull();
    expect(queryByText('So Sánh Ngay')).toBeNull();
  });

  it('id không tồn tại → trạng thái không tìm thấy', async () => {
    const { findByText } = render(ProductDetail, { props: { id: 'khong-ton-tai' } });
    expect(await findByText('Không tìm thấy sản phẩm')).toBeInTheDocument();
  });
});

describe('ProductDetail (SSR initialProduct)', () => {
  const product = {
    id: 'prod_003',
    name: 'Whiskas Adult Tuna',
    image_url: '/images/prod_003.svg',
    price: '150.000đ',
    brand: 'Whiskas',
    species: 'cat',
    product_type: 'dry',
    life_stage: 'adult',
    health_needs: ['urinary'],
    description: 'Hạt cá ngừ, hỗ trợ sức khỏe đường tiết niệu.',
    nutrition: {
      protein: 30, fat: 12, fiber: 3, moisture: 10, calcium: 1.2, phosphorus: 1, carb: 38,
    },
    protein_pct: 33.3,
    carb_pct: 42.2,
    highlights: ['Hỗ trợ tiết niệu'],
    warnings: ['Nên cho uống đủ nước mỗi ngày để giảm nguy cơ đọng sỏi.'],
    similar_products: [
      {
        id: 'prod_020',
        name: 'Kitten Whiskas Junior Milk',
        image_url: '/images/prod_020.svg',
        price: '28.000đ',
        brand: 'Whiskas',
        species: 'cat',
        product_type: 'wet',
        life_stage: 'kitten',
        health_needs: ['immunity', 'appetite'],
        description: 'Pate sữa cho mèo con.',
        nutrition: { protein: 10, fat: 6, fiber: 0.8, moisture: 82, calcium: 0.9, phosphorus: 0.9 },
      },
    ],
  };

  it('render nội dung SSR khi có initialProduct (không chờ fetch)', () => {
    const { getByText, queryByText } = render(ProductDetail, {
      props: { id: 'prod_003', initialProduct: product as any },
    });
    expect(getByText('Trang Chủ')).toBeInTheDocument();
    // Tên xuất hiện ở breadcrumb và h1 → dùng getAllByText.
    expect(screen.getAllByText('Whiskas Adult Tuna').length).toBeGreaterThanOrEqual(2);
    expect(getByText('150.000đ')).toBeInTheDocument();
    // Figma 3957:12247: brand/tên/giá + chip, không có dòng DMB ở đầu trang.
    expect(queryByText(/ĐẠM \(DMB\)/)).toBeNull();
    expect(getByText('Hạt khô')).toBeInTheDocument();
    expect(getByText('Mèo trưởng thành')).toBeInTheDocument();
    expect(getByText('⭐️ Nổi bật')).toBeInTheDocument();
    expect(getByText('Thành Phần')).toBeInTheDocument();
    expect(getByText('Thông tin sản phẩm')).toBeInTheDocument();
    // Không còn trạng thái "Đang tải..." khi đã có dữ liệu server.
    expect(queryByText('Đang tải...')).toBeNull();
  });

  it('render "Sản phẩm khác từ" từ similar_products', () => {
    const { getByText } = render(ProductDetail, {
      props: { id: 'prod_003', initialProduct: product as any },
    });
    expect(getByText('Sản phẩm khác từ Whiskas')).toBeInTheDocument();
    expect(getByText('Kitten Whiskas Junior Milk')).toBeInTheDocument();
    expect(getByText('Xem thêm')).toBeInTheDocument();
  });
});
