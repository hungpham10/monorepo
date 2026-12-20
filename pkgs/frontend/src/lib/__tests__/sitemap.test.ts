import { describe, expect, it } from 'vitest';
import { absoluteLoc, buildSitemapXml, visibleSitemapEntries } from '../sitemap';

const entries = [
  { loc: '/', freq: 'weekly', priority: 1 },
  { loc: '/blog/a?x=1&y=2', freq: 'monthly', priority: 0.8 },
  { loc: '/', freq: 'weekly', priority: 0.5 },
];

describe('buildSitemapXml', () => {
  it('renders absolute locs, XML-escapes query, dedupes', () => {
    const xml = buildSitemapXml(entries, 'https://petverse.example/');
    expect(xml).toContain('<loc>https://petverse.example/</loc>');
    expect(xml).toContain('<loc>https://petverse.example/blog/a?x=1&amp;y=2</loc>');
    expect(xml).toContain('<changefreq>monthly</changefreq>');
    expect(xml).toContain('<priority>0.8</priority>');
    expect(xml.match(/<url>/g)).toHaveLength(2);
  });

  it('excludes locs under protected prefixes (but not sibling prefixes)', () => {
    const xml = buildSitemapXml(
      [
        { loc: '/blog/draft', freq: 'weekly', priority: 0.5 },
        { loc: '/blog/draft/post', freq: 'weekly', priority: 0.5 },
        { loc: '/blog/draft-2', freq: 'weekly', priority: 0.5 },
      ],
      'https://petverse.example',
      [{ prefix: '/blog/draft', mode: 'protected' }],
    );
    expect(xml).not.toContain('/blog/draft<');
    expect(xml).not.toContain('/blog/draft/post');
    expect(xml).toContain('/blog/draft-2');
  });

  it('visibleSitemapEntries keeps first occurrence', () => {
    expect(visibleSitemapEntries(entries).map((e) => e.priority)).toEqual([1, 0.8]);
  });
});

describe('absoluteLoc', () => {
  it('joins origin and path without double slash', () => {
    expect(absoluteLoc('https://a.test/', '/x')).toBe('https://a.test/x');
    expect(absoluteLoc('https://a.test', 'x')).toBe('https://a.test/x');
  });
});
