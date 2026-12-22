// Theme colors of the glass switch (Liquid Glass UI, MIT, see LICENSE).
export type GlassThemeName = 'light' | 'dark'

export type GlassTokens = {
  /** Page color the glass refracts where nothing is drawn beneath it. */
  surface: string
  track: string
}

export const glassTokens: Record<GlassThemeName, GlassTokens> = {
  light: { surface: '#dedfe2', track: '#c6c5c9' },
  dark: { surface: '#17181c', track: '#34353b' },
}

export function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace('#', '')
  const n = parseInt(h.length === 3 ? h.replace(/./g, '$&$&') : h.slice(0, 6), 16)
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255]
}
