import { writable } from 'svelte/store';

/**
 * Trạng thái UI của luồng so sánh (popup khác loại + picker), dùng chung
 * giữa ProductCard (mở) và CompareBar (render). Không persist.
 */
export interface CompareUiState {
  conflictOpen: boolean;
  pickerOpen: boolean;
}

export const compareUiStore = writable<CompareUiState>({
  conflictOpen: false,
  pickerOpen: false,
});

export function openCompareConflict() {
  compareUiStore.update((s) => ({ ...s, conflictOpen: true }));
}

export function closeCompareUi() {
  compareUiStore.set({ conflictOpen: false, pickerOpen: false });
}

export function openComparePicker() {
  compareUiStore.update((s) => ({ ...s, pickerOpen: true }));
}
