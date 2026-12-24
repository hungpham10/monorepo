<script lang="ts">
  import { onMount } from 'svelte';
  import {
    CURRENCY_NAMES,
    clientInvestingApiFetch,
    formatMoney,
    type ExchangeRateRow,
  } from '../../lib/investing';

  // Port từ finpathvn `components/bank/ExchangeRate.svelte`: bảng tỷ giá
  // Vietcombank hôm nay + thẻ xu hướng 30 ngày. Bản gốc gọi endpoint
  // `/exchange-rate?date=`; mono dùng `sys_api_map` của tenant
  // (`get-exchange-rate-from-vcb`, đã cấu hình URL/parser/ttl trong DB).
  export let slug = 'findaily';

  interface ExchangeItem {
    code: string;
    name: string;
    cash: string;
    sell: string;
  }
  interface HistoryPoint {
    date: string;
    cash: number;
    sell: number;
  }

  // Dữ liệu demo cho dev/offline khi `sys_api_map` chưa trả về (findaily.local).
  // Production có api_map thì dùng dữ liệu thật; nhánh này không chạy.
  const DEMO_RATES: Array<{ code: string; name: string; cash: number; sell: number }> = [
    { code: 'USD', name: 'Đô la Mỹ', cash: 26090, sell: 26440 },
    { code: 'EUR', name: 'Euro', cash: 29404.57, sell: 30954.73 },
    { code: 'GBP', name: 'Bảng Anh', cash: 33889.27, sell: 35327.8 },
    { code: 'JPY', name: 'Yên Nhật', cash: 157.77, sell: 167.79 },
    { code: 'AUD', name: 'Đô la Úc', cash: 17990.12, sell: 18753.77 },
    { code: 'SGD', name: 'Đô la Singapore', cash: 19879.58, sell: 20764.93 },
    { code: 'CNY', name: 'Nhân dân tệ', cash: 3620, sell: 3720 },
  ];

  function demoHistory(baseCash: number, baseSell: number): HistoryPoint[] {
    const now = Date.now();
    const points: HistoryPoint[] = [];
    for (let i = 29; i >= 0; i -= 1) {
      const d = new Date(now);
      d.setDate(d.getDate() - i);
      const wave = Math.sin(i / 3.5) * 0.004 + Math.sin(i / 7.1) * 0.002;
      points.push({
        date: `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`,
        cash: Math.round(baseCash * (1 + wave)),
        sell: Math.round(baseSell * (1 + wave)),
      });
    }
    return points;
  }

  let exchangeData: ExchangeItem[] = [];
  let currentDate = '';
  let isLoading = true;
  let isRefreshing = false;
  let focusedCurrency: ExchangeItem | null = null;

  let historyCache: Record<string, HistoryPoint[]> = {};
  let currentTrendPoints = '';

  let currentPage = 1;
  const itemsPerPage = 6;
  let totalPages = 1;
  let pagedData: ExchangeItem[] = [];

  function dateString(d: Date): string {
    return `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
  }

  function currentDateTime(): string {
    const today = new Date();
    return (
      today.toLocaleDateString('vi-VN') +
      ' ' +
      today.toLocaleTimeString('vi-VN', { hour: '2-digit', minute: '2-digit' })
    );
  }

  function updatePagedData() {
    totalPages = Math.max(1, Math.ceil(exchangeData.length / itemsPerPage));
    if (currentPage > totalPages) currentPage = 1;
    const startIndex = (currentPage - 1) * itemsPerPage;
    pagedData = exchangeData.slice(startIndex, startIndex + itemsPerPage);
  }

  function generateTrendPoints(currencyCode: string) {
    const history = historyCache[currencyCode];
    if (!history || history.length < 2) {
      currentTrendPoints = '';
      return;
    }

    const values = history.map((h) => h.cash);
    const min = Math.min(...values);
    const max = Math.max(...values);
    const range = max - min === 0 ? 1 : max - min;

    const width = 300;
    const height = 70;
    const padding = 5;

    const points = history.map((item, index) => {
      const x = (index / (history.length - 1)) * width;
      const y = height - padding - ((item.cash - min) / range) * (height - 2 * padding);
      return `${x},${y}`;
    });

    currentTrendPoints = `M ${points.join(' L ')}`;
  }

  async function loadRates() {
    const now = new Date();
    const dateStrings: string[] = [];
    for (let i = 0; i < 30; i++) {
      const d = new Date(now);
      d.setDate(now.getDate() - i);
      dateStrings.push(dateString(d));
    }

    const allResults = await Promise.all(
      dateStrings.map((date) =>
        clientInvestingApiFetch<{ query?: ExchangeRateRow[] }>(
          slug,
          'get-exchange-rate-from-vcb',
          { date },
        ),
      ),
    );

    const cache: Record<string, HistoryPoint[]> = {};
    // Lặp từ quá khứ (30 ngày trước) về hiện tại để đường xu hướng đúng thứ tự.
    for (let i = allResults.length - 1; i >= 0; i--) {
      const resData = allResults[i];
      if (!resData?.query) continue;
      for (const item of resData.query) {
        const code = String(item.currencyCode ?? '');
        const cashVal = parseFloat(String(item.cash ?? ''));
        const sellVal = parseFloat(String(item.sell ?? ''));
        if (code && !Number.isNaN(cashVal) && cashVal !== 0) {
          if (!cache[code]) cache[code] = [];
          cache[code].push({ date: dateStrings[i], cash: cashVal, sell: sellVal });
        }
      }
    }

    const latest = allResults[0]?.query ?? [];
    const validRates = latest.filter((item) => {
      if (!item.cash) return false;
      const cashVal = parseFloat(String(item.cash));
      return !Number.isNaN(cashVal) && cashVal !== 0;
    });

    if (
      validRates.length === 0 &&
      typeof window !== 'undefined' &&
      ['localhost', '127.0.0.1', 'findaily.local'].includes(window.location.hostname)
    ) {
      // Dev/offline: api_map chưa trả dữ liệu → hiển thị bảng demo để UI còn
      // đối chiếu được. Production có api_map sẽ dùng dữ liệu thật.
      exchangeData = DEMO_RATES.map((r) => ({
        code: r.code,
        name: r.name,
        cash: formatMoney(r.cash),
        sell: formatMoney(r.sell),
      }));
      historyCache = {};
      for (const r of DEMO_RATES) historyCache[r.code] = demoHistory(r.cash, r.sell);
      currentDate = currentDateTime();
      updatePagedData();
      focusedCurrency = exchangeData[0] ?? null;
      if (focusedCurrency) generateTrendPoints(focusedCurrency.code);
      return;
    }

    exchangeData = validRates.map((item) => {
      const code = String(item.currencyCode ?? '');
      return {
        code,
        name: CURRENCY_NAMES[code] || 'Ngoại tệ khác',
        cash: formatMoney(item.cash),
        sell: formatMoney(item.sell),
      };
    });
    historyCache = cache;
    currentDate = currentDateTime();

    updatePagedData();

    const currentCode = focusedCurrency ? focusedCurrency.code : 'USD';
    focusedCurrency =
      exchangeData.find((i) => i.code === currentCode) ?? exchangeData[0] ?? null;
    if (focusedCurrency) generateTrendPoints(focusedCurrency.code);
  }

  onMount(async () => {
    try {
      await loadRates();
    } finally {
      isLoading = false;
    }
  });

  async function handleRefresh() {
    if (isRefreshing) return;
    isRefreshing = true;
    try {
      await loadRates();
    } finally {
      isRefreshing = false;
    }
  }

  function handleSelectCurrency(currency: ExchangeItem) {
    focusedCurrency = currency;
    generateTrendPoints(currency.code);
  }

  function goToPage(page: number) {
    if (page >= 1 && page <= totalPages) {
      currentPage = page;
      updatePagedData();
    }
  }
</script>

<section id="exchange-rates" class="max-w-[1200px] w-full mx-auto px-4 py-3">
  <header class="p-6 border-gray-100 bg-white">
    <div class="flex flex-col sm:flex-row sm:items-center justify-between mb-8 gap-4">
      <div>
        <div class="flex items-center gap-2">
          <h2 class="text-3xl font-bold text-gray-900 tracking-tight">
            Tỷ giá ngoại tệ Vietcombank
          </h2>
        </div>
        <p class="text-sm text-gray-900 mt-1 py-3">
          Dữ liệu mua bán ngoại tệ kèm xu hướng thị trường 30 ngày qua bộ lọc thực tế
        </p>
      </div>

      <div class="flex items-center gap-3 self-start sm:self-auto">
        <div class="text-xs text-gray-900 bg-gray-100/80 px-3 py-1.5 rounded-md">
          Cập nhật: {currentDate || 'Đang tải...'}
        </div>

        <button
          on:click={handleRefresh}
          disabled={isLoading || isRefreshing}
          class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-white border border-gray-200 text-xs font-semibold text-gray-600 hover:bg-gray-50 active:bg-gray-100/70 disabled:opacity-50 disabled:cursor-not-allowed shadow-sm transition-all"
          title="Cập nhật giá mới"
          type="button"
        >
          <svg
            xmlns="http://www.w3.org/2000/svg"
            class="w-3.5 h-3.5 text-gray-500 {isRefreshing ? 'animate-spin text-blue-600' : ''}"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            stroke-width="2.5"
          >
            <path stroke-linecap="round" stroke-linejoin="round" d="M4 4v5h.582m15.356 2A8.001 8.001 0 1121.253 8H18" />
          </svg>
          <span>{isRefreshing ? 'Đang làm mới...' : 'Làm mới'}</span>
        </button>
      </div>
    </div>
  </header>

  {#if isLoading}
    <div class="flex justify-center items-center py-20 text-gray-900 gap-2">
      <div class="w-5 h-5 border-2 border-blue-600 border-t-transparent rounded-full animate-spin"></div>
      <span>Đang cấu hình dữ liệu và phân tích xu hướng 30 ngày...</span>
    </div>
  {:else}
    <div class="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
      <div class="lg:col-span-5 sticky top-3">
        {#if focusedCurrency}
          <div class="bg-white rounded-3xl border border-gray-100 p-6 shadow-[0_8px_30px_rgba(0,0,0,0.02)] transition-all">
            <div class="flex items-center justify-between mb-4">
              <span class="text-xs font-bold uppercase tracking-wider text-blue-600 bg-blue-50 px-2.5 py-1 rounded-md">
                XU HƯỚNG 30 NGÀY
              </span>
              <div class="w-8 h-8 rounded-full bg-blue-50 text-blue-500 flex items-center justify-center">
                <svg xmlns="http://www.w3.org/2000/svg" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 7h8m0 0v8m0-8l-8 8-4-4-6 6" />
                </svg>
              </div>
            </div>

            <h3 class="text-2xl font-bold text-gray-800 tracking-tight">
              {focusedCurrency.name} · {focusedCurrency.code}/VND
            </h3>

            <div class="flex items-baseline gap-8 mt-5 mb-6 flex-wrap">
              <div class="flex flex-col">
                <span class="text-[11px] text-gray-900 font-medium uppercase tracking-wider">MUA VÀO</span>
                <span class="text-2xl md:text-3xl font-extrabold text-gray-900 tracking-tighter mt-1">
                  {focusedCurrency.cash}
                </span>
              </div>

              <div class="flex flex-col">
                <span class="text-[11px] text-gray-900 font-medium uppercase tracking-wider">BÁN RA</span>
                <span class="text-2xl md:text-3xl font-extrabold text-sky-600 tracking-tighter mt-1">
                  {focusedCurrency.sell}
                </span>
              </div>
            </div>

            <div class="w-full bg-gray-50/70 rounded-2xl border border-gray-100 p-4 flex flex-col justify-between">
              <div class="flex justify-between items-center mb-2">
                <span class="text-[11px] text-gray-900 font-semibold uppercase tracking-wider">Biểu đồ mua tiền mặt (30 ngày)</span>
              </div>

              <div class="h-[80px] w-full flex items-center justify-center pt-2">
                {#if currentTrendPoints}
                  <svg class="w-full h-full overflow-visible" viewBox="0 0 300 70" preserveAspectRatio="none">
                    <line x1="0" y1="65" x2="300" y2="65" stroke="#f1f5f9" stroke-width="1" />
                    <line x1="0" y1="5" x2="300" y2="5" stroke="#f1f5f9" stroke-width="1" />
                    <path
                      d={currentTrendPoints}
                      fill="none"
                      stroke="#2563eb"
                      stroke-width="2.5"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    />
                  </svg>
                {:else}
                  <span class="text-xs text-gray-900 italic">Không có dữ liệu lịch sử</span>
                {/if}
              </div>

              <div class="flex justify-between text-[10px] text-gray-900 mt-2 font-medium">
                <span>30 ngày trước</span>
                <span>Hôm nay</span>
              </div>
            </div>
          </div>
        {/if}
      </div>

      <div class="lg:col-span-7 bg-white rounded-3xl border border-gray-100 shadow-[0_8px_30px_rgba(0,0,0,0.02)] overflow-hidden">
        <div class="overflow-x-auto">
          <table class="w-full text-left border-collapse">
            <thead>
              <tr class="bg-gray-50/70 border-b border-gray-100 text-xs font-bold uppercase tracking-wider text-gray-500">
                <th class="py-4 px-6">NGOẠI TỆ</th>
                <th class="py-4 px-4 text-right text-gray-800">MUA VÀO</th>
                <th class="py-4 px-6 text-right text-sky-600">BÁN RA</th>
              </tr>
            </thead>
            <tbody class="text-sm divide-y divide-gray-50">
              {#each pagedData as item}
                <tr
                  class="hover:bg-blue-50/30 transition-colors cursor-pointer group
                         {focusedCurrency?.code === item.code ? 'bg-blue-50/40' : ''}"
                  on:click={() => handleSelectCurrency(item)}
                >
                  <td class="py-4 px-6 flex items-center gap-3">
                    <div class="w-8 h-8 rounded-full bg-gray-100 text-gray-700 font-bold text-xs flex items-center justify-center shrink-0
                                group-hover:bg-blue-100 group-hover:text-blue-700 transition-colors
                                {focusedCurrency?.code === item.code ? 'bg-blue-100 text-blue-700' : ''}">
                      {item.code.substring(0, 2)}
                    </div>
                    <div class="flex flex-col">
                      <span class="font-bold text-gray-800 text-[15px] group-hover:text-blue-600 transition-colors
                                   {focusedCurrency?.code === item.code ? 'text-blue-600' : ''}">
                        {item.code}
                      </span>
                      <span class="text-xs text-gray-900">{item.name}</span>
                    </div>
                  </td>

                  <td class="py-4 px-4 text-right font-semibold text-gray-900 text-[15px] md:text-[16px]">
                    {item.cash}
                  </td>

                  <td class="py-4 px-6 text-right font-bold text-sky-600 text-[15px] md:text-[16px]">
                    {item.sell}
                  </td>
                </tr>
              {/each}
              {#if pagedData.length === 0}
                <tr>
                  <td colspan="3" class="py-10 px-6 text-center text-sm text-gray-500 italic">
                    Chưa tải được dữ liệu tỷ giá ngoại tệ.
                  </td>
                </tr>
              {/if}
            </tbody>
          </table>
        </div>

        {#if totalPages > 1}
          <div class="flex items-center justify-between px-6 py-4 border-t border-gray-100 bg-gray-50/30 text-xs">
            <span class="text-gray-500">
              Hiển thị trang <strong class="text-gray-700">{currentPage}</strong> trên <strong class="text-gray-700">{totalPages}</strong> trang
            </span>
            <div class="flex items-center gap-1">
              <button
                class="px-3 py-1.5 rounded-lg border border-gray-200 bg-white font-medium text-gray-600 hover:bg-gray-50 disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
                on:click={() => goToPage(currentPage - 1)}
                disabled={currentPage === 1}
                type="button"
              >
                Trước
              </button>

              {#each Array(totalPages) as _, index}
                <button
                  class="w-8 h-8 rounded-lg font-medium transition-colors
                         {currentPage === index + 1
                           ? 'bg-blue-600 text-white'
                           : 'border border-gray-200 bg-white text-gray-600 hover:bg-gray-50'}"
                  on:click={() => goToPage(index + 1)}
                  type="button"
                >
                  {index + 1}
                </button>
              {/each}

              <button
                class="px-3 py-1.5 rounded-lg border border-gray-200 bg-white font-medium text-gray-600 hover:bg-gray-50 disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
                on:click={() => goToPage(currentPage + 1)}
                disabled={currentPage === totalPages}
                type="button"
              >
                Sau
              </button>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</section>
