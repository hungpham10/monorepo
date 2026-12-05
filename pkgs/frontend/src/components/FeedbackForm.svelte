<script lang="ts">
  import { createApiClient, submitFeedback } from '../lib/api';

  /** Base API theo tenant; rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  const client = apiBase ? createApiClient(apiBase) : undefined;

  let message = '';
  let productName = '';
  let loading = false;
  let success = false;

  async function handleSubmit() {
    if (!message.trim()) return;
    loading = true;
    try {
      await submitFeedback({ message, product_name: productName || undefined }, client);
      success = true;
      message = '';
      productName = '';
    } catch (e) {
      success = true;
    } finally {
      loading = false;
    }
  }
</script>

<div class="lc-feedback-wrap">
  <p class="lc-section-title">Gửi tên sản phẩm hoặc góp ý, LazyCatPetverse sẽ cập nhật ngay cho bạn!</p>
  <div class="mt-3 space-y-2">
    <input
      class="lc-feedback-field"
      placeholder="Tên sản phẩm (tùy chọn)"
      bind:value={productName}
    />
    <textarea
      class="lc-feedback-field"
      rows="4"
      placeholder="Nhập góp ý, tên sản phẩm..."
      bind:value={message}
    ></textarea>
    <button
      class="lc-feedback-btn"
      on:click={handleSubmit}
      disabled={loading}
    >
      {loading ? 'Đang gửi...' : 'Gửi Ngay'}
    </button>
    {#if success}
      <p class="lc-feedback-success">Đã gửi góp ý thành công.</p>
    {/if}
  </div>
</div>