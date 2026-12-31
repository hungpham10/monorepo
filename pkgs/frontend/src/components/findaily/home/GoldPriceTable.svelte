<script lang="ts">
  import { onMount } from 'svelte';
  import GoldPriceCell from './GoldPriceCell.svelte';
  import GoldSparkline from './GoldSparkline.svelte';
  import { GOLD_PRICE_DEGREE, clientInvestingV2Fetch } from '../../../lib/investing';
  import { type HomeGoldRow } from '../../../lib/findaily-home';

  // Port từ thiết kế Figma (frame 2:310–2:342): bảng giá vàng thương hiệu
  // quốc gia, 5 dòng/trang + phân trang. Dữ liệu SSR kèm theo props; poller
  // mỗi 30 giây cập nhật giá qua custom event `gold-price-update`.
  export let rows: HomeGoldRow[] = [];
  export let productIds: number[] = [];
  export let slug = 'findaily';
  export let host = 'localhost';
  /** Ngày của cột HÔM NAY / HÔM QUA (d/M/yyyy), SSR truyền vào. */
  export let today = '';
  export let yesterday = '';
  let currentPage = 1;
  const pageSize = 5;

  $: totalPages = Math.max(1, Math.ceil(rows.length / pageSize));
  $: if (currentPage > totalPages) currentPage = 1;
  $: paged = rows.slice((currentPage - 1) * pageSize, currentPage * pageSize);

  function goToPage(page: number) {
    if (page >= 1 && page <= totalPages) currentPage = page;
  }
  function nextPage() {
    if (currentPage < totalPages) currentPage += 1;
  }
  function prevPage() {
    if (currentPage > 1) currentPage -= 1;
  }

  onMount(() => {
    if (productIds.length === 0) return;
    const interval = setInterval(async () => {
      try {
        const ids = productIds.join(',');
        const res = await clientInvestingV2Fetch<ByProductsResponse>(
          slug,
          `/prices/by-products/${ids}?degree=${GOLD_PRICE_DEGREE}`,
        );
        const data = res?.prices?.data ?? {};
        const updates: Record<number, { buy: number; sell: number; diffBuyPct: number | null; diffSellPct: number | null }> = {};
        for (const [id, v] of Object.entries(data)) {
          updates[Number(id)] = {
            buy: v.buy ?? 0,
            sell: v.sell ?? 0,
            diffBuyPct: v.diffBuyPct ?? null,
            diffSellPct: v.diffSellPct ?? null,
          };
        }
        if (Object.keys(updates).length > 0) {
          window.dispatchEvent(new CustomEvent('gold-price-update', { detail: updates }));
        }
      } catch {
        /* bỏ qua lỗi polling, giữ giá SSR */
      }
    }, 30000);
    return () => clearInterval(interval);
  });
</script>

<section id="prices" class="max-w-[1200px] w-full mx-auto px-4 py-3">
  <header class="p-6 border-gray-100 bg-white">
    <div class="flex items-start justify-between gap-6">
      <div>
        <h2 class="text-3xl font-bold text-gray-900 mt-1">
          Giá vàng thương hiệu quốc gia hôm nay
        </h2>
        <p class="text-sm text-gray-900 mt-1">
          Đơn vị: triệu đồng/chỉ • Cập nhật
          <span class="current-date font-medium text-gray-700"></span>
        </p>
      </div>
    </div>
  </header>

  <div class="bg-white border border-gray-200 rounded-3xl overflow-hidden">
    <div class="w-full overflow-x-auto selection:bg-transparent custom-scrollbar">
      <table class="w-full border-collapse">
        <thead class="bg-white sticky top-0 z-30 border-b-2 border-gray-200 text-xs md:text-sm">
          <tr class="bg-gray-50 border-t border-gray-200">
            <th rowspan="2" class="sticky left-0 z-20 bg-gray-50 px-6 py-4 text-left font-semibold text-gray-900 w-1/3 border-r border-gray-200">
              LOẠI VÀNG
            </th>
            <th colspan="2" class="px-4 py-4 text-center font-semibold text-gray-900 border-r border-gray-200">
              HÔM NAY<br/><span class="text-[10px] md:text-xs font-normal text-gray-500">{today}</span>
            </th>
            <th colspan="2" class="hidden md:table-cell px-4 py-4 text-center font-semibold text-gray-900 border-r border-gray-200">
              HÔM QUA<br/><span class="text-[10px] md:text-xs font-normal text-gray-500">{yesterday}</span>
            </th>
            <th rowspan="2" class="hidden md:table-cell px-6 py-4 text-right font-semibold text-gray-900">
              XU HƯỚNG<br/><span class="text-[10px] md:text-xs font-normal text-gray-500">(7 ngày)</span>
            </th>
          </tr>
          <tr class="bg-gray-50 text-[11px] md:text-xs font-semibold md:font-medium text-gray-900 border-b border-gray-200">
            <th class="px-4 py-3 md:py-2.5 text-right text-gray-900 border-r border-gray-200">MUA VÀO</th>
            <th class="px-4 py-3 md:py-2.5 text-right text-gray-900 border-r border-gray-200">BÁN RA</th>
            <th class="px-4 py-3 md:py-2.5 hidden md:table-cell text-gray-900 text-right border-r border-gray-200">MUA VÀO</th>
            <th class="px-4 py-3 md:py-2.5 hidden md:table-cell text-gray-900 text-right border-r border-gray-200">BÁN RA</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-gray-100">
          {#each paged as item, index}
            <tr
              class="border-b border-gray-100 hover:bg-gray-50/50 transition-colors group"
            >
              <td class="p-2 md:p-4 pl-3 md:pl-6 align-middle w-[40%] md:w-1/3">
                <div class="flex items-center gap-2 md:gap-3">
                  <div class="w-7 h-7 md:w-10 md:h-10 rounded-full bg-sky-100 text-sky-700 flex items-center justify-center font-bold text-[10px] md:text-xs tracking-tight shrink-0">
                    {item.brandCode}
                  </div>
                  <div class="flex flex-col">
                    <span class="font-semibold text-gray-800 text-[14px] md:text-[17px] group-hover:text-blue-600 transition-colors leading-tight break-words">
                      {item.name}
                    </span>
                    <span class="text-[10px] md:text-xs text-gray-400 mt-0.5 whitespace-nowrap">
                      Triệu đồng/chỉ
                    </span>
                  </div>
                </div>
              </td>

              <td class="p-3 md:p-4 text-right font-semibold text-gray-900 text-[16px] md:text-[17px]">
                <GoldPriceCell
                  index={index}
                  productId={item.productId}
                  type="buy"
                  initialPrice={item.buy}
                  initialDiffPct={item.diffBuyPct}
                  initialYesterday={item.yesterdayBuy}
                />
              </td>

              <td class="p-3 md:p-4 text-right font-bold text-sky-600 text-[16px] md:text-[17px]">
                <GoldPriceCell
                  index={index}
                  productId={item.productId}
                  type="sell"
                  initialPrice={item.sell}
                  initialDiffPct={item.diffSellPct}
                  initialYesterday={item.yesterdaySell}
                />
              </td>

              <td class="hidden md:table-cell p-4 text-right text-gray-500 font-medium text-[16px] md:text-[17px]">
                <GoldPriceCell index={index} type="buy" initialPrice={item.yesterdayBuy ?? '---'} />
              </td>

              <td class="hidden md:table-cell p-4 text-right text-gray-500 font-medium text-[16px] md:text-[17px]">
                <GoldPriceCell index={index} type="sell" initialPrice={item.yesterdaySell ?? '---'} />
              </td>

              <td class="hidden sm:table-cell p-3 md:p-4 pr-4 md:pr-6 align-middle">
                <div class="flex items-center justify-end gap-2 md:gap-4 min-w-[120px] md:min-w-[160px]">
                  <div class="w-14 md:w-20 opacity-90 block">
                    <GoldSparkline data={item.trendData} />
                  </div>
                  <div
                    class={`flex items-center gap-0.5 md:gap-1 px-1.5 md:px-2.5 py-1 rounded-md text-[11px] md:text-xs font-bold shrink-0 ${trendBadgeClass(item.trendPct)}`}
                  >
                    <span>{trendIcon(item.trendPct)}</span>
                    <span>{formatPct(item.trendPct)}</span>
                  </div>
                </div>
              </td>
            </tr>
          {:else}
            <tr>
              <td colspan="6" class="p-10 text-center text-gray-900 italic">
                Đang tải dữ liệu thị trường...
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <div class="px-6 py-4 bg-gray-50/50 border-t border-gray-100 flex items-center gap-2 text-xs text-gray-900 font-medium">
      <svg xmlns="http://www.w3.org/2000/svg" class="w-4 h-4 text-gray-900 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
        <path stroke-linecap="round" stroke-linejoin="round" d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z" />
      </svg>
      <span>Thông tin giá vàng trên đây chỉ mang tính chất tham khảo và có thể thay đổi tùy thuộc vào biến động thực tế của thị trường.</span>
    </div>

    {#if totalPages > 1}
      <div class="px-6 py-4 bg-gray-50 border-t border-gray-100 flex items-center justify-between">
        <button
          class="border px-3 py-1.5 rounded-md text-gray-600 hover:bg-gray-100 disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
          on:click={() => prevPage()}
          disabled={currentPage === 1}
          type="button"
        >
          Trước
        </button>
        <span class="text-gray-500">
          Trang <strong class="text-gray-700">{currentPage}</strong> trên <strong class="text-gray-700">{totalPages}</strong>
        </span>
        <button
          class="border px-3 py-1.5 rounded-md text-gray-600 hover:bg-gray-100 disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
          on:click={() => nextPage()}
          disabled={currentPage === totalPages}
          type="button"
        >
          Sau
        </button>
      </div>
    {/if}
  </div>
</section>

<script lang="ts" context="module">
  export function trendBadgeClass(pct: number | null): string {
    if (pct == null) return 'bg-yellow-50 text-yellow-700';
    return pct > 0 ? 'bg-green-50 text-green-700' : 'bg-red-50 text-red-600';
  }
  export function trendIcon(pct: number | null): string {
    if (pct == null) return '→';
    return pct > 0 ? '↗' : pct < 0 ? '↘' : '→';
  }
  export function formatPct(pct: number | null): string {
    if (pct == null) return '—';
    return `${pct >= 0 ? '+' : ''}${pct.toFixed(2)}%`;
  }
</script>
