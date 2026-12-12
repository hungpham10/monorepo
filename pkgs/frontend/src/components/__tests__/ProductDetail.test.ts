import { describe, it, expect } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import ProductDetail from '../ProductDetail.svelte';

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
