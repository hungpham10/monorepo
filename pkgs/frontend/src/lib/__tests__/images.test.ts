import { describe, it, expect } from 'vitest';
import { imageUrl } from '../images';

describe('lib/images.imageUrl', () => {
  it('prefixes bare keys with /img/', () => {
    expect(imageUrl('products/a.webp')).toBe('/img/products/a.webp');
    expect(imageUrl('royal-canin.jpg')).toBe('/img/royal-canin.jpg');
  });

  it('keeps same-origin paths and /img/ paths as-is', () => {
    expect(imageUrl('/img/products/a.webp')).toBe('/img/products/a.webp');
    expect(imageUrl('/images/royal-canin.jpg')).toBe('/images/royal-canin.jpg');
    expect(imageUrl('/products/a.webp')).toBe('/products/a.webp');
  });

  it('passes through absolute and data URLs', () => {
    expect(imageUrl('https://cdn.example.com/a.jpg')).toBe('https://cdn.example.com/a.jpg');
    expect(imageUrl('data:image/png;base64,xx')).toBe('data:image/png;base64,xx');
  });

  it('maps nullish/empty to empty string', () => {
    expect(imageUrl(null)).toBe('');
    expect(imageUrl(undefined)).toBe('');
    expect(imageUrl('')).toBe('');
  });
});
