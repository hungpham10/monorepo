<script lang="ts">
  import { compareStore } from '../../stores/compareStore';
  import { openCompareConflict } from '../../stores/compareUiStore';
  import { imageUrl } from '../../lib/images';
  import { dmb } from '../../lib/demoSnapshot';
  import CdnImage from '../shared/CdnImage.svelte';
  import type { Product } from '../../lib/mocks/products';

  export let product: Product;

  // API list chỉ trả `nutrition`; `protein_pct`/`carb_pct` có thể vắng.
  // Figma card hiển thị ĐẠM/CARB (DMB) nên suy ra từ nutrition khi cần.
  $: proteinPct =
    product.protein_pct ??
    (product.nutrition ? dmb(product.nutrition.protein, product.nutrition.moisture) : undefined);
  $: carbPct =
    product.carb_pct ??
    (product.nutrition?.carb != null
      ? dmb(product.nutrition.carb, product.nutrition.moisture)
      : undefined);

  // Trạng thái chọn persistent theo store (Figma "Đã chọn").
  $: selected = $compareStore.some((e) => e.id === product.id);

  function handleCompare() {
    if (!selected && compareStore.conflictsWith(product.product_type)) {
      // Khác loại với mục đã chọn → popup Figma, không thêm.
      openCompareConflict();
      return;
    }
    compareStore.toggle({ id: product.id, product_type: product.product_type });
  }
</script>

<div class="lc-product-card-wrap">
  <a href={`/product/${product.id}`} class="lc-product-card">
    <!-- Ảnh sản phẩm: Figma 130×130 at rel(17,17) -->
    <div class="lc-product-card-media">
      {#if product.image_url}
        <CdnImage src={imageUrl(product.image_url)} alt={product.name} class="lc-product-card-img" />
      {:else}
        <span class="text-xs text-gray-400">Ảnh sản phẩm</span>
      {/if}
    </div>
    <!-- Brand + tên + giá + DMB: Figma "Brand and name" 132×141 -->
    <div class="lc-product-card-body">
      {#if product.brand}
        <p class="lc-product-brand">{product.brand}</p>
      {/if}
      <p class="lc-product-card-title">{product.name}</p>
      <p class="lc-product-card-price">{product.price}</p>
      <div class="lc-product-card-meta">
        <span>🥩 ĐẠM (DMB) {proteinPct != null ? `${proteinPct}%` : '—'}</span>
        <span>🌾 CARB (DMB) {carbPct != null ? `${carbPct}%` : '—'}</span>
      </div>
    </div>
  </a>
  <!-- Nút So sánh: Figma Outline 106×21 at rel(29,304), icon plus/check 20×20 + chữ -->
  <button
    class="lc-compare-btn"
    class:lc-compare-btn-selected={selected}
    on:click={handleCompare}
    aria-pressed={selected}
  >
    {#if selected}
      <svg width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <circle cx="10" cy="10" r="8.5" stroke="#00A52F" stroke-width="1.67" />
        <path d="M6.5 10.2l2.4 2.4 4.6-4.8" stroke="#00A52F" stroke-width="1.67" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    {:else}
      <svg width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <rect x="9" y="4" width="2" height="13" rx="1" fill="#E0830D" />
        <rect x="3" y="10" width="13" height="2" rx="1" fill="#E0830D" />
      </svg>
    {/if}
    {selected ? 'Đã chọn' : 'So sánh'}
  </button>
</div>

<style>
  /* Figma: card 164×342, viền #ECF2F4 */
  .lc-product-card-wrap {
    @apply flex flex-col bg-white;
    width: 164px;
    height: 342px;
    border: 1px solid #ecf2f4;
    border-radius: 6px;
    overflow: hidden;
  }
  .lc-product-card {
    @apply block flex-1 overflow-hidden;
  }
  /* Ảnh: 130×130, lề trên 17px, căn giữa (lề trái 17px trong 164px) */
  .lc-product-card-media {
    @apply w-[130px] h-[130px] bg-gray-50 flex items-center justify-center overflow-hidden;
    margin: 17px auto 0;
  }
  .lc-product-card-img {
    @apply w-full h-full object-cover;
  }
  /* Brand: Figma Lato 400 12px / lh 18px #94A3B8, textCase UPPER */
  .lc-product-brand {
    color: var(--lc-muted, #94a3b8);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
    text-transform: uppercase;
  }
  /* Thông tin sản phẩm: Figma body 132×141, lề 16px hai bên, cách ảnh 8px */
  .lc-product-card-body {
    @apply space-y-1;
    margin: 8px 16px 0;
  }
  /* Figma: Lato 600 16px / lh 24px */
  .lc-product-card-title {
    @apply line-clamp-2;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
  }
  /* Figma: Lato 400 14px / lh 21px */
  .lc-product-card-price {
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
  }
  /* Figma: Lato 400 14px/21px ink, hai dòng ĐẠM/CARB xếp dọc. Giảm còn 12px/18px
     để "🥩 ĐẠM (DMB) 71.4%" luôn nằm một dòng trong khung 130px của thẻ 164px. */
  .lc-product-card-meta {
    @apply flex flex-col;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
    white-space: nowrap;
  }
  /* Nút So sánh: Figma Outline 106×21, icon plus 20×20 cách chữ 4px, chữ cam #E0830D */
  .lc-compare-btn {
    @apply inline-flex items-center justify-center gap-1 h-[21px] rounded self-center;
    border: 0;
    background: transparent;
    color: #e0830d;
    margin: 8px auto 17px;
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
  /* Đã chọn: chữ xanh #00A52F (Figma), vẫn không border */
  .lc-compare-btn-selected {
    color: var(--lc-success, #00a52f);
  }
</style>
