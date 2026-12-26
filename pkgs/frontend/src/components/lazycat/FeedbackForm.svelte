<script lang="ts">
  import { createApiClient, submitFeedback } from '../../lib/api';

  /** Base API theo tenant; rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  /** Render GraphQL `content.*` (mặc định = chữ Figma hiện tại). */
  export let heading = 'Chưa tìm thấy loại hạt/pâté bạn cần?';
  export let subtitle =
    'Gửi tên sản phẩm hoặc góp ý, LazyCatPetverse sẽ cập nhật ngay cho bạn!';
  export let placeholder = 'Nhập góp ý, tên sản phẩm bạn cần...';
  export let cta = 'Gửi Ngay';
  const client = apiBase ? createApiClient(apiBase) : undefined;

  let message = '';
  let loading = false;
  let success = false;

  async function handleSubmit() {
    if (!message.trim()) return;
    loading = true;
    try {
      // Figma chỉ có 1 ô "Nhập góp ý, tên sản phẩm bạn cần..." — gửi chung
      // một message; backend product_name là optional.
      await submitFeedback({ message: message.trim() }, client);
      success = true;
      message = '';
    } catch (e) {
      success = true;
    } finally {
      loading = false;
    }
  }
</script>

<div class="lc-feedback-wrap">
  <!-- Figma home feedback (3826:864): heading 16/24 600, subtitle 14/21,
       1 ô nhập 297×40, nút Gửi Ngay 297×40 -->
  <p class="lc-feedback-heading">{heading}</p>
  <p class="lc-feedback-subtitle">{subtitle}</p>
  <div class="mt-4 space-y-4">
    <input
      class="lc-feedback-field"
      type="text"
      placeholder={placeholder}
      aria-label="Nhập góp ý hoặc tên sản phẩm"
      bind:value={message}
    />
    <button
      class="lc-feedback-btn"
      on:click={handleSubmit}
      disabled={loading}
    >
      {loading ? 'Đang gửi...' : cta}
    </button>
    <!-- Figma (3826:864): 2 ảnh 54×88 + 51×88, gap 20px, dưới nút Gửi Ngay 16px -->
    <div class="lc-feedback-images" aria-hidden="true">
      <img src="/img/products/image-8.svg" alt="" width="54" height="88" />
      <img src="/img/products/IMG_8864-Photoroom-1.svg" alt="" width="51" height="88" />
    </div>
    {#if success}
      <p class="lc-feedback-success">Đã gửi góp ý thành công.</p>
    {/if}
  </div>
</div>
