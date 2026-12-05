import { test, expect } from '@playwright/test';

test.describe('Bộ lọc — trang /search', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/search');
  });

  test('sidebar ẩn trước khi bấm Lọc', async ({ page }) => {
    await expect(page.locator('.lc-filter-panel')).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Lọc', exact: true })).toBeVisible();
  });

  test('bấm Lọc mở drawer 340px, cao full màn hình', async ({ page }) => {
    await page.getByRole('button', { name: 'Lọc', exact: true }).click();

    const panel = page.locator('.lc-filter-panel');
    await expect(panel).toBeVisible();
    await expect(page.locator('.lc-filter-overlay')).toBeVisible();

    const box = await panel.boundingBox();
    expect(box?.width).toBe(340);
    // cao full viewport (iPhone SE project: 393×844)
    expect(Math.round(box?.height ?? 0)).toBe(page.viewportSize()!.height);

    const pos = await panel.evaluate((el) => getComputedStyle(el).position);
    expect(pos).toBe('fixed');
  });

  test('5 nhóm filter do API trả về', async ({ page }) => {
    await page.getByRole('button', { name: 'Lọc', exact: true }).click();
    const body = page.locator('.lc-filter-body');

    await expect(body.locator('.lc-filter-section')).toHaveCount(5);
    for (const title of [
      'Loại thức ăn',
      'Độ tuổi',
      'Nhu cầu sức khỏe',
      'Khoảng giá',
      'Thương hiệu',
    ]) {
      await expect(body.getByText(title, { exact: true })).toBeVisible();
    }
  });

  test('checkbox nhóm Loại thức ăn có 3 lựa chọn, không viền', async ({ page }) => {
    await page.getByRole('button', { name: 'Lọc', exact: true }).click();
    const section = page.locator('.lc-filter-section').first();

    await expect(section.getByRole('checkbox')).toHaveCount(3);
    const style = await section.locator('.lc-filter-option').first().evaluate((el) => {
      const cs = getComputedStyle(el);
      return { border: cs.borderTopWidth, padding: cs.paddingTop, gap: cs.gap };
    });
    expect(style.border).toBe('0px');
    expect(style.padding).toBe('0px');
    expect(style.gap).toBe('8px');
  });

  test('thương hiệu là lưới 4 cột, ô 64×64, gap 12px, đủ 18 brand', async ({ page }) => {
    await page.getByRole('button', { name: 'Lọc', exact: true }).click();
    await page.locator('.lc-filter-body').evaluate((el) => (el.scrollTop = el.scrollHeight));

    const grid = page.locator('.lc-brand-grid');
    await expect(grid).toBeVisible();
    await expect(page.locator('.lc-brand-tile')).toHaveCount(18);

    const style = await grid.evaluate((el) => {
      const cs = getComputedStyle(el);
      return { cols: cs.gridTemplateColumns.split(' ').length, gap: cs.gap };
    });
    expect(style.cols).toBe(4);
    expect(style.gap).toBe('12px');

    const tile = await page.locator('.lc-brand-tile').first().boundingBox();
    expect(tile?.width).toBe(64);
    expect(tile?.height).toBe(64);
  });

  test('chọn thương hiệu → tile active + chip trên ô tìm kiếm, bỏ được', async ({ page }) => {
    await page.getByRole('button', { name: 'Lọc', exact: true }).click();
    await page.locator('.lc-filter-body').evaluate((el) => (el.scrollTop = el.scrollHeight));

    const tile = page.locator('.lc-brand-tile').first();
    await tile.click();
    await expect(tile).toHaveAttribute('aria-pressed', 'true');

    await page.getByRole('button', { name: 'Đóng' }).click();
    await expect(page.locator('.lc-filter-panel')).toHaveCount(0);

    const chip = page.locator('.lc-chip-active').first();
    await expect(chip).toContainText('Royal Canin');

    await chip.getByRole('button', { name: 'Bỏ lọc' }).click();
    await expect(page.locator('.lc-chip-active')).toHaveCount(0);
  });

  test('nút X và overlay đều đóng drawer', async ({ page }) => {
    const open = page.getByRole('button', { name: 'Lọc', exact: true });

    await open.click();
    await page.getByRole('button', { name: 'Đóng' }).click();
    await expect(page.locator('.lc-filter-panel')).toHaveCount(0);

    await open.click();
    // bấm góc phải màn hình (ngoài drawer 340px)
    await page.mouse.click(390, 400);
    await expect(page.locator('.lc-filter-panel')).toHaveCount(0);
  });
});

test.describe('Bộ lọc — trang chủ', () => {
  test('trang chủ không có nút Lọc và không có drawer', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByRole('button', { name: 'Lọc', exact: true })).toHaveCount(0);
    await expect(page.locator('.lc-filter-panel')).toHaveCount(0);
    await expect(page.locator('.lc-chips-grid button')).toHaveCount(6);
  });
});
