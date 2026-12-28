<script lang="ts">
  import { createApiClient, fetchProduct, fetchProducts, type ApiClient } from '../../lib/api';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';
  import { dmb } from '../../lib/demoSnapshot';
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

  const TYPE_LABELS: Record<string, string> = {
    dry: 'Hạt khô',
    wet: 'Thức ăn ướt',
    treat: 'Bánh thưởng',
  };
  const STAGE_LABELS: Record<string, string> = {
    kitten: 'Mèo con',
    adult: 'Mèo trưởng thành',
    senior: 'Mèo lớn tuổi',
    all: 'Mọi lứa tuổi',
  };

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
    <!-- Breadcrumb -->
    <nav class="lc-breadcrumb" aria-label="Breadcrumb">
      <a href="/">Trang Chủ</a>
      <span aria-hidden="true">›</span>
      {#if product.brand}
        <a href={`/search?brand=${encodeURIComponent(product.brand)}`}>{product.brand}</a>
        <span aria-hidden="true">›</span>
      {/if}
      <span class="lc-breadcrumb-current">{product.name}</span>
    </nav>

    {#if product.image_url}
      <CdnImage src={imageUrl(product.image_url)} alt={product.name} class="lc-detail-img" />
    {/if}

    <div class="lc-detail-head">
      {#if product.brand}<p class="lc-detail-brand">{product.brand}</p>{/if}
      <h1 class="lc-detail-title">{product.name}</h1>
      <p class="lc-detail-price">{product.price}</p>
      <div class="lc-detail-chips">
        <span class="lc-chip lc-chip-type">{TYPE_LABELS[product.product_type] ?? product.product_type}</span>
        <span class="lc-chip lc-chip-stage">{STAGE_LABELS[product.life_stage] ?? product.life_stage}</span>
      </div>
      <div class="lc-detail-meta">
        {#if dmbProtein != null}<span>🥩 ĐẠM (DMB) {dmbProtein}%</span>{/if}
        {#if dmbCarb != null}<span>🌾 CARB (DMB) {dmbCarb}%</span>{/if}
      </div>
    </div>

    <!-- Tabs -->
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
          <p class="lc-callout lc-callout-good">{h}</p>
        {/each}
        {#each product.warnings ?? [] as w}
          <p class="lc-callout lc-callout-warn">{w}</p>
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
              <p class="lc-related-price">{p.price}</p>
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
  .lc-breadcrumb-current {
    color: var(--lc-ink, #2a4659);
  }
  .lc-detail-img {
    @apply w-full rounded-md object-cover;
    aspect-ratio: 1 / 1;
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
    margin-top: 2px;
  }
  .lc-detail-price {
    @apply text-sm mt-1;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-size: 14px;
    line-height: 21px;
  }
  .lc-detail-chips {
    @apply flex flex-wrap gap-2 mt-2;
  }
  .lc-chip {
    @apply h-[24px] inline-flex items-center px-2 rounded-full text-xs;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
    color: var(--lc-ink, #2a4659);
  }
  .lc-chip-type {
    background: #e8f0fe;
  }
  .lc-chip-stage {
    background: #edf3ee;
  }
  .lc-detail-meta {
    @apply flex gap-3 mt-1 text-sm text-gray-600;
    font-family: var(--font-lato);
    font-size: 14px;
    line-height: 21px;
  }
  .lc-tabs {
    @apply flex gap-6 border-b border-gray-200;
  }
  .lc-tab {
    @apply pb-2 text-sm;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 16px;
    line-height: 24px;
    color: var(--lc-muted, #94a3b8);
  }
  .lc-tab-active {
    color: #e0830d;
    border-bottom: 2px solid #e0830d;
  }
  .lc-tab-panel {
    @apply flex flex-col gap-2;
  }
  .lc-callout {
    @apply rounded-md px-3 py-2 text-sm;
    font-family: var(--font-lato);
    font-size: 14px;
    line-height: 21px;
    color: var(--lc-ink, #2a4659);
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
  .lc-related-head {
    @apply flex items-center justify-between mb-3;
  }
  .lc-related-title {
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
  .lc-related-card {
    @apply flex flex-col gap-1 bg-white border border-gray-100 rounded-md p-2;
    width: 144px;
    flex: 0 0 144px;
  }
  .lc-related-img {
    @apply w-[126px] h-[126px] rounded object-cover mx-auto;
  }
  .lc-related-brand {
    @apply text-xs text-gray-400 truncate;
    font-family: var(--font-lato);
    text-transform: uppercase;
  }
  .lc-related-name {
    @apply text-sm font-medium line-clamp-2;
    font-family: var(--font-lato);
    color: var(--lc-ink, #2a4659);
  }
  .lc-related-price {
    @apply text-xs text-gray-500;
    font-family: var(--font-lato);
  }
</style>
