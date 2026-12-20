<script lang="ts">
  import ProductCard from './ProductCard.svelte';
  import { searchStore } from '../../stores/searchStore';
  import type { Product } from '../../lib/mocks/products';

  /** Nhận từ page để giữ prop contract (`/category/[slug]` truyền base theo tenant). */
  export let apiBase = '';
  export let category = '';
  /** SSR đầu tiên (demo snapshot hoặc live GraphQL): grid tự render, khỏi chờ search. */
  export let initialProducts: Product[] = [];
  /** Tổng SSR (không gồm giới hạn trang) cho header "N Sản phẩm". */
  export let initialTotal: number | undefined = undefined;

  // Kết quả tìm kiếm (island) thắng initialProducts một khi đã searched;
  // SSR vẫn render initialProducts (không đọc store chung phía server).
  $: items = $searchStore.searched ? $searchStore.results : initialProducts;
  $: showGrid = $searchStore.searched || items.length > 0;
  $: count = $searchStore.searched
    ? ($searchStore.total ?? items.length)
    : (initialTotal ?? items.length);
</script>

{#if showGrid}
  <div class="lc-product-grid-wrap">
    <p class="lc-results-count">{count} Sản phẩm</p>
    <div class="lc-product-grid">
      {#if items.length === 0}
        <p class="lc-text-subtle">Chưa có sản phẩm nào phù hợp.</p>
      {:else}
        {#each items as product}
          <ProductCard {product} />
        {/each}
      {/if}
    </div>
  </div>
{/if}
