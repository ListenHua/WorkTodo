<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import {
  NButton,
  NCheckbox,
  NCheckboxGroup,
  NDatePicker,
  NFormItem,
  NInput,
  NInputNumber,
  NModal,
  NRadioButton,
  NRadioGroup,
  NTimePicker,
} from 'naive-ui'
import { useAppMessage } from '../composables/useAppMessage'
import { useWorkspaceStore } from '../stores/workspace'
import { customReminders } from '../services/custom-reminders'
import { errorMessage } from '../shared/domain'
import {
  reminderSummary,
  validateReminder,
  weekDays,
  type CustomReminder,
  type CustomReminderInput,
} from '../shared/custom-reminders'
const props = defineProps<{ target: CustomReminder | null }>()
const show = defineModel<boolean>({ required: true })
const emit = defineEmits<{ saved: [] }>()
const workspace = useWorkspaceStore()
const message = useAppMessage()
const defaults = (): CustomReminderInput => ({
  id: null,
  title: '',
  days: [0, 1, 2, 3, 4, 5, 6],
  mode: 'once',
  scheduledAt: null,
  time: '06:00',
  intervalMinutes: 60,
  startTime: '09:00',
  endTime: '18:00',
  enabled: true,
})
const form = ref(defaults())
const period = ref('daily'),
  error = ref(''),
  busy = ref(false),
  binding = ref('')
let revision = 0,
  mounted = true
const repeatMode = ref<'fixed' | 'interval'>('fixed')
const kind = computed({
  get: () => (form.value.mode === 'once' ? 'once' : 'repeat'),
  set: (value: string) => {
    if (form.value.mode !== 'once') repeatMode.value = form.value.mode
    form.value.mode = value === 'once' ? 'once' : repeatMode.value
  },
})
const scheduledDate = computed({
  get: () => (form.value.scheduledAt ? new Date(form.value.scheduledAt).getTime() : null),
  set: (value: number | null) => {
    form.value.scheduledAt = value === null ? null : new Date(value).toISOString()
  },
})
const summary = computed(() => reminderSummary(form.value))
const canWrite = computed(() => workspace.status.available && !workspace.status.readOnly)
watch(show, (open) => {
  if (!open) return
  revision++
  binding.value = workspace.status.bindingId || ''
  form.value = props.target ? { ...props.target, days: [...props.target.days] } : defaults()
  repeatMode.value = form.value.mode === 'interval' ? 'interval' : 'fixed'
  if (form.value.mode === 'once') form.value.enabled = true
  period.value =
    form.value.days.length === 7
      ? 'daily'
      : [...form.value.days].sort().join() === '0,1,2,3,4'
        ? 'workdays'
        : 'custom'
  error.value = ''
})
watch(period, (value) => {
  if (value === 'daily') form.value.days = [0, 1, 2, 3, 4, 5, 6]
  if (value === 'workdays') form.value.days = [0, 1, 2, 3, 4]
})
watch(
  () => workspace.status.bindingId,
  () => {
    revision++
    show.value = false
  },
)
onBeforeUnmount(() => {
  mounted = false
  revision++
})
async function save() {
  if (busy.value || !canWrite.value) return
  error.value = validateReminder(form.value)
  if (error.value) return
  const token = revision
  busy.value = true
  try {
    await customReminders.save(binding.value, { ...form.value, days: [...form.value.days] })
    if (mounted && token === revision) {
      show.value = false
      message.success(form.value.id ? '提醒已保存' : '提醒已添加')
      emit('saved')
    }
  } catch (cause) {
    if (mounted && token === revision) error.value = errorMessage(cause)
  } finally {
    if (mounted) busy.value = false
  }
}
</script>
<template>
  <NModal
    :show="show"
    preset="card"
    class="form-modal repeat-modal"
    :title="form.id ? '编辑提醒' : '新增提醒'"
    :aria-label="form.id ? '编辑提醒' : '新增提醒'"
    :bordered="false"
    :closable="false"
    :mask-closable="!busy"
    :close-on-esc="!busy"
    @update:show="!busy && (show = $event)"
  >
    <div class="repeat-form" :inert="busy || undefined">
      <NFormItem label="提醒内容" label-for="repeat-title">
        <NInput
          v-model:value="form.title"
          placeholder="例如：起来活动一下、每日工作回顾"
          :maxlength="120"
          :input-props="{ id: 'repeat-title' }"
        />
      </NFormItem>
      <NFormItem label="提醒类型">
        <NRadioGroup v-model:value="kind" aria-label="提醒类型">
          <NRadioButton value="once">单次提醒</NRadioButton>
          <NRadioButton value="repeat">重复提醒</NRadioButton>
        </NRadioGroup>
      </NFormItem>
      <NFormItem v-if="kind === 'once'" label="提醒时间">
        <NDatePicker
          v-model:value="scheduledDate"
          type="datetime"
          format="yyyy-MM-dd HH:mm"
          time-picker-format="HH:mm"
          placeholder="选择提醒日期和时间"
          clearable
          aria-label="单次提醒时间"
          role="group"
          style="width: 100%"
        />
      </NFormItem>
      <template v-else>
        <NFormItem label="重复日期">
          <NRadioGroup v-model:value="period" aria-label="重复日期"
            ><NRadioButton value="daily">每天</NRadioButton
            ><NRadioButton value="workdays">工作日</NRadioButton
            ><NRadioButton value="custom">自定义</NRadioButton></NRadioGroup
          >
        </NFormItem>
        <NFormItem v-if="period === 'custom'" label="选择星期">
          <NCheckboxGroup v-model:value="form.days" aria-label="选择星期"
            ><div class="repeat-weekdays">
              <NCheckbox
                v-for="(day, index) in weekDays"
                :key="day"
                :value="index"
                :label="day"
              /></div
          ></NCheckboxGroup>
        </NFormItem>
        <NFormItem label="提醒方式"
          ><NRadioGroup v-model:value="form.mode" aria-label="提醒方式"
            ><NRadioButton value="fixed">固定时间</NRadioButton
            ><NRadioButton value="interval">按间隔</NRadioButton></NRadioGroup
          ></NFormItem
        >
        <NFormItem v-if="form.mode === 'fixed'" label="提醒时间"
          ><NTimePicker
            v-model:formatted-value="form.time"
            format="HH:mm"
            value-format="HH:mm"
            :clearable="false"
            aria-label="提醒时间"
            role="group"
        /></NFormItem>
        <template v-else>
          <NFormItem label="提醒间隔"
            ><div class="repeat-interval">
              <span>每</span
              ><NInputNumber
                v-model:value="form.intervalMinutes"
                :min="1"
                :max="1440"
                :precision="0"
                :parse="(value: string) => Number(value) || null"
                :input-props="{ 'aria-label': '间隔分钟数' }"
              /><span>分钟提醒一次</span>
            </div></NFormItem
          >
          <NFormItem label="每日提醒时段"
            ><div class="repeat-time-range">
              <NTimePicker
                v-model:formatted-value="form.startTime"
                format="HH:mm"
                value-format="HH:mm"
                :clearable="false"
                aria-label="开始时间"
                role="group"
              /><span>至</span
              ><NTimePicker
                v-model:formatted-value="form.endTime"
                format="HH:mm"
                value-format="HH:mm"
                :clearable="false"
                aria-label="结束时间"
                role="group"
              /></div
          ></NFormItem>
        </template>
      </template>
      <p class="muted repeat-preview">
        {{ summary }}<br />{{
          kind === 'once'
            ? '在指定日期和时间提醒一次，发送后自动结束。'
            : '工作日为周一至周五；错过的重复提醒在有效日期和时段内合并一次。'
        }}按电脑本地时间提醒，应用运行且系统通知开启时生效。
      </p>
    </div>
    <p v-if="error" class="form-error" role="alert">{{ error }}</p>
    <template #footer
      ><div class="dialog-footer">
        <NButton :disabled="busy" @click="show = false">取消</NButton
        ><NButton type="primary" :loading="busy" :disabled="!canWrite" @click="save">保存</NButton>
      </div></template
    >
  </NModal>
</template>
<style>
.repeat-modal.n-card {
  width: min(640px, calc(100vw - 32px));
  min-height: min(560px, calc(100dvh - 48px));
  max-height: calc(100dvh - 48px);
  /* 日期和时间面板挂载在弹窗根节点，需要允许其超出卡片边界。 */
  overflow: visible;
}
.repeat-modal.n-card > .n-card__content {
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.repeat-modal.n-card > .n-card-header,
.repeat-modal.n-card > .n-card__footer {
  flex-shrink: 0;
}
</style>
<style scoped>
.repeat-weekdays {
  display: flex;
  flex-wrap: wrap;
  gap: 12px 16px;
}
.repeat-interval,
.repeat-time-range {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
}
.repeat-interval :deep(.n-input-number) {
  width: 110px;
}
.repeat-time-range :deep(.n-time-picker) {
  min-width: 0;
  flex: 1;
}
.repeat-preview {
  line-height: 1.8;
  margin: 0;
  font-size: 12px;
}
</style>
