import { test, expect } from '@playwright/test';

test('trang chủ hiển thị header và footer', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('header')).toBeVisible();
  await expect(page.locator('footer')).toBeVisible();
  await expect(page.getByText('Lazy Cat Petverse')).toBeVisible();
});

test('trang chủ responsive 393px không overflow', async ({ page }) => {
  await page.setViewportSize({ width: 393, height: 844 });
  await page.goto('/');
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1);
  expect(overflow).toBeTruthy();
});