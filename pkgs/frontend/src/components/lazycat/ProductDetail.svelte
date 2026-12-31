<script lang="ts">
  import { createApiClient, fetchProduct, fetchProducts, type ApiClient } from '../../lib/api';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';
  import { dmb } from '../../lib/demoSnapshot';
  import { chipTone, labelFor } from '../../lib/filterLogic';
  import { filterCatalog, loadFilters } from '../../stores/filterCatalogStore';
  import type { Product } from '../../lib/mocks/products';

  /** Id sản phẩm từ route `/product/[id]` (CSR: island tự fetch detail). */
  export let id = '';
  /** Base API theo tenant; rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  /** Dữ liệu server-rendered (mock mode). Live mode → island tự fetch. */
  export let initialProduct: Product | null = null;
  const client: ApiClient | undefined = apiBase ? createApiClient(apiBase) : undefined;

  type Tab = 'noi-bat' | 'thanh-phan' | 'thong-tin';
  let tab: Tab = 'noi-bat';

  let product: Product | null = initialProduct;
  let related: Product[] = relatedFor(initialProduct);
  // Live mode: đã có dữ liệu server thì vẫn refresh khi JS khởi động.
  // Mock + có initial: không fetch lại để giữ nội dung SSR / tránh 2 lần load.
  let loading = !initialProduct;
  let failed = false;

  const browser = typeof window !== 'undefined';
  // Nhãn + tone chip lấy từ catalog backend (`/filters`), không hardcode FE.
  if (browser) loadFilters(false, client);

  /**
   * "Sản phẩm khác từ <brand>": live API trả `similar_products`; snapshot
   * (mock) không có trường đó, nên fallback cùng nguồn với API — các sản phẩm
   * cùng brand khác sản phẩm đang xem, giới hạn 3.
   */
  function relatedFor(p: Product | null): Product[] {
    if (!p) return [];
    const similar = p.similar_products?.slice(0, 3);
    if (similar?.length) return similar;
    return [];
  }


  async function loadRelated() {
    if (!browser || !product?.brand) return;
    try {
      const res = await fetchProducts({ brand: product.brand, limit: 8 }, client);
      related = (res.items || []).filter((p: Product) => p.id !== product!.id).slice(0, 3);
    } catch {
      related = [];
    }
  }

  async function load() {
    if (!browser || !id) return;
    loading = true;
    try {
      const found = await fetchProduct(id, client);
      product = found ?? null;
      failed = !product;
      await loadRelated();
    } catch {
      product = null;
      failed = true;
    } finally {
      loading = false;
    }
  }

  // SSR luôn truyền initialProduct; vẫn cần nạp "Sản phẩm khác" khi API
  // không kèm similar_products (backend hiện không trả trường này).
  if (browser) {
    if (!initialProduct) load();
    else if (related.length === 0) loadRelated();
  }

  function fmt(v: number | undefined): string {
    return v == null ? '—' : `${v}%`;
  }

  $: nutritionRows = product?.nutrition
    ? [
        ['Đạm (Protein)', product.nutrition.protein],
        ['Béo (Fat)', product.nutrition.fat],
        ['Xơ (Fiber)', product.nutrition.fiber],
        ['Ẩm (Moisture)', product.nutrition.moisture],
        ['Canxi (Calcium)', product.nutrition.calcium],
        ['Phốt pho (Phosphorus)', product.nutrition.phosphorus],
        ...(product.nutrition.carb != null ? [['Carb', product.nutrition.carb]] : []),
      ]
    : [];

  $: dmbProtein =
    product?.nutrition && product.protein_pct != null
      ? product.protein_pct
      : product?.nutrition
        ? dmb(product.nutrition.protein, product.nutrition.moisture)
        : undefined;
  $: dmbCarb =
    product?.nutrition && product.nutrition.carb != null
      ? dmb(product.nutrition.carb, product.nutrition.moisture)
      : product?.carb_pct;
</script>

<div class="lc-detail">
  {#if loading}
    <p class="lc-detail-note">Đang tải...</p>
  {:else if failed || !product}
    <h1 class="lc-detail-title">Không tìm thấy sản phẩm</h1>
    <p class="lc-detail-note">Sản phẩm không tồn tại hoặc đã bị gỡ.</p>
    <a class="lc-detail-btn" href="/">Quay lại trang chủ</a>
  {:else}
    <!-- Breadcrumb: Figma 3957:12212 — Lato 400 14/21, chevron 20×20 -->
    <nav class="lc-breadcrumb" aria-label="Breadcrumb">
      <a href="/">Trang Chủ</a>
      <svg class="lc-breadcrumb-chevron" width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <path d="M7.5 5l5 5-5 5" stroke="#94A3B8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      {#if product.brand}
        <a href={`/search?brand=${encodeURIComponent(product.brand)}`}>{product.brand}</a>
        <svg class="lc-breadcrumb-chevron" width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
          <path d="M7.5 5l5 5-5 5" stroke="#94A3B8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      {/if}
      <span class="lc-breadcrumb-current">{product.name}</span>
    </nav>

    {#if product.image_url}
      <CdnImage src={imageUrl(product.image_url)} alt={product.name} class="lc-detail-img" />
    {/if}

    <!-- Brand and name: Figma 3949:11865 — brand 12/18, tên 16/24 600, giá 14/21, chip -->
    <div class="lc-detail-head">
      {#if product.brand}<p class="lc-detail-brand">{product.brand}</p>{/if}
      <h1 class="lc-detail-title">{product.name}</h1>
      <p class="lc-detail-price">{product.price}</p>
      {#if product.product_type || product.life_stage}
        <div class="lc-detail-chips">
          {#if product.product_type}
            <span
              class="lc-detail-tag"
              style={`--tag-bg: ${chipTone(product.product_type, $filterCatalog.categories).bg}; --tag-fg: ${chipTone(product.product_type, $filterCatalog.categories).fg}`}
            >
              {labelFor(product.product_type, $filterCatalog.categories)}
            </span>
          {/if}
          {#if product.life_stage}
            <span
              class="lc-detail-tag"
              style={`--tag-bg: ${chipTone(product.life_stage, $filterCatalog.categories).bg}; --tag-fg: ${chipTone(product.life_stage, $filterCatalog.categories).fg}`}
            >
              {labelFor(product.life_stage, $filterCatalog.categories)}
            </span>
          {/if}
        </div>
      {/if}
    </div>

    <!-- Tabs: Figma 3949:12041 — cao 42px, Lato 16/24, active cam 600 + gạch 2px #FBAB45 -->
    <div class="lc-tabs" role="tablist" aria-label="Thông tin sản phẩm">
      <button
        class="lc-tab"
        class:lc-tab-active={tab === 'noi-bat'}
        role="tab"
        aria-selected={tab === 'noi-bat'}
        on:click={() => (tab = 'noi-bat')}
      >
        ⭐️ Nổi bật
      </button>
      <button
        class="lc-tab"
        class:lc-tab-active={tab === 'thanh-phan'}
        role="tab"
        aria-selected={tab === 'thanh-phan'}
        on:click={() => (tab = 'thanh-phan')}
      >
        Thành Phần
      </button>
      <button
        class="lc-tab"
        class:lc-tab-active={tab === 'thong-tin'}
        role="tab"
        aria-selected={tab === 'thong-tin'}
        on:click={() => (tab = 'thong-tin')}
      >
        Thông tin sản phẩm
      </button>
    </div>

    {#if tab === 'noi-bat'}
      <div class="lc-tab-panel">
        {#each product.highlights ?? [] as h}
          <div class="lc-callout lc-callout-good">
            <svg class="lc-callout-icon" width="24" height="24" viewBox="0 0 24 24" fill="none" aria-hidden="true">
              <path d="M4.5 12.5l5 4.5 10-10.5" stroke="#00A52F" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <p>{h}</p>
          </div>
        {/each}
        {#each product.warnings ?? [] as w}
          <div class="lc-callout lc-callout-warn">
            <svg class="lc-callout-icon" width="24" height="24" viewBox="0 0 24 24" fill="none" aria-hidden="true">
              <path d="M6.5 6.5l11 11M17.5 6.5l-11 11" stroke="#E31134" stroke-width="2" stroke-linecap="round" />
            </svg>
            <p>{w}</p>
          </div>
        {/each}
        {#if !(product.highlights?.length) && !(product.warnings?.length)}
          <p class="lc-detail-note">Chưa có điểm nổi bật cho sản phẩm này.</p>
        {/if}
      </div>
    {:else if tab === 'thanh-phan'}
      <div class="lc-tab-panel">
        <p class="lc-detail-text">{product.ingredients || 'Chưa có thông tin thành phần.'}</p>
      </div>
    {:else}
      <div class="lc-tab-panel">
        <p class="lc-detail-text">{product.description}</p>
        {#if nutritionRows.length > 0}
          <table class="lc-nutrition">
            <tbody>
              {#each nutritionRows as [label, value]}
                <tr><td>{label}</td><td>{fmt(value)}</td></tr>
              {/each}
              {#if dmbProtein != null}
                <tr><td>Đạm DMB</td><td>{fmt(dmbProtein)}</td></tr>
              {/if}
              {#if dmbCarb != null}
                <tr><td>Carb DMB</td><td>{fmt(dmbCarb)}</td></tr>
              {/if}
            </tbody>
          </table>
        {/if}
      </div>
    {/if}

    {#if related.length > 0}
      <section class="lc-related">
        <div class="lc-related-head">
          <h2 class="lc-related-title">Sản phẩm khác từ {product.brand}</h2>
          <a class="lc-related-more" href={`/search?brand=${encodeURIComponent(product.brand ?? '')}`}>
            Xem thêm
          </a>
        </div>
        <div class="lc-related-grid">
          {#each related as p}
            <a class="lc-related-card" href={`/product/${p.id}`}>
              {#if p.image_url}
                <CdnImage src={imageUrl(p.image_url)} alt={p.name} class="lc-related-img" />
              {/if}
              <p class="lc-related-brand">{p.brand}</p>
              <p class="lc-related-name">{p.name}</p>
            </a>
          {/each}
        </div>
      </section>
    {/if}
  {/if}
</div>

<style>
  .lc-detail {
    @apply w-full flex flex-col gap-4;
  }
  .lc-breadcrumb {
    @apply flex items-center gap-1 text-sm overflow-x-auto whitespace-nowrap;
    color: var(--lc-muted, #94a3b8);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
  }
  .lc-breadcrumb-chevron {
    flex-shrink: 0;
  }
  .lc-breadcrumb-current {
    color: var(--lc-ink, #2a4659);
  }
  .lc-detail-brand {
    @apply text-xs;
    color: var(--lc-muted, #94a3b8);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
  }
  .lc-detail-title {
    @apply text-base font-semibold;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-size: 16px;
    line-height: 24px;
  }
  .lc-detail-price {
    @apply text-sm;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-size: 14px;
    line-height: 21px;
  }
  /* Figma: chip 24px cao, padding 3/12, Lato 400 12/18, màu theo value */
  .lc-detail-chips {
    @apply flex flex-wrap justify-center gap-2 mt-2;
  }
  .lc-detail-tag {
    @apply h-[24px] inline-flex items-center rounded-full;
    padding: 3px 12px;
    background: var(--tag-bg, #f3f4f6);
    color: var(--tag-fg, #2a4659);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
  }
  /* Figma 3949:12041: tab cao 42px, cách nhau 32px, viền đáy #EEEEEE.
     Tab dài hơn khung 345px nên hàng tab cuộn ngang (Figma cắt ở mép phải). */
  .lc-tabs {
    @apply flex items-stretch;
    gap: 32px;
    border-bottom: 1px solid #eeeeee;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .lc-tabs::-webkit-scrollbar {
    display: none;
  }
  .lc-tab {
    @apply flex items-center flex-none;
    height: 42px;
    border: 0;
    background: transparent;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 16px;
    line-height: 24px;
    white-space: nowrap;
  }
  .lc-tab-active {
    color: #e0830d;
    font-weight: 600;
    box-shadow: inset 0 -2px 0 #fbab45;
  }
  .lc-tab-panel {
    @apply flex flex-col gap-2;
  }
  /* Figma 3949:12087: callout 345×48/66, padding 12/16, cách nhau 8px, icon 24 */
  .lc-callout {
    @apply flex items-start gap-2 rounded-md;
    padding: 12px 16px;
  }
  .lc-callout p {
    flex: 1;
    margin: 0;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
    color: var(--lc-ink, #2a4659);
  }
  .lc-callout-icon {
    flex-shrink: 0;
  }
  .lc-callout-good {
    background: #e1fbee;
  }
  .lc-callout-warn {
    background: #fcf3ec;
  }
  .lc-detail-text {
    @apply text-sm leading-relaxed;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-size: 14px;
    line-height: 21px;
  }
  .lc-nutrition {
    @apply w-full text-sm mt-2;
    font-family: var(--font-lato);
  }
  .lc-nutrition td {
    @apply py-1 pr-4 border-b border-gray-100;
    color: var(--lc-ink, #2a4659);
  }
  .lc-detail-note {
    @apply text-sm text-gray-500 py-6 text-center;
    font-family: var(--font-lato);
  }
  .lc-detail-btn {
    @apply inline-flex items-center justify-center h-[40px] rounded-md px-4;
    background: var(--lc-cta, #fbab45);
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 500;
  }
  /* Figma: tiêu đề 20/26 và lưới card cách nhau 16px; "Xem thêm" cách 10px */
  .lc-related-head {
    @apply flex items-center justify-between gap-[10px] mb-4;
  }
  .lc-related-title {
    @apply flex-1 min-w-0;
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 20px;
    line-height: 26px;
    color: var(--lc-ink, #2a4659);
  }
  .lc-related-more {
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
    color: #e0830d;
    flex-shrink: 0;
  }
  .lc-related-grid {
    @apply flex gap-2 overflow-x-auto pb-1;
  }
  /* Figma 3964:12503: card 144×226, padding 12/8, viền #ECF2F4 */
  .lc-related-card {
    @apply flex flex-col gap-2 bg-white rounded-md;
    width: 144px;
    height: 226px;
    flex: 0 0 144px;
    padding: 12px 8px;
    border: 1px solid #ecf2f4;
  }
  .lc-related-brand {
    color: var(--lc-muted, #94a3b8);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
    text-transform: uppercase;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Figma: tên sản phẩm Lato 600 16px / lh 24px */
  .lc-related-name {
    @apply line-clamp-2;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
  }
</style>
