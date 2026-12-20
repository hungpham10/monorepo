<script lang="ts">
  import type { FilterOption } from '../../lib/mocks/filters';

  export let category: string;
  export let options: FilterOption[];
  export let selected: string[] = [];
  export let onToggle: (value: string) => void = () => {};

  function isSelected(value: string) {
    return selected.includes(value);
  }

  function handleToggle(value: string) {
    if (isSelected(value)) {
      onToggle(value);
    } else {
      onToggle(value);
    }
  }
</script>

<div class="lc-checkbox-group">
  <p class="lc-section-title mb-2">{category}</p>
  <div class="lc-checkbox-list">
    {#each options as option}
      <label class="lc-checkbox-label">
        <input
          type="checkbox"
          class="lc-checkbox"
          checked={isSelected(option.value)}
          on:change={() => handleToggle(option.value)}
        />
        <span class="lc-checkbox-text">{option.label}</span>
      </label>
    {/each}
  </div>
</div>

<style>
  .lc-checkbox-group {
    @apply w-full max-w-[393px] mx-auto px-4 mt-4;
  }
  .lc-checkbox-list {
    @apply flex flex-col gap-[33px];
  }
  .lc-checkbox-label {
    @apply flex items-center gap-2 p-0 border-b border-gray-100 py-[3px] min-h-[21px] cursor-pointer;
  }
  .lc-checkbox-label:hover {
    @apply bg-gray-50;
  }
  .lc-checkbox {
    @apply w-[16px] h-[16px] rounded text-primary border-gray-300 focus:ring-primary;
  }
  .lc-checkbox-text {
    @apply text-sm text-text leading-5;
  }
</style>
