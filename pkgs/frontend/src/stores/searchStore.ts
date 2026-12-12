import { writable, type Writable } from 'svelte/store';
import type { Product } from '../lib/mocks/products';

export interface SearchState {
  results: Product[];
  searched: boolean;
  /** Tổng khớp phía server (cho header "N Sản phẩm"); 0 trước lần search đầu. */
  total: number;
}

export const searchStore: Writable<SearchState> = writable({
  results: [],
  searched: false,
  total: 0,
});
