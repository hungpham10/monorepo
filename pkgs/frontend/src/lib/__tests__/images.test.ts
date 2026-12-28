import { describe, it, expect, afterEach, vi } from 'vitest';
import { cdnImage, imageUrl } from '../images';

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

describe('lib/images.cdnImage', () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it('builds an absolute wsrv.nl URL with w/h/output/q', () => {
    expect(
      cdnImage('/media/a.webp', 'https://shop.example', {
        width: 300,
        height: 200,
        quality: 75,
      }),
    ).toBe(
      'https://wsrv.nl/?url=https%3A%2F%2Fshop.example%2Fmedia%2Fa.webp&w=300&h=200&output=webp&q=75',
    );
  });

  it('bypasses same-origin /img/ edge filemap by default', () => {
    expect(cdnImage('/img/products/a.webp', 'https://shop.example')).toBe(
      '/img/products/a.webp',
    );
  });

  it('keeps absolute src in the url param and defaults format/quality', () => {
    expect(cdnImage('https://cdn.example.com/a.jpg', 'https://shop.example')).toBe(
      'https://wsrv.nl/?url=https%3A%2F%2Fcdn.example.com%2Fa.jpg&output=webp&q=80',
    );
  });

  it('returns empty/data URIs unchanged', () => {
    expect(cdnImage('', 'https://shop.example')).toBe('');
    expect(cdnImage('data:image/png;base64,xx', 'https://shop.example')).toBe(
      'data:image/png;base64,xx',
    );
  });

  it('skips SVG unless another format is requested', () => {
    expect(cdnImage('/images/a.svg', 'https://shop.example')).toBe('/images/a.svg');
    expect(cdnImage('/images/a.svg', 'https://shop.example', { format: 'svg' })).toBe(
      '/images/a.svg',
    );
    expect(cdnImage('/images/a.svg', 'https://shop.example', { format: 'png' })).toContain(
      'output=png',
    );
  });

  it('can be disabled and configured via env', () => {
    vi.stubEnv('PUBLIC_IMAGE_PROXY', 'none');
    expect(cdnImage('/media/a.webp', 'https://shop.example')).toBe('/media/a.webp');
    vi.unstubAllEnvs();

    vi.stubEnv('PUBLIC_IMAGE_PROXY_BASE', 'https://img-proxy.example/');
    expect(cdnImage('/media/a.webp', 'https://shop.example')).toContain(
      'https://img-proxy.example/?url=',
    );
  });

  it('bypasses configured protected prefixes', () => {
    vi.stubEnv('PUBLIC_IMAGE_PROXY_BYPASS_PREFIXES', '/img/staff/,/img/private/');
    expect(cdnImage('/img/staff/a.webp', 'https://shop.example')).toBe('/img/staff/a.webp');
    expect(cdnImage('/media/a.webp', 'https://shop.example')).toContain('wsrv.nl');
  });
});
