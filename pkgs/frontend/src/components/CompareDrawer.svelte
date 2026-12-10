<script lang="ts">
  import { compareStore } from '../stores/compareStore';
  import { imageUrl } from '../lib/images';
  import { fetchCompare } from '../lib/api';
  import type { CompareItem } from '../lib/api';

  export let open: boolean = false;
  export let onClose: () => void = () => {};

  let items: CompareItem[] = [];
  let loading = false;

  async function loadItems() {
    const ids = $state.raw(compareStore);
    if (!ids.length) return;
    loading = true;
    try {
      items = await fetchCompare(ids);
    } catch {
      items = [];
    } finally {
      loading = false;
    }
  }

  // Subscribe to store changes
  const unsub = compareStore.subscribe((ids) => {
    if (open && ids.length) {
      loadItems();
    }
  });

  function removeItem(id: string) {
    compareStore.remove(id);
    items = items.filter((i) => i.id !== id);
  }
</script>

{#if open}
  <div class="lc-drawer-overlay" on:click={onClose}></div>
  <div class="lc-drawer">
    <div class="lc-drawer-header">
      <h2 class="lc-drawer-title">So sánh sản phẩm</h2>
      <button class="lc-drawer-close" on:click={onClose}>×</button>
    </div>
    <div class="lc-drawer-body">
      {#if loading}
        <p class="lc-text-subtle">Đang tải...</p>
      {:else if items.length === 0}
        <p class="lc-text-subtle">Chưa có sản phẩm nào để so sánh.</p>
      {:else}
        <p class="lc-text-subtle mb-2">{items.length} sản phẩm đã chọn</p>
        <div class="lc-drawer-list">
          {#each items as item}
            <div class="lc-drawer-item">
              <img src={imageUrl(item.image_url)} alt={item.name} class="lc-drawer-item-img" />
              <div class="lc-drawer-item-info">
                <p class="lc-drawer-item-name">{item.name}</p>
                <p class="lc-drawer-item-price">{item.price}</p>
              </div>
              <button
                class="lc-drawer-item-remove"
                on:click={() => removeItem(item.id)}
              >
                ×
              </button>
            </div>
          {/each}
        </div>
        <button
          class="lc-drawer-btn"
          on:click={() => {
            onClose();
            window.location.href = '/compare';
          }}
        >
          Xem so sánh chi tiết
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .lc-drawer-overlay {
    @apply fixed inset-0 bg-black/50 z-50;
  }
  .lc-drawer {
    @apply fixed bottom-0 left-0 right-0 bg-white border-t border-gray-200 z-50 max-h-[60vh] flex flex-col;
  }
  .lc-drawer-header {
    @apply flex items-center justify-between px-4 py-3 border-b border-gray-100;
  }
  .lc-drawer-title {
    @apply text-lg font-semibold text-text;
  }
  .lc-drawer-close {
    @apply text-2xl text-gray-400;
  }
  .lc-drawer-body {
    @apply p-4 overflow-y-auto;
  }
  .lc-drawer-list {
    @apply space-y-3;
  }
  .lc-drawer-item {
    @apply flex items-center gap-3 p-2 border border-gray-100 rounded-md;
  }
  .lc-drawer-item-img {
    @apply w-12 h-12 rounded-md object-cover;
  }
  .lc-drawer-item-info {
    @apply flex-1 min-w-0;
  }
  .lc-drawer-item-name {
    @apply text-sm font-medium text-text leading-5 truncate;
  }
  .lc-drawer-item-price {
    @apply text-xs text-gray-600 leading-4;
  }
  .lc-drawer-item-remove {
    @apply text-xs text-gray-400 hover:text-red-500;
  }
  .lc-drawer-btn {
    @apply mt-4 w-full py-2 bg-primary text-white text-sm rounded-md min-h-[44px];
  }
</style>
