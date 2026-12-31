<script lang="ts">
  import { compareStore } from '../../stores/compareStore';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';
  import { createApiClient, fetchCompare } from '../../lib/api';
  import type { CompareItem } from '../../lib/api';

  /** Base API theo tenant; rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  const client = apiBase ? createApiClient(apiBase) : undefined;

  let items: CompareItem[] = [];
  let loading = true;

  async function loadItems() {
    const ids: string[] = [];
    compareStore.subscribe((current) => current.forEach((e) => ids.push(e.id)))();
    if (!ids.length) {
      loading = false;
      return;
    }
    try {
      items = await fetchCompare(ids, client);
    } catch {
      items = [];
    } finally {
      loading = false;
    }
  }

  // Browser-only: trang /compare là khung tĩnh khi SSR (ids nằm ở localStorage).
  if (typeof window !== 'undefined') loadItems();

  function removeItem(id: string) {
    compareStore.remove(id);
    items = items.filter((i) => i.id !== id);
  }
</script>

<div class="bg-background text-text">
  <div class="lc-container">
    <h1 class="lc-section-title mb-4">So sánh sản phẩm</h1>

    {#if loading}
      <p class="lc-text-subtle">Đang tải...</p>
    {:else if items.length === 0}
      <div class="lc-empty-state">
        <p class="lc-text-subtle">Chưa có sản phẩm nào để so sánh.</p>
        <button class="lc-empty-btn" on:click={() => (window.location.href = '/')}>
          Quay lại trang chủ
        </button>
      </div>
    {:else}
      <div class="lc-compare-table-wrap overflow-x-auto">
        <table class="lc-compare-table w-full border-collapse text-left">
          <thead>
            <tr>
              <th class="lc-compare-th">Thuộc tính</th>
              {#each items as item}
                <th class="lc-compare-th">
                  <div class="flex flex-col items-center gap-1">
                    <CdnImage src={imageUrl(item.image_url)} alt={item.name} class="w-12 h-12 rounded-md" />
                    <button
                      class="lc-compare-remove text-xs text-red-500 underline"
                      on:click={() => removeItem(item.id)}
                    >
                      Loại bỏ
                    </button>
                  </div>
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            <tr>
              <td class="lc-compare-td">Tên sản phẩm</td>
              {#each items as item}
                <td class="lc-compare-td">{item.name}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">Giá</td>
              {#each items as item}
                <td class="lc-compare-td">{item.price}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">Loại thức ăn</td>
              {#each items as item}
                <td class="lc-compare-td">{item.product_type}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">Độ tuổi</td>
              {#each items as item}
                <td class="lc-compare-td">{item.life_stage}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">Nhu cầu sức khỏe</td>
              {#each items as item}
                <td class="lc-compare-td">{item.health_needs.join(', ') || '—'}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">🥩 Protein (%)</td>
              {#each items as item}
                <td class="lc-compare-td">{item.nutrition?.protein ?? '—'}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">🥑 Fat (%)</td>
              {#each items as item}
                <td class="lc-compare-td">{item.nutrition?.fat ?? '—'}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">🌾 Fiber (%)</td>
              {#each items as item}
                <td class="lc-compare-td">{item.nutrition?.fiber ?? '—'}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">💧 Moisture (%)</td>
              {#each items as item}
                <td class="lc-compare-td">{item.nutrition?.moisture ?? '—'}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">🦴 Calcium (%)</td>
              {#each items as item}
                <td class="lc-compare-td">{item.nutrition?.calcium ?? '—'}</td>
              {/each}
            </tr>
            <tr>
              <td class="lc-compare-td">🧪 Phosphorus (%)</td>
              {#each items as item}
                <td class="lc-compare-td">{item.nutrition?.phosphorus ?? '—'}</td>
              {/each}
            </tr>
          </tbody>
        </table>
      </div>
      <div class="mt-6">
        <button
          class="lc-empty-btn"
          on:click={() => {
            compareStore.clear();
            window.location.href = '/';
          }}
        >
          Xóa tất cả &amp; quay lại
        </button>
      </div>
    {/if}
  </div>
</div>

<style>
  .lc-empty-state {
    @apply text-center py-10;
  }
  .lc-empty-btn {
    @apply mt-4 w-full py-2 text-sm rounded-md min-h-[44px];
    background: var(--lc-cta, #fbab45);
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 500;
  }
  .lc-compare-table-wrap {
    @apply mt-4;
  }
  /* Khung so sánh: cột thuộc tính hẹp (80px) để 2 sản phẩm đủ chỗ trên 393px. */
  .lc-compare-th,
  .lc-compare-td {
    border: 1px solid #e5e7eb;
  }
  .lc-compare-th {
    @apply text-[11px] font-medium text-gray-600 bg-gray-50;
    padding: 6px 8px;
    line-height: 15px;
  }
  .lc-compare-td {
    @apply text-[12px] text-text bg-white;
    padding: 6px 8px;
    line-height: 17px;
  }
  .lc-compare-table th:first-child,
  .lc-compare-table td:first-child {
    width: 80px;
  }
  .lc-compare-remove {
    @apply text-[11px] px-1;
  }
</style>
