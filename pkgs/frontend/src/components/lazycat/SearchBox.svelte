<script lang="ts">
  import { onDestroy } from 'svelte';
  import { createApiClient, fetchProducts, fetchSearch } from '../../lib/api';
  import { searchStore } from '../../stores/searchStore';
  import {
    filterStore,
    toggleFilter,
    clearAllFilters,
    setFilterOpen,
    parseFilterQuery,
    selectedFromQuery,
  } from '../../stores/filterStore';
  import { filterCatalog, loadFilters } from '../../stores/filterCatalogStore';
  import { labelFor, priceRangeFor, searchPageUrl, selectedByCategory, mergeUrlFilters, activeSelectionForDisplay } from '../../lib/filterLogic';
  import FilterPanel from './FilterPanel.svelte';
  import FilterChips from './FilterChips.svelte';

  /** Chỉ trang /search mới hiện nút Lọc + panel lọc */
  export let showFilter = false;
  /** Home: hiện dải chips "Hôm nay Boss..." bên trong khối search. */
  export let showChips = false;
  /** Base API theo tenant (`/api/<slug>/v1`); rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  /**
   * Đường dẫn trang kết quả (vd `/search`): khi đặt, submit điều hướng sang
   * đó kèm query/filter thay vì tìm tại chỗ (home theo Figma).
   */
  export let submitTo = '';
  /** Screen/bundle có thể gửi `submit_to` (snake_case) thay vì `submitTo`. */
  export let submit_to = '';
  /** Placeholder ô tìm kiếm (render GraphQL `content.placeholder`; mặc định Figma). */
  export let placeholder = 'Nhập tên hạt, pate...';

  $: chipsEnabled = showChips || submitTo || submit_to !== '';

  let query = '';
  let loading = false;

  // SSR không được gọi API / ghi store (store dùng chung giữa các request trên cùng process).
  const browser = typeof window !== 'undefined';
  const client = apiBase ? createApiClient(apiBase) : undefined;

  // --- Tự áp filter trên /search -----------------------------------------
  // Sau khi hydrate URL + chạy search đầu, mọi thay đổi `selected` (tick
  // checkbox, bỏ chip, Xoá lọc) tự chạy lại search (debounce). Không còn
  // filter/không q → fetchProducts({}) hiển thị tất cả sản phẩm.
  let autoApply = false;
  let applyTimer: ReturnType<typeof setTimeout> | undefined;
  let lastSelectedKey = '';
  // Chống race: chỉ response mới nhất được ghi vào store.
  let requestId = 0;

  // Chip active hiển thị gồm cả giá trị URL chưa có trong catalog vocabulary
  // (vd health_need=appetite): người dùng thấy VÌ SAO kết quả rỗng thay vì
  // trông như "không lọc nào". Giá trị catalog ưu tiên, URL bổ sung phần lạ.
  // SSR không có window → dùng '' (chip render sau hydrate, client-side).
  $: activeChips = activeSelectionForDisplay(
    $filterStore.selected,
    browser ? parseFilterQuery(window.location.search) : {},
  );

  let unsubFilter: (() => void) | undefined;
  if (showFilter && browser) {
    unsubFilter = filterStore.subscribe((s) => {
      if (!autoApply) return;
      const key = s.selected.join(',');
      if (key === lastSelectedKey) return;
      lastSelectedKey = key;
      clearTimeout(applyTimer);
      applyTimer = setTimeout(() => void runSearch(), 250);
    });
  }
  onDestroy(() => {
    unsubFilter?.();
    clearTimeout(applyTimer);
  });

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
      lastSelectedKey = $filterStore.selected.join(',');
      // /search luôn tự chạy lần đầu: có q/filter → kết quả lọc; trống →
      // tất cả sản phẩm (đúng Figma "N Sản phẩm"). Xong mới bật autoApply
      // để thay đổi filter sau đó tự tính lại.
      void runSearch().finally(() => {
        autoApply = true;
      });
    });
  }

  // Đồng bộ URL (debounce 250ms): filter/q đổi → replaceState, không reload trang.
  let urlTimer: ReturnType<typeof setTimeout> | undefined;
  function syncUrlSoon() {
    if (!browser) return;
    clearTimeout(urlTimer);
    urlTimer = setTimeout(() => {
      window.history.replaceState(
        null,
        '',
        searchPageUrl(window.location.pathname, query, $filterStore.selected, $filterCatalog.categories ?? []),
      );
    }, 250);
  }

  /** Tìm tại chỗ (trang /search): filter đi thẳng lên server, dùng total. */
  async function runSearch() {
    const cats = $filterCatalog.categories ?? [];
    // Filter đi thẳng lên server (total đúng); client không lọc lại.
    const byCat = selectedByCategory($filterStore.selected, cats);
    // URL có tham số lọc mà catalog không có trong từ vựng (vd health_need=
    // giá trị chưa seed) thì vẫn phải gửi lên server để lọc đúng, thay vì
    // rơi về danh sách không lọc.
    mergeUrlFilters(byCat, parseFilterQuery(window.location.search));
    const bucket = byCat['price']?.[0];
    const range = bucket ? priceRangeFor(bucket) : undefined;
    const common = {
      type: byCat['product_type'],
      life_stage: byCat['life_stage'],
      health_need: byCat['health_need'],
      species: byCat['species'],
      brand: byCat['brand'],
      price_min: range?.min,
      price_max: range?.max,
    };
    const myId = ++requestId;
    loading = true;
    try {
      // Có từ khóa → /v1/search; chỉ lọc (chip/link không kèm q) → /v1/products.
      const res = query.trim()
        ? await fetchSearch({ q: query, ...common }, client)
        : await fetchProducts(common, client);
      if (myId !== requestId) return; // response cũ, đã có request mới hơn
      const items = res.items || [];
      searchStore.update(() => ({
        results: items,
        searched: true,
        total: typeof res.total === 'number' ? res.total : items.length,
      }));
      syncUrlSoon();
    } catch (e) {
      if (myId !== requestId) return;
      searchStore.update(() => ({ results: [], searched: true, total: 0 }));
    } finally {
      loading = false;
    }
  }

  async function handleSearch() {
    // Home: điều hướng sang trang kết quả (Figma) thay vì tìm tại chỗ.
    if (submitTo) {
      if (!query.trim()) return;
      if (browser) {
        window.location.assign(
          searchPageUrl(submitTo, query, $filterStore.selected, $filterCatalog.categories ?? []),
        );
      }
      return;
    }
    // Ngoài chế độ /search (showFilter), ô trống thì không tìm; trên
    // /search bấm Tìm Kiếm khi trống → hiển thị tất cả sản phẩm.
    if (!showFilter && !query.trim() && $filterStore.selected.length === 0) return;
    await runSearch();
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
    if (browser) {
      // Xoá lọc phải xoá cả param trong URL, nếu không activeChips (đọc URL)
      // vẫn còn value lạ và chip không mất.
      const url = new URL(window.location.href);
      for (const key of ['type', 'life_stage', 'health_need', 'species', 'brand', 'price']) {
        url.searchParams.delete(key);
      }
      window.history.replaceState(null, '', url.toString());
      lastSelectedKey = '';
    }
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
        placeholder={placeholder}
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
  {#if showFilter && activeChips.length > 0}
    <div class="lc-chip-row">
      {#each activeChips as value}
        <span class="lc-chip-active">
          {labelFor(value, $filterCatalog.categories)}
          <button class="lc-chip-remove" on:click={() => toggleFilter(value)} aria-label="Bỏ lọc">×</button>
        </span>
      {/each}
      <span class="lc-chip-clear" on:click={clearAll}>Xoá lọc</span>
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
        {#if query.trim() || activeChips.length > 0}
          <p class="lc-text-subtle">Chưa tìm thấy loại hạt/pâté bạn cần?</p>
        {:else}
          <p class="lc-text-subtle">Chưa có sản phẩm nào.</p>
        {/if}
      {:else}
        <p class="lc-text-subtle mb-2">Kết quả tìm kiếm</p>
      {/if}
    </div>
  {/if}

  {#if chipsEnabled}
    <FilterChips />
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
