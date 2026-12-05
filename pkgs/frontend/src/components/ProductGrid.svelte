<script lang="ts">
  import ProductCard from './ProductCard.svelte';
  import { searchStore } from '../stores/searchStore';
  import type { Product } from '../lib/mocks/products';

  /** Nhận từ page để giữ prop contract (`/category/[slug]` truyền base theo tenant). */
  export let apiBase = '';
  export let category = '';

  // Kết quả chỉ có ở browser: SSR không được đọc store chung (tránh lẫn tenant giữa request).
  const browser = typeof window !== 'undefined';
</script>

{#if browser && $searchStore.searched}
  <div class="lc-product-grid-wrap">
    <div class="lc-product-grid">
      {#if $searchStore.results.length === 0}
        <p class="lc-text-subtle">Chưa có sản phẩm nào phù hợp.</p>
      {:else}
        {#each $searchStore.results as product}
          <ProductCard {product} />
        {/each}
      {/if}
    </div>
  </div>
{/if}
