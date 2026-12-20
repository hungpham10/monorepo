<script lang="ts">
  import { onMount } from 'svelte';
  import {
    candleLayout,
    clientInvestingFetch,
    formatPrice,
    type Candle,
  } from '../../lib/investing';

  // Biểu đồ nến SVG thuần (không thêm dependency chart): dữ liệu ban đầu do
  // SSR truyền vào, đổi broker/symbol/resolution thì island fetch lại
  // same-origin qua /api/<slug>/v1/investing/ohcl/candles/... Chỉ báo kỹ
  // thuật (Pine/RSI/MACD...) nằm ở phase sau cùng thư viện chart.
  export let slug: string;
  export let broker = 'simplefx';
  export let symbol = 'XAUUSD';
  export let resolution = '1H';
  export let initialCandles: Candle[] = [];

  let candles: Candle[] = initialCandles;
  let loading = false;
  let error = '';

  const BROKERS = ['simplefx', 'binance', 'dnse', 'ssi', 'vix', 'yahoo'];
  const RESOLUTIONS = ['1m', '5m', '1H', '4H', '1D', '1W'];

  $: rects = candleLayout(candles, 960, 420);
  $: last = candles[candles.length - 1];

  onMount(() => {
    if (candles.length === 0) reload();
  });

  async function reload() {
    loading = true;
    error = '';
    const to = Math.floor(Date.now() / 1000);
    const from = to - 7 * 24 * 3600;
    const qs = new URLSearchParams({
      resolution,
      from: String(from),
      to: String(to),
      limit: '500',
    });
    const res = await clientInvestingFetch<{ ohcl?: Candle[] }>(
      slug,
      `/ohcl/candles/${encodeURIComponent(broker)}/${encodeURIComponent(symbol.toUpperCase())}?${qs}`,
    );
    loading = false;
    if (res?.ohcl) {
      candles = res.ohcl;
    } else {
      error = 'Không tải được dữ liệu nến từ máy chủ.';
    }
  }
</script>

<div class="bg-white rounded-2xl border border-border shadow-sm p-4 md:p-6">
  <div class="flex flex-wrap items-end gap-3 mb-4">
    <label class="text-xs font-semibold uppercase tracking-wider text-text-secondary">
      Broker
      <select bind:value={broker} on:change={reload} class="block mt-1 border border-border rounded-xl px-3 py-2 text-sm font-semibold bg-white">
        {#each BROKERS as b}<option value={b}>{b}</option>{/each}
      </select>
    </label>
    <label class="text-xs font-semibold uppercase tracking-wider text-text-secondary">
      Mã
      <input bind:value={symbol} on:change={reload} class="block mt-1 border border-border rounded-xl px-3 py-2 text-sm font-semibold w-32" />
    </label>
    <label class="text-xs font-semibold uppercase tracking-wider text-text-secondary">
      Khung thời gian
      <select bind:value={resolution} on:change={reload} class="block mt-1 border border-border rounded-xl px-3 py-2 text-sm font-semibold bg-white">
        {#each RESOLUTIONS as r}<option value={r}>{r}</option>{/each}
      </select>
    </label>
    {#if last}
      <p class="text-sm ml-auto">
        Đóng: <strong class="font-mono">{formatPrice(last.c)}</strong>
        <span class={last.c >= last.o ? 'text-emerald-600' : 'text-red-500'}>
          {last.c >= last.o ? '▲' : '▼'}
        </span>
      </p>
    {/if}
  </div>

  {#if error}
    <p class="text-sm text-red-600 bg-red-50 rounded-xl px-4 py-3 mb-4">{error}</p>
  {/if}

  {#if loading}
    <p class="text-sm text-text-secondary py-16 text-center">Đang tải dữ liệu…</p>
  {:else if rects.length === 0}
    <p class="text-sm text-text-secondary py-16 text-center">Chưa có dữ liệu nến cho cặp này.</p>
  {:else}
    <svg viewBox="0 0 960 420" class="w-full h-auto" role="img" aria-label={`Biểu đồ nến ${symbol}`}>
      {#each rects as r}
        <line x1={r.x + 3} x2={r.x + 3} y1={r.wickY1} y2={r.wickY2} stroke={r.up ? '#059669' : '#dc2626'} stroke-width="1.5" />
        <rect x={r.x} y={r.bodyY} width="6" height={r.bodyH} fill={r.up ? '#059669' : '#dc2626'} />
      {/each}
    </svg>
  {/if}
</div>
