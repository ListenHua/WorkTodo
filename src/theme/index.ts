import type { GlobalThemeOverrides } from 'naive-ui'

import { createThemePalette, DEFAULT_THEME_COLOR, type ThemeMode } from './palette'
export { DEFAULT_THEME_COLOR, normalizeThemeColor, themePresets } from './palette'
export type { ThemeMode } from './palette'

export const themeStorageKey = 'project-manage:theme'

const sharedOverrides: GlobalThemeOverrides = {
  common: {
    borderRadius: '7px',
    fontSize: '14px',
    fontFamily:
      '-apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif',
  },
  Button: {
    heightMedium: '34px',
    heightLarge: '40px',
    borderRadiusMedium: '7px',
    borderRadiusLarge: '7px',
    fontWeight: '400',
  },
  Card: { borderRadius: '12px' },
  Scrollbar: {
    width: '6px',
    height: '6px',
    borderRadius: '999px',
    color: 'var(--scrollbar-thumb)',
    colorHover: 'var(--scrollbar-thumb-hover)',
    railColor: 'transparent',
  },
}

const lightOverrides: GlobalThemeOverrides = {
  ...sharedOverrides,
  common: {
    ...sharedOverrides.common,
    bodyColor: '#F8F8F8',
    cardColor: '#FFFFFF',
    modalColor: '#FFFFFF',
    popoverColor: '#FFFFFF',
    inputColor: '#FFFFFF',
    textColorBase: '#171717',
    textColor1: '#171717',
    textColor2: '#525252',
    textColor3: '#737373',
    placeholderColor: '#A3A3A3',
    borderColor: '#E5E5E5',
  },
}

const darkOverrides: GlobalThemeOverrides = {
  ...sharedOverrides,
  common: {
    ...sharedOverrides.common,
    bodyColor: '#101010',
    cardColor: '#1A1A1A',
    modalColor: '#1A1A1A',
    popoverColor: '#1A1A1A',
    inputColor: '#171717',
    textColorBase: '#E5E5E5',
    textColor1: '#E5E5E5',
    textColor2: '#D4D4D4',
    textColor3: '#A3A3A3',
    placeholderColor: '#737373',
    borderColor: '#333333',
    dividerColor: '#333333',
    hoverColor: '#262626',
    actionColor: '#171717',
  },
}

export function createThemeOverrides(
  mode: ThemeMode,
  color = DEFAULT_THEME_COLOR,
): GlobalThemeOverrides {
  const neutral = mode === 'dark' ? darkOverrides : lightOverrides
  const palette = createThemePalette(color, mode)
  return {
    ...neutral,
    common: {
      ...neutral.common,
      primaryColor: palette.primary,
      primaryColorHover: palette.hover,
      primaryColorPressed: palette.pressed,
      primaryColorSuppl: palette.hover,
    },
    Button: {
      ...sharedOverrides.Button,
      textColorPrimary: palette.contrast,
      textColorHoverPrimary: palette.contrast,
      textColorPressedPrimary: palette.contrast,
      textColorFocusPrimary: palette.contrast,
      textColorDisabledPrimary: palette.contrast,
      textColorTextPrimary: palette.text,
      textColorTextHoverPrimary: palette.textHover,
      textColorTextPressedPrimary: palette.text,
      textColorTextFocusPrimary: palette.textHover,
      textColorGhostPrimary: palette.text,
      textColorGhostHoverPrimary: palette.textHover,
      textColorGhostPressedPrimary: palette.text,
      textColorGhostFocusPrimary: palette.textHover,
      borderPrimary: `1px solid ${palette.focus}`,
      borderHoverPrimary: `1px solid ${palette.focus}`,
      borderPressedPrimary: `1px solid ${palette.focus}`,
      borderFocusPrimary: `1px solid ${palette.focus}`,
    },
    Checkbox: {
      checkMarkColor: palette.contrast,
      checkMarkColorDisabledChecked: palette.contrast,
      borderChecked: `1px solid ${palette.focus}`,
    },
    Switch: { buttonColor: palette.contrast, textColor: palette.contrast },
    Input: {
      borderHover: `1px solid ${palette.focus}`,
      borderFocus: `1px solid ${palette.focus}`,
      caretColor: palette.text,
    },
    InternalSelection: {
      borderHover: `1px solid ${palette.focus}`,
      borderActive: `1px solid ${palette.focus}`,
      borderFocus: `1px solid ${palette.focus}`,
      caretColor: palette.text,
    },
    InternalSelectMenu: {
      optionTextColorActive: palette.text,
      optionColorActive: palette.soft,
      optionColorActivePending: palette.softHover,
    },
    Dropdown: { optionTextColorActive: palette.text, optionTextColorChildActive: palette.text },
    DatePicker: {
      itemTextColorActive: palette.contrast,
      itemTextColorCurrent: palette.text,
      itemColorIncluded: palette.soft,
    },
    Radio: {
      dotColorActive: palette.text,
      buttonTextColorActive: palette.text,
      buttonColorActive: palette.soft,
      buttonBorderColorActive: palette.focus,
    },
    Tabs: {
      tabTextColorActiveLine: palette.text,
      tabTextColorHoverLine: palette.textHover,
      tabTextColorActiveBar: palette.text,
      tabTextColorHoverBar: palette.textHover,
      tabTextColorActiveCard: palette.text,
      tabTextColorHoverCard: palette.textHover,
    },
  }
}

export function readThemePreference(): ThemeMode | 'system' {
  try {
    const saved = window.localStorage.getItem(themeStorageKey)
    return saved === 'dark' || saved === 'light' ? saved : 'system'
  } catch {
    return 'light'
  }
}

// Root variables also reach menus and modals teleported outside the app container.
export function applyThemeVariables(mode: ThemeMode, color = DEFAULT_THEME_COLOR): void {
  const root = document.documentElement
  root.classList.toggle('dark', mode === 'dark')
  root.dataset.theme = mode
  root.style.colorScheme = mode
  const colors = createThemePalette(color, mode)
  const variables = {
    '--accent': colors.primary,
    '--accent-hover': colors.hover,
    '--accent-pressed': colors.pressed,
    '--accent-soft': colors.soft,
    '--accent-border': colors.border,
    '--accent-soft-hover': colors.softHover,
    '--accent-text': colors.text,
    '--accent-text-hover': colors.textHover,
    '--accent-focus': colors.focus,
    '--accent-contrast': colors.contrast,
    '--nav-active': colors.text,
  }
  for (const [key, value] of Object.entries(variables)) {
    root.style.setProperty(key, value)
  }
}
