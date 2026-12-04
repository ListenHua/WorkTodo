export interface CustomReminderInput {
  id: string | null
  title: string
  days: number[]
  mode: 'once' | 'fixed' | 'interval'
  scheduledAt?: string | null
  time: string
  intervalMinutes: number
  startTime: string
  endTime: string
  enabled: boolean
}
export interface CustomReminder extends CustomReminderInput {
  id: string
  nextAt: string | null
  deliveryId: string
  lastSentAt: string | null
}
export const weekDays = ['周一', '周二', '周三', '周四', '周五', '周六', '周日']
export function reminderSummary(rule: CustomReminderInput) {
  if (rule.mode === 'once')
    return `单次提醒 · ${rule.scheduledAt ? new Date(rule.scheduledAt).toLocaleString('zh-CN') : '选择日期和时间'}`
  const days = [...rule.days].sort()
  const period =
    days.length === 7
      ? '每天'
      : days.join() === '0,1,2,3,4'
        ? '工作日'
        : days.map((d) => weekDays[d]).join('、')
  if (rule.mode === 'fixed') return `${period} ${rule.time}`
  const interval =
    rule.intervalMinutes % 60 === 0
      ? `${rule.intervalMinutes / 60} 小时`
      : `${rule.intervalMinutes} 分钟`
  return `${period} ${rule.startTime}—${rule.endTime}，每 ${interval}`
}
export function validateReminder(rule: CustomReminderInput) {
  if (!rule.title.trim()) return '请输入提醒内容'
  if (rule.mode === 'once') {
    if (!rule.scheduledAt || !Number.isFinite(new Date(rule.scheduledAt).getTime()))
      return '请选择提醒日期和时间'
    if (new Date(rule.scheduledAt).getTime() <= Date.now()) return '请选择未来的提醒时间'
    return ''
  }
  if (!rule.days.length) return '请至少选择一个重复日期'
  const validTime = (time: string) => /^([01]\d|2[0-3]):[0-5]\d$/.test(time)
  if (!validTime(rule.time) || !validTime(rule.startTime) || !validTime(rule.endTime))
    return '请选择提醒时间'
  if (rule.mode === 'interval') {
    if (
      !Number.isInteger(rule.intervalMinutes) ||
      rule.intervalMinutes < 1 ||
      rule.intervalMinutes > 1440
    )
      return '间隔须为 1 至 1440 分钟'
    if (rule.startTime > rule.endTime) return '结束时间不能早于开始时间'
  }
  return ''
}
// Browser preview only; desktop scheduling uses the native local-time scheduler.
export function previewNextAt(rule: CustomReminderInput, after = new Date()) {
  if (rule.mode === 'once') {
    const at = new Date(rule.scheduledAt || '')
    if (!Number.isFinite(at.getTime()) || at <= after) throw new Error('请选择未来的提醒时间')
    return at.toISOString()
  }
  for (let day = 0; day <= 14; day++) {
    const date = new Date(after)
    date.setDate(date.getDate() + day)
    if (!rule.days.includes((date.getDay() + 6) % 7)) continue
    const minutes = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3))
    const start = minutes(rule.mode === 'fixed' ? rule.time : rule.startTime)
    const end = minutes(rule.mode === 'fixed' ? rule.time : rule.endTime)
    for (let at = start; at <= end; at += rule.mode === 'fixed' ? 1440 : rule.intervalMinutes) {
      const candidate = new Date(date)
      candidate.setHours(Math.floor(at / 60), at % 60, 0, 0)
      if (candidate > after) return candidate.toISOString()
    }
  }
  throw new Error('无法计算下一次提醒时间')
}
