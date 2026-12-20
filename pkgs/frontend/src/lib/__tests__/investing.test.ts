import { describe, expect, it } from 'vitest';
import { candleLayout, formatMoney, formatPrice, formatRate } from '../investing';

describe('format helpers', () => {
  it('formats gold price vi-VN without decimals', () => {
    expect(formatPrice(1_000_000)).toBe('1.000.000');
    expect(formatPrice(null)).toBe('—');
    expect(formatPrice(undefined)).toBe('—');
  });

  it('formats exchange money with 2 decimals', () => {
    expect(formatMoney('26368')).toBe('26.368,00');
  });

  it('formats bank rates or dash', () => {
    expect(formatRate(4.5)).toBe('4.50%');
    expect(formatRate(null)).toBe('—');
  });
});

describe('candleLayout', () => {
  it('maps high to top and low to bottom within padding', () => {
    const rects = candleLayout(
      [
        { t: 1, o: 10, h: 20, l: 0, c: 15, v: 1 },
        { t: 2, o: 15, h: 18, l: 5, c: 8, v: 1 },
      ],
      200,
      100,
      10,
    );
    expect(rects).toHaveLength(2);
    expect(rects[0].wickY1).toBeCloseTo(10);
    expect(rects[0].wickY2).toBeCloseTo(90);
    expect(rects[0].up).toBe(true);
    expect(rects[1].up).toBe(false);
    expect(rects[1].x).toBeGreaterThan(rects[0].x);
  });

  it('returns empty for no candles', () => {
    expect(candleLayout([], 100, 100)).toEqual([]);
  });
});
