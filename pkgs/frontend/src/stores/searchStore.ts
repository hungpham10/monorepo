import { writable, type Writable } from 'svelte/store';
import type { Product } from '../lib/mocks/products';

export interface SearchState {
  results: Product[];
  searched: boolean;
}

export const searchStore: Writable<SearchState> = writable({
  results: [],
  searched: false,
});
