import { test, expect } from '@playwright/test';

test('trang search hiển thị SearchBox', async ({ page }) => {
  await page.setViewportSize({ width: 393, height: 844 });
  await page.goto('/search');
  await expect(page.getByPlaceholder('Nhập tên hạt, pate...')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Tìm Kiếm' })).toBeVisible();
});

test('trang feedback hiển thị form', async ({ page }) => {
  await page.setViewportSize({ width: 393, height: 844 });
  await page.goto('/feedback');
  await expect(page.getByPlaceholder('Nhập góp ý, tên sản phẩm...')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Gửi Ngay' })).toBeVisible();
});