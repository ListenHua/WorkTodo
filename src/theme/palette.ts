export type ThemeMode = 'light' | 'dark'
export const DEFAULT_THEME_COLOR = '#1677ff'
export const themePresets = [
  { name: '蓝色', color: DEFAULT_THEME_COLOR },
  { name: '紫色', color: '#722ed1' },
  { name: '青色', color: '#08979c' },
  { name: '绿色', color: '#389e0d' },
  { name: '橙色', color: '#d46b08' },
  { name: '玫红', color: '#c41d7f' },
  { name: '石墨', color: '#262626' },
] as const

export function normalizeThemeColor(value: unknown): string | null {
  if (typeof value !== 'string') return null
  const hex = value.trim().toLowerCase()
  if (/^#[\da-f]{6}$/.test(hex)) return hex
  if (/^#[\da-f]{3}$/.test(hex))
    return `#${[...hex.slice(1)].map((digit) => digit + digit).join('')}`
  return null
}

function rgb(color: string) {
  return [1, 3, 5].map((index) => Number.parseInt(color.slice(index, index + 2), 16))
}
export function mixColors(color: string, target: string, amount: number): string {
  const a = rgb(color)
  return `#${rgb(target)
    .map((channel, index) =>
      Math.round(a[index]! * (1 - amount) + channel * amount)
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`
}
function luminance(color: string): number {
  const linear = rgb(color).map((channel) => {
    const value = channel / 255
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4
  })
  return linear[0]! * 0.2126 + linear[1]! * 0.7152 + linear[2]! * 0.0722
}
export function contrastRatio(a: string, b: string): number {
  const x = luminance(a)
  const y = luminance(b)
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
}
function contrastingEndpoint(background: string): string {
  return contrastRatio('#ffffff', background) >= contrastRatio('#000000', background)
    ? '#ffffff'
    : '#000000'
}
// Keep the hue while moving only as far as necessary toward a readable endpoint.
function readable(color: string, backgrounds: string[], minimum: number): string {
  const matches = (candidate: string) =>
    backgrounds.every((background) => contrastRatio(candidate, background) >= minimum)
  if (matches(color)) return color
  const endpoint = contrastingEndpoint(backgrounds[0]!)
  for (let step = 1; step <= 100; step++) {
    const candidate = mixColors(color, endpoint, step / 100)
    if (matches(candidate)) return candidate
  }
  return endpoint
}
export function createThemePalette(value: string, mode: ThemeMode) {
  const base = normalizeThemeColor(value) ?? DEFAULT_THEME_COLOR
  const dark = mode === 'dark'
  const surface = dark ? '#1a1a1a' : '#ffffff'
  const background = dark ? '#101010' : '#f8f8f8'
  const primary = dark ? readable(mixColors(base, '#ffffff', 0.18), [surface], 3) : base
  // Keep medium and dark fills (including the default blue) white-on-color.
  // State colors stay on the same side of this brightness boundary.
  const contrast = luminance(primary) <= 0.3 ? '#ffffff' : '#000000'
  const solidMinimum = contrast === '#ffffff' ? 3 : 7
  const hover = readable(mixColors(primary, '#ffffff', 0.12), [contrast], solidMinimum)
  const pressed = readable(mixColors(primary, '#000000', 0.14), [contrast], solidMinimum)
  const soft = mixColors(surface, primary, dark ? 0.16 : 0.1)
  const softHover = mixColors(surface, primary, dark ? 0.24 : 0.16)
  const text = readable(primary, [surface, background, soft, softHover], 4.5)
  return {
    primary,
    hover,
    pressed,
    soft,
    softHover,
    border: mixColors(surface, primary, dark ? 0.4 : 0.25),
    focus: readable(primary, [surface, background], 3),
    text,
    textHover: readable(
      mixColors(text, dark ? '#ffffff' : '#000000', 0.12),
      [surface, softHover],
      4.5,
    ),
    contrast,
  }
}
export type ThemePalette = ReturnType<typeof createThemePalette>
