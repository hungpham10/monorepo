<script lang="ts">
  import { compareStore } from '../../stores/compareStore';
  import { compareUiStore, closeCompareUi } from '../../stores/compareUiStore';
  import { createApiClient, fetchProducts, type ApiClient } from '../../lib/api';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';
  import type { Product } from '../../lib/mocks/products';

  /** Base API theo tenant; rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  const client: ApiClient | undefined = apiBase ? createApiClient(apiBase) : undefined;

  let products: Product[] = [];
  let loading = false;
  let search = '';
  let loadedFor: string | null = null;

  const browser = typeof window !== 'undefined';

  async function load() {
    if (!browser) return;
    const type = compareStore.knownType() || 'dry';
    if (loadedFor === type) return;
    loadedFor = type;
    loading = true;
    try {
      const res = await fetchProducts({ type, limit: 50 }, client);
      products = res.items || [];
    } catch {
      products = [];
    } finally {
      loading = false;
    }
  }

  $: {
    if ($compareUiStore.pickerOpen) load();
    else loadedFor = null;
  }

  $: filtered = search.trim()
    ? products.filter((p) => p.name.toLowerCase().includes(search.trim().toLowerCase()))
    : products;

  $: canConfirm = $compareStore.length >= 2;

  function toggle(p: Product) {
    compareStore.toggle({ id: p.id, product_type: p.product_type });
  }

  function confirm() {
    closeCompareUi();
    if (typeof window !== 'undefined') window.location.assign('/compare');
  }
</script>

{#if $compareUiStore.pickerOpen}
  <div class="lc-picker-overlay" on:click={closeCompareUi}></div>
  <div class="lc-picker" role="dialog" aria-modal="true" aria-labelledby="lc-picker-title">
    <button class="lc-picker-close" on:click={closeCompareUi} aria-label="Đóng">
      <svg width="24" height="24" viewBox="0 0 24 24" fill="none" aria-hidden="true">
        <path d="M5 5l14 14M19 5L5 19" stroke="#2A4659" stroke-width="2" stroke-linecap="round" />
      </svg>
    </button>
    <h2 id="lc-picker-title" class="lc-picker-title">Chọn sản phẩm</h2>
    <label class="lc-picker-field">
      <svg width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <circle cx="9" cy="9" r="6" stroke="#94A3B8" stroke-width="2" />
        <path d="M13.5 13.5l3.5 3.5" stroke="#94A3B8" stroke-width="2" stroke-linecap="round" />
      </svg>
      <input
        class="lc-picker-search"
        type="search"
        placeholder="Nhập tên hạt, pate..."
        aria-label="Tìm sản phẩm để so sánh"
        bind:value={search}
      />
    </label>
    <div class="lc-picker-list">
      {#if loading}
        <p class="lc-picker-note">Đang tải...</p>
      {:else if filtered.length === 0}
        <p class="lc-picker-note">Chưa có sản phẩm nào.</p>
      {:else}
        {#each filtered as p}
          {@const sel = $compareStore.some((e) => e.id === p.id)}
          <div class="lc-picker-card">
            <CdnImage src={imageUrl(p.image_url)} alt={p.name} class="lc-picker-img" />
            <div class="lc-picker-info">
              {#if p.brand}<p class="lc-picker-brand">{p.brand}</p>{/if}
              <p class="lc-picker-name">{p.name}</p>
            </div>
            <button
              class="lc-picker-toggle"
              class:lc-picker-toggle-selected={sel}
              on:click={() => toggle(p)}
              aria-pressed={sel}
            >
              {#if sel}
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
              {sel ? 'Đã chọn' : 'So sánh'}
            </button>
          </div>
        {/each}
      {/if}
    </div>
    <button class="lc-picker-ok" disabled={!canConfirm} on:click={confirm}>OK</button>
  </div>
{/if}

<style>
  .lc-picker-overlay {
    @apply fixed inset-0 bg-black/50 z-[60];
  }
  /* Figma 3904:10528: popup 345, padding 32/24, gap 16, radius 6. */
  .lc-picker {
    @apply fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-[61] bg-white rounded-md w-[345px] max-w-[calc(100vw-32px)] max-h-[calc(100vh-48px)] flex flex-col;
    padding: 32px 24px;
    gap: 16px;
  }
  .lc-picker-close {
    @apply absolute top-4 right-4 flex items-center justify-center;
    border: 0;
    background: transparent;
    padding: 0;
  }
  .lc-picker-title {
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
    color: var(--lc-ink, #2a4659);
  }
  /* Field 297×40: viền #CBD5E1, radius 6, icon 20 + text 14. */
  .lc-picker-field {
    @apply flex items-center gap-1 w-full h-[40px] px-3 border rounded-md;
    border-color: #cbd5e1;
    background: #ffffff;
  }
  .lc-picker-search {
    @apply flex-1 min-w-0 h-full outline-none bg-transparent;
    border: 0;
    font-family: var(--font-lato);
    font-size: 14px;
    line-height: 21px;
    color: var(--lc-ink, #2a4659);
  }
  .lc-picker-search::placeholder {
    color: var(--lc-muted, #94a3b8);
  }
  /* Lưới 2 cột thẻ 144×255, gap 8. */
  .lc-picker-list {
    @apply flex-1 overflow-y-auto min-h-0;
    display: grid;
    grid-template-columns: repeat(2, 144px);
    gap: 8px;
    align-content: start;
    justify-content: center;
  }
  .lc-picker-note {
    grid-column: 1 / -1;
    @apply text-sm text-gray-500 py-4 text-center;
    font-family: var(--font-lato);
  }
  .lc-picker-card {
    @apply flex flex-col items-center bg-white;
    width: 144px;
    height: 255px;
    border: 1px solid #ecf2f4;
    border-radius: 6px;
    padding: 12px 8px;
    gap: 8px;
  }
  .lc-picker-info {
    @apply w-full min-w-0 flex flex-col;
    gap: 4px;
  }
  .lc-picker-brand {
    @apply truncate;
    color: var(--lc-muted, #94a3b8);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
    text-transform: uppercase;
  }
  .lc-picker-name {
    @apply line-clamp-2;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
  }
  .lc-picker-toggle {
    @apply inline-flex items-center justify-center gap-1 h-[21px] mt-auto;
    border: 0;
    background: transparent;
    color: #e0830d;
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
  .lc-picker-toggle-selected {
    color: var(--lc-success, #00a52f);
  }
  .lc-picker-ok {
    @apply w-full h-[40px] rounded-md;
    border: 0;
    background: var(--lc-cta, #fbab45);
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
  .lc-picker-ok:disabled {
    background: #e4e4e4;
    color: #828282;
  }
</style>
