<script lang="ts">
  import {
    clientInvestingApiFetch,
    formatMoney,
    type ExchangeRateRow,
  } from '../../lib/investing';

  // Tỷ giá Vietcombank hôm nay đọc qua `sys_api_map`
  // (`get-exchange-rate-from-vcb`: URL/parser/ttl cấu hình trong DB).
  // (bản gốc finpathvn tải 30 ngày cho sparkline; ở đây chỉ bảng hiện tại,
  // lịch sử 30 ngày để phase sau khi có endpoint thật ở mono).
  export let slug: string;

  let rows: ExchangeRateRow[] = [];
  let loading = true;
  let error = '';

  async function load() {
    const d = new Date();
    const date = `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
    const res = await clientInvestingApiFetch<{ query?: ExchangeRateRow[] }>(
      slug,
      'get-exchange-rate-from-vcb',
      { date },
    );
    loading = false;
    if (res?.query) {
      rows = res.query.filter((r) => Number(r.cash) !== 0);
    } else {
      error = 'Không tải được tỷ giá ngoại tệ.';
    }
  }
  load();
</script>

<div class="bg-white rounded-2xl border border-border shadow-sm overflow-hidden">
  {#if loading}
    <p class="text-sm text-text-secondary py-10 text-center">Đang tải tỷ giá…</p>
  {:else if error}
    <p class="text-sm text-red-600 bg-red-50 px-4 py-6 text-center">{error}</p>
  {:else if rows.length === 0}
    <p class="text-sm text-text-secondary py-10 text-center">Chưa có dữ liệu tỷ giá hôm nay.</p>
  {:else}
    <div class="overflow-x-auto">
      <table class="w-full text-left border-collapse min-w-[420px]">
        <thead>
          <tr class="bg-slate-50/70 text-[11px] font-bold uppercase tracking-wider text-text-secondary">
            <th class="py-3 px-5">Ngoại tệ</th>
            <th class="py-3 px-4 text-right">Mua tiền mặt</th>
            <th class="py-3 px-4 text-right">Bán ra</th>
          </tr>
        </thead>
        <tbody class="text-sm divide-y divide-border">
          {#each rows as r}
            <tr class="hover:bg-amber-50/40">
              <td class="py-3 px-5 font-semibold">{r.currencyCode ?? '—'}</td>
              <td class="py-3 px-4 text-right font-mono">{formatMoney(r.cash)}</td>
              <td class="py-3 px-4 text-right font-mono font-bold">{formatMoney(r.sell)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</div>
