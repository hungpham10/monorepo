import { test, expect } from '@playwright/test';

test.describe('Kết quả tìm kiếm', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/search');
  });

  test('chưa tìm kiếm thì chưa render ProductGrid', async ({ page }) => {
    await expect(page.locator('.lc-product-grid')).toHaveCount(0);
  });

  test('tìm kiếm hiện danh sách sản phẩm dạng card', async ({ page }) => {
    await page.getByPlaceholder('Nhập tên hạt, pate...').fill('Royal');
    await page.getByRole('button', { name: 'Tìm Kiếm' }).click();

    const grid = page.locator('.lc-product-grid');
    await expect(grid).toBeVisible();
    expect(await page.locator('.lc-product-card').count()).toBeGreaterThan(0);
  });

  test('không có kết quả thì hiện thông báo', async ({ page }) => {
    await page.getByPlaceholder('Nhập tên hạt, pate...').fill('zzzz-khong-ton-tai');
    await page.getByRole('button', { name: 'Tìm Kiếm' }).click();

    await expect(page.locator('.lc-product-grid').getByText('Chưa có sản phẩm nào phù hợp.')).toBeVisible();
  });

  test('nút So sánh đổi trạng thái sau khi bấm', async ({ page }) => {
    await page.getByPlaceholder('Nhập tên hạt, pate...').fill('Royal');
    await page.getByRole('button', { name: 'Tìm Kiếm' }).click();

    const firstCompare = page.locator('.lc-compare-btn').first();
    await expect(firstCompare).toHaveText('So sánh');
    await firstCompare.click();
    await expect(firstCompare).toContainText('Đã thêm');
  });

  test('card sản phẩm mở trang chi tiết', async ({ page }) => {
    await page.getByPlaceholder('Nhập tên hạt, pate...').fill('Royal');
    await page.getByRole('button', { name: 'Tìm Kiếm' }).click();

    await page.locator('.lc-product-card').first().click();
    await expect(page).toHaveURL(/\/product\//);
  });

  test('trang so sánh render được', async ({ page }) => {
    await page.goto('/compare');
    await expect(page.getByRole('heading', { name: 'So sánh sản phẩm' })).toBeVisible();
  });
});
