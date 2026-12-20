<script lang="ts">
  import { compareUiStore, closeCompareUi } from '../../stores/compareUiStore';
</script>

{#if $compareUiStore.conflictOpen}
  <div class="lc-modal-overlay" on:click={closeCompareUi}></div>
  <div class="lc-modal" role="dialog" aria-modal="true" aria-labelledby="lc-conflict-title">
    <button class="lc-modal-close" on:click={closeCompareUi} aria-label="Đóng">×</button>
    <h2 id="lc-conflict-title" class="lc-modal-title">Không thể so sánh khác loại</h2>
    <p class="lc-modal-text">
      Bạn chỉ có thể so sánh các sản phẩm cùng loại (Ví dụ: Hạt với Hạt hoặc Pate với Pate)
    </p>
    <button class="lc-modal-btn" on:click={closeCompareUi}>Đã Hiểu</button>
  </div>
{/if}

<style>
  .lc-modal-overlay {
    @apply fixed inset-0 bg-black/50 z-[60];
  }
  .lc-modal {
    @apply fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-[61] bg-white rounded-lg p-6 w-[345px] max-w-[calc(100vw-32px)] flex flex-col items-center text-center;
    box-shadow: 0 12px 32px rgb(0 0 0 / 18%);
  }
  .lc-modal-close {
    @apply absolute top-2 right-3 text-2xl leading-none;
    color: var(--lc-ink, #2a4659);
  }
  .lc-modal-title {
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
    color: var(--lc-ink, #2a4659);
    margin-bottom: 8px;
  }
  .lc-modal-text {
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
    color: var(--lc-ink, #2a4659);
    margin-bottom: 16px;
  }
  .lc-modal-btn {
    @apply w-[297px] max-w-full h-[40px] rounded-md;
    background: var(--lc-cta, #fbab45);
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
</style>
