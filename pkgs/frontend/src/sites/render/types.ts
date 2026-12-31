//! Resolved render types (GraphQL `Screen` wire shape, `docs/10 §4`).
//! Both the live GraphQL branch and the bundle-only dev resolver produce
//! this shape so `ScreenRenderer` never branches on source.

import type { Hydration } from '../bundle';

export interface ScreenParams {
  [key: string]: string | string[] | number | undefined;
  q?: string;
  type?: string[];
  life_stage?: string[];
  health_need?: string[];
  species?: string[];
  brand?: string[];
  price_min?: number;
  price_max?: number;
  limit?: number;
  offset?: number;
}

export interface ResolvedStyle {
  variant?: string;
  width?: number;
  height?: number;
  radius?: number;
  tokens: Record<string, string>;
}

export interface ResolvedProps {
  content: Record<string, unknown>;
  style: ResolvedStyle;
  layout: Record<string, unknown>;
}

export interface ResolvedSection {
  /** `"<screenId>/<localId>"`, unique within the screen. */
  id: string;
  screenId: string;
  component: string;
  hydration: Hydration;
  props: ResolvedProps;
  slots: { name: string; sections: ResolvedSection[] }[];
}

export interface ResolvedScreen {
  id: string;
  route: string;
  title: string;
  version: number;
  tokens: Record<string, string>;
  sections: ResolvedSection[];
}
