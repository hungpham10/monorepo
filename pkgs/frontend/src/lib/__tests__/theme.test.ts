import { describe, it, expect } from 'vitest';
import { themeVarName, themeVarsCss } from '../theme';

describe('lib/theme', () => {
  it('keeps --lc-* keys as-is and prefixes bare keys', () => {
    expect(themeVarName('--lc-primary')).toBe('--lc-primary');
    expect(themeVarName('primary')).toBe('--lc-primary');
  });

  it('renders bundle tokens to CSS vars', () => {
    const css = themeVarsCss({ '--lc-primary': '#F97316', '--lc-bg': '#fff' });
    expect(css).toBe('--lc-primary: #F97316; --lc-bg: #fff;');
  });

  it('drops unsafe keys and empty values', () => {
    const css = themeVarsCss({
      '--lc-primary': '#000',
      'bad key; }': 'red',
      '--lc-empty': '',
    });
    expect(css).toBe('--lc-primary: #000;');
  });
});
