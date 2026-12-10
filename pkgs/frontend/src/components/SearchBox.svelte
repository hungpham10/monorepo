<script lang="ts">
  import { createApiClient, fetchSearch } from '../lib/api';
  import { searchStore } from '../stores/searchStore';
  import {
    filterStore,
    toggleFilter,
    clearAllFilters,
    setFilterOpen,
    parseFilterQuery,
    serializeFilterQuery,
    selectedFromQuery,
    type FilterQueryParams,
  } from '../stores/filterStore';
  import { filterCatalog, loadFilters } from '../stores/filterCatalogStore';
  import { applyFiltersToResults, labelFor } from '../lib/filterLogic';
  import FilterPanel from './FilterPanel.svelte';

  /** Chỉ trang /search mới hiện nút Lọc + panel lọc */
  export let showFilter = false;
  /** Base API theo tenant (`/api/<slug>/v1`); rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';

  let query = '';
  let loading = false;

  // SSR không được gọi API / ghi store (store dùng chung giữa các request trên cùng process).
  const browser = typeof window !== 'undefined';
  const client = apiBase ? createApiClient(apiBase) : undefined;

  // Tải bộ lọc ngay khi khởi tạo (chỉ browser) — không dùng onMount (gây lỗi hydration của island)
  if (showFilter && browser) {
    // Đọc ?q= từ URL để reload/share giữ truy vấn (F2.3).
    const initial = parseFilterQuery(window.location.search);
    if (initial.q) query = initial.q;
    loadFilters(false, client).then(() => {
      // Đọc filter từ URL sau khi catalog có vocabulary để map sang selected.
      const params = parseFilterQuery(window.location.search);
      const known = ($filterCatalog.categories ?? []).flatMap((c) => c.options.map((o) => o.value));
      const picked = selectedFromQuery(params, known);
      if (picked.length > 0) {
        filterStore.update((s) => ({ ...s, selected: [...new Set([...s.selected, ...picked])] }));
      }
    });
  }

  // Đồng bộ URL (debounce 250ms): filter/q đổi → replaceState, không reload trang.
  let urlTimer: ReturnType<typeof setTimeout> | undefined;
  function syncUrlSoon() {
    if (!browser) return;
    clearTimeout(urlTimer);
    urlTimer = setTimeout(() => {
      const params: FilterQueryParams = {};
      if (query.trim()) params.q = query.trim();
      for (const category of $filterCatalog.categories ?? []) {
        for (const value of $filterStore.selected) {
          if (!category.options.some((o) => o.value === value)) continue;
          if (category.category === 'product_type') params.type = value;
          else if (category.category === 'life_stage') params.life_stage = value;
          else if (category.category === 'health_need') params.health_need = value;
        }
      }
      const qs = serializeFilterQuery(params);
      window.history.replaceState(null, '', qs || window.location.pathname);
    }, 250);
  }

  async function handleSearch() {
    if (!query.trim()) return;
    loading = true;
    try {
      const res = await fetchSearch({ q: query }, client);
      const items = res.items || [];
      searchStore.update(() => ({
        results: applyFiltersToResults(items, $filterStore.selected, $filterCatalog.categories),
        searched: true,
      }));
      syncUrlSoon();
    } catch (e) {
      searchStore.update(() => ({ results: [], searched: true }));
    } finally {
      loading = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      handleSearch();
    }
  }

  function toggleFilterPanel() {
    setFilterOpen(!$filterStore.open);
  }

  function clearAll() {
    clearAllFilters();
  }
</script>

<div class="lc-search-wrap">
  <!-- Heading căn giữa theo Figma (345×63 at y=164) -->
  <p class="lc-search-heading">Tìm thức ăn chuẩn dinh dưỡng nhất cho mèo của bạn</p>

  <!-- Search field container (345×40 at y=243): field + Lọc button side by side -->
  <div class="lc-search-field-wrap">
    <div class="lc-search-input-wrap">
      <svg
        width="16"
        height="16"
        viewBox="0 0 16 16"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
      >
        <circle cx="7" cy="7" r="5" stroke="#6B7280" stroke-width="1.2" />
        <line
          x1="11"
          y1="11"
          x2="14"
          y2="14"
          stroke="#6B7280"
          stroke-width="1.2"
          stroke-linecap="round"
        />
      </svg>
      <input
        class="lc-search-input"
        type="search"
        aria-label="Tìm kiếm sản phẩm"
        placeholder="Nhập tên hạt, pate..."
        bind:value={query}
        on:keydown={handleKeydown}
        on:input={syncUrlSoon}
      />
    </div>
    {#if showFilter}
      <!-- Nút Lọc (Outline 80×40) bên phải field -->
      <button class="lc-search-outline-btn" on:click={toggleFilterPanel} disabled={loading}>
        Lọc
      </button>
    {/if}
  </div>

  <!-- Chip active row + Xoá lọc (Figma rel(24,209)) — chỉ trang search -->
  {#if showFilter && $filterStore.selected.length > 0}
    <div class="lc-chip-row">
      {#each $filterStore.selected as value}
        <span class="lc-chip-active">
          {labelFor(value, $filterCatalog.categories)}
          <button class="lc-chip-remove" on:click={() => { toggleFilter(value); syncUrlSoon(); }} aria-label="Bỏ lọc">×</button>
        </span>
      {/each}
      <span class="lc-chip-clear" on:click={() => { clearAll(); syncUrlSoon(); }}>Xoá lọc</span>
    </div>
  {/if}

  {#if showFilter}
    <FilterPanel {apiBase} />
  {/if}

  <div class="lc-search-field-wrap">
    <!-- Nút Tìm Kiếm đầy đủ chiều rộng dưới field (345×37 at y=299) -->
    <button class="lc-search-main-btn" on:click={handleSearch} disabled={loading}>
      {loading ? 'Đang tìm...' : 'Tìm Kiếm'}
    </button>
  </div>

  {#if browser && $searchStore.searched}
    <div class="mt-4">
      {#if $searchStore.results.length === 0}
        <p class="lc-text-subtle">Chưa tìm thấy loại hạt/pâté bạn cần?</p>
      {:else}
        <p class="lc-text-subtle mb-2">Kết quả tìm kiếm</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .lc-chip-row {
    @apply flex flex-wrap items-center gap-2 py-2 border-t border-gray-100;
  }

  /* Figma: chip lọc Lato 400 12px / lh 18px */
  .lc-chip-active {
    @apply inline-flex items-center gap-1 px-2.5 bg-primary/10 text-primary border border-primary/20 rounded-full;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
    padding-top: 2px;
    padding-bottom: 2px;
  }

  .lc-chip-remove {
    @apply text-primary bg-transparent p-0;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
  }

  /* Figma: "Xoá lọc" Lato 500 14px / lh 21px */
  .lc-chip-clear {
    @apply ml-auto text-gray-500 underline cursor-pointer hover:text-gray-700;
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
</style>
