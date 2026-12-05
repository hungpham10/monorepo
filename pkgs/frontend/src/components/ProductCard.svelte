<script lang="ts">
  import { compareStore } from '../stores/compareStore';
  import type { Product } from '../lib/mocks/products';

  export let product: Product;

  let added = false;

  function handleCompare() {
    compareStore.add(product.id);
    added = true;
    setTimeout(() => (added = false), 2000);
  }
</script>

<div class="lc-product-card-wrap">
  <a href={`/product/${product.id}`} class="lc-product-card">
    <!-- Ảnh sản phẩm: Figma 130×130 at rel(17,17) -->
    <div class="lc-product-card-media">
      <span class="text-xs text-gray-400">Ảnh sản phẩm</span>
    </div>
    <!-- Thông tin sản phẩm: Figma text at rel(16,155) -->
    <div class="lc-product-card-body">
      <p class="lc-product-card-title">{product.name}</p>
      <p class="lc-product-card-price">{product.price}</p>
      <div class="lc-product-card-meta">
        {#if product.protein_pct}
          <span>🥩 ĐẠM (DMB) {product.protein_pct}%</span>
        {/if}
        {#if product.carb_pct}
          <span>🌾 CARB (DMB) {product.carb_pct}%</span>
        {/if}
      </div>
    </div>
  </a>
  <!-- Nút So sánh: Figma Outline 106×21 at rel(29,304) -->
  <button class="lc-compare-btn" on:click={handleCompare}>
    {#if added}
      ✓ Đã thêm
    {:else}
      So sánh
    {/if}
  </button>
</div>

<style>
  .lc-product-card-wrap {
    @apply block;
  }
  .lc-product-card {
    @apply block border border-gray-100 rounded-md overflow-hidden;
  }
  /* Ảnh: 130×130, lề trên 17px, lề trái 17px (căn giữa trong 164px container) */
  .lc-product-card-media {
    @apply w-[130px] h-[130px] bg-gray-50 flex items-center justify-center;
    margin: 17px 0 0 17px;
  }
  /* Thông tin sản phẩm: lề trái 16px, cách ảnh 8px */
  .lc-product-card-body {
    @apply space-y-1;
    margin: 8px 0 0 16px;
  }
  /* Figma: Lato 600 16px / lh 24px */
  .lc-product-card-title {
    @apply line-clamp-2 text-text;
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
  }
  /* Figma: Lato 400 14px / lh 21px */
  .lc-product-card-price {
    @apply text-text;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
  }
  /* Figma: Lato 400 14px / lh 21px */
  .lc-product-card-meta {
    @apply flex items-center gap-2 text-gray-600;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
  }
  /* Nút So sánh: 106×21, lề trái 29px, cách text 8px */
  .lc-compare-btn {
    @apply w-[106px] h-[21px] border border-gray-200 rounded-md text-text text-center transition-colors;
    margin: 8px 0 0 29px;
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
  .lc-compare-btn:global(.lc-compare-btn-added) {
    @apply border-primary bg-primary text-white;
  }
</style>
