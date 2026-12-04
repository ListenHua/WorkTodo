import { invoke } from '@tauri-apps/api/core'
import { desktop } from './api'
import {
  previewNextAt,
  validateReminder,
  type CustomReminder,
  type CustomReminderInput,
} from '../shared/custom-reminders'
// Keep the original storage key so existing preview reminders remain available.
const storageKey = (bindingId: string) => `worktodo:repeating-reminders:${bindingId || 'preview'}`
function read(bindingId: string): CustomReminder[] {
  return JSON.parse(localStorage.getItem(storageKey(bindingId)) || '[]')
}
function write(bindingId: string, rules: CustomReminder[]) {
  localStorage.setItem(storageKey(bindingId), JSON.stringify(rules))
}
export const customReminders = {
  async list(bindingId: string): Promise<CustomReminder[]> {
    return desktop ? invoke('custom_reminders_list', { bindingId }) : read(bindingId)
  },
  async save(bindingId: string, input: CustomReminderInput): Promise<CustomReminder> {
    if (desktop) return invoke('custom_reminders_save', { bindingId, input })
    const error = validateReminder(input)
    if (error) throw new Error(error)
    const rules = read(bindingId)
    const previous = rules.find((r) => r.id === input.id)
    if (input.id && !previous) throw new Error('该提醒已被删除，请刷新')
    const rule: CustomReminder = {
      ...input,
      title: input.title.trim(),
      id: input.id || crypto.randomUUID(),
      deliveryId: crypto.randomUUID(),
      nextAt: input.enabled ? previewNextAt(input) : null,
      lastSentAt: input.mode === 'once' ? null : previous?.lastSentAt || null,
    }
    if (previous) rules.splice(rules.indexOf(previous), 1, rule)
    else rules.unshift(rule)
    write(bindingId, rules)
    return rule
  },
  async action(bindingId: string, id: string, action: 'pause' | 'resume' | 'delete') {
    if (desktop) return invoke<void>('custom_reminders_action', { bindingId, id, action })
    const rules = read(bindingId)
    const rule = rules.find((r) => r.id === id)
    if (!rule) throw new Error('提醒不存在')
    if (action === 'delete') rules.splice(rules.indexOf(rule), 1)
    else {
      if (action === 'resume' && rule.mode === 'once' && rule.lastSentAt)
        throw new Error('已发送的单次提醒请编辑后重新设置时间')
      rule.enabled = action === 'resume'
      rule.nextAt = rule.enabled ? previewNextAt(rule) : null
    }
    write(bindingId, rules)
  },
}
