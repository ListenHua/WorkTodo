<script setup lang="ts">
import { computed } from 'vue'
import { NButton, NModal, NProgress } from 'naive-ui'
import { useUpdateStore } from '../stores/update'
import { useReleaseStore } from '../stores/release'
import { useAppMessage } from '../composables/useAppMessage'

const update = useUpdateStore()
const release = useReleaseStore()
const message = useAppMessage()
const macos = computed(() => release.info.platform === 'macos')
function size(bytes: number) {
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}
async function download() {
  if (await update.download()) message.success('更新安装包已下载并通过校验')
}
async function openBrowserDownload() {
  if (await update.openBrowserDownload()) {
    message.success('已在浏览器打开下载链接，请下载完成后手动安装')
  }
}
async function openInstaller() {
  if (await update.openInstaller()) message.success(macos.value ? '安装镜像已打开' : '安装器已打开')
}
</script>

<template>
  <NModal
    v-model:show="update.dialogOpen"
    preset="card"
    class="update-dialog"
    :title="update.latest ? `发现新版本 v${update.latest.version}` : '应用更新'"
    :bordered="false"
    :mask-closable="!update.busy"
    :close-on-esc="!update.busy"
    :closable="!update.busy"
    :style="{ width: '560px', maxWidth: 'calc(100vw - 32px)' }"
    :content-style="{ maxHeight: '65vh', overflowY: 'auto' }"
    aria-label="应用更新"
  >
    <template v-if="update.latest">
      <p class="update-meta">
        当前版本 v{{ release.info.version }}
        <span v-if="update.latest.publishedAt">
          · {{ update.latest.publishedAt.slice(0, 10) }} 发布
        </span>
      </p>
      <div class="update-notes" aria-label="新版本更新说明">
        {{ update.latest.notes || '该版本未填写更新说明，可前往 GitHub 发布页面查看。' }}
      </div>
      <p v-if="update.latest.unavailableReason" class="muted">
        {{ update.latest.unavailableReason }}
      </p>
      <template v-else>
        <p class="update-file muted">
          {{ update.latest.installer?.name }} · {{ size(update.latest.installer?.size ?? 0) }}
        </p>
        <div v-if="update.transferring" class="update-progress" role="status" aria-live="polite">
          <NProgress type="line" :percentage="update.percent" :show-indicator="false" />
          <p>
            {{ update.phase === 'verifying' ? '正在校验安装包…' : '正在下载…' }}
            {{ size(update.received) }} / {{ size(update.total) }}
            <span>{{ update.percent }}%</span>
          </p>
        </div>
        <p v-if="update.downloaded" class="update-install-help" role="status">
          <template v-if="macos">
            安装包已通过校验。打开镜像后，请先保存正在编辑的内容并退出
            WorkTodo，再将新应用拖入“应用程序”文件夹替换旧版本。
          </template>
          <template v-else>
            安装包已通过校验。请先保存正在编辑的内容，打开安装器后按提示退出 WorkTodo 并完成安装。
          </template>
          <span v-if="update.opened">安装包已打开，请在系统窗口中继续操作。</span>
        </p>
      </template>
    </template>
    <p v-if="update.error" class="form-error" role="alert">{{ update.error }}</p>
    <p v-if="update.error && update.latest?.installer" class="muted">
      浏览器下载使用浏览器的网络与代理设置，下载完成后请手动安装。
    </p>
    <template #footer>
      <div class="update-dialog-actions">
        <div>
          <NButton :disabled="update.busy" @click="update.openRelease()">GitHub 发布页</NButton>
          <NButton
            v-if="update.latest?.installer && !update.downloaded"
            :disabled="update.busy"
            @click="openBrowserDownload"
            >用浏览器下载</NButton
          >
        </div>
        <div>
          <NButton
            v-if="update.transferring"
            :loading="update.canceling"
            :disabled="update.canceling"
            @click="update.cancel()"
            >取消下载</NButton
          >
          <NButton v-else :disabled="update.busy" @click="update.dialogOpen = false">稍后</NButton>
          <NButton
            v-if="update.latest?.installer && !update.downloaded"
            type="primary"
            :loading="update.transferring"
            :disabled="update.busy"
            @click="download"
            >下载安装包</NButton
          >
          <NButton
            v-if="update.downloaded"
            type="primary"
            :loading="update.phase === 'opening'"
            :disabled="update.busy"
            @click="openInstaller"
            >{{ macos ? '打开安装镜像' : '打开安装器' }}</NButton
          >
        </div>
      </div>
    </template>
  </NModal>
</template>
