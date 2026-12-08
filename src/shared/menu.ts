import type { DropdownOption } from 'naive-ui'

/** Shared presentation for destructive actions in click and context menus. */
export function menuItemProps(option: DropdownOption) {
  return {
    role: 'menuitem',
    class: ['delete', 'purge', 'remove', 'clear'].includes(String(option.key))
      ? 'danger-menu-item'
      : undefined,
    'aria-disabled': option.disabled ? ('true' as const) : ('false' as const),
  }
}
