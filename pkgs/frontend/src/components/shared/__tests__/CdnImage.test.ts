import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/svelte';
import CdnImage from '../CdnImage.svelte';

describe('CdnImage.svelte', () => {
  it('renders lazy img with width/height and class attributes', () => {
    const { getByAltText } = render(CdnImage, {
      props: {
        src: '/media/a.webp',
        alt: 'Sản phẩm',
        width: 130,
        height: 130,
        class: 'lc-product-card-img',
      },
    });
    const img = getByAltText('Sản phẩm');
    expect(img.getAttribute('loading')).toBe('lazy');
    expect(img.getAttribute('decoding')).toBe('async');
    expect(img.getAttribute('width')).toBe('130');
    expect(img.getAttribute('height')).toBe('130');
    expect(img.getAttribute('class')).toBe('lc-product-card-img');
    expect(img.getAttribute('src')).toContain('wsrv.nl');
    expect(img.getAttribute('src')).toContain('w=130');
    expect(img.getAttribute('src')).toContain('h=130');
  });

  it('keeps same-origin /img/ edge filemap URLs untouched', () => {
    const { getByAltText } = render(CdnImage, {
      props: { src: '/img/products/a.webp', alt: 'Sản phẩm' },
    });
    expect(getByAltText('Sản phẩm').getAttribute('src')).toBe('/img/products/a.webp');
  });
});
