<script setup lang="ts">
import axios from 'axios';
import { computed, onMounted, ref } from 'vue';
import { useIntervalFn } from '@vueuse/core';

const status = ref<any>(null);
const mode = ref<any>(null);
const cfg = ref<any>(null);
const error = ref('');
const note = ref('');

// 预览
const preview = ref<string | null>(null);
const previewStyle = ref<string>('');
const previewErr = ref(false);

// 显示配置表单
const formStyle = ref<string>('');
const formInterval = ref<number>(10800);
const formSleep = ref<boolean>(true);
let formInited = false;
const cfgBusy = ref(false);
const cfgMsg = ref('');

// 快刷
const minutes = ref<number>(30);
const modeBusy = ref(false);

// 上传
const uploadBusy = ref(false);
const uploadMsg = ref('');

const PRESETS: { label: string; secs: number }[] = [
    { label: '15 秒', secs: 15 },
    { label: '1 分钟', secs: 60 },
    { label: '5 分钟', secs: 300 },
    { label: '30 分钟', secs: 1800 },
    { label: '1 小时', secs: 3600 },
    { label: '3 小时', secs: 10800 },
    { label: '6 小时', secs: 21600 },
];

function ago(iso?: string | null): string {
    if (!iso) return '从未';
    const s = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 1000));
    if (s < 60) return `${s} 秒前`;
    if (s < 3600) return `${Math.floor(s / 60)} 分钟 ${s % 60} 秒前`;
    if (s < 86400) return `${Math.floor(s / 3600)} 小时 ${Math.floor((s % 3600) / 60)} 分钟前`;
    return `${Math.floor(s / 86400)} 天前`;
}

function dur(secs?: number | null): string {
    if (secs === null || secs === undefined || secs <= 0) return '—';
    const h = Math.floor(secs / 3600);
    const m = Math.floor((secs % 3600) / 60);
    const s = Math.floor(secs % 60);
    const parts: string[] = [];
    if (h) parts.push(`${h} 小时`);
    if (m) parts.push(`${m} 分`);
    if (s && !h) parts.push(`${s} 秒`);
    return parts.join(' ') || '0 秒';
}

function hhmm(epoch?: number | null): string {
    if (!epoch) return '—';
    return new Date(epoch * 1000).toLocaleString('zh-CN', { hour12: false });
}

const styleLabel = computed(() => {
    const s = cfg.value?.style;
    if (s === null || s === undefined) return '默认';
    return ['数字日期', '农历大字', '农历+24h', '外部图片'][s] ?? String(s);
});

const fasting = computed(() => !!mode.value?.fast);
const waitingWindow = computed(() => (mode.value?.manual_window ?? 0) > 0);
const applied = computed(() => status.value?.applied ?? null);

async function load() {
    try {
        const [s, m, c] = await Promise.all([
            axios.get('/kindle/status', { timeout: 8000 }),
            axios.get('/kindle/mode', { timeout: 8000 }),
            // peek=1：只看配置，不消费「待开始的快刷窗口」
            axios.get('/kindle/cfg', { params: { peek: 1 }, timeout: 8000 }),
        ]);
        status.value = s.data;
        mode.value = m.data;
        cfg.value = c.data;
        error.value = '';
        if (!formInited) {
            const base = s.data?.pending ?? s.data?.applied?.cfg ?? {};
            formInterval.value = base.interval ?? 10800;
            formSleep.value = base.sleep ?? true;
            formStyle.value = base.style === null || base.style === undefined ? '' : String(base.style);
            previewStyle.value = formStyle.value;
            formInited = true;
            void refreshPreview();
        }
    } catch (e: any) {
        error.value = e?.response?.status ? `HTTP ${e.response.status}` : String(e?.message ?? e);
    }
}

async function refreshPreview() {
    const params: any = { preview: 1 };
    if (previewStyle.value !== '') params.style = previewStyle.value;
    if (status.value?.battery !== null && status.value?.battery !== undefined) {
        params.battery = status.value.battery;
    }
    try {
        const r = await axios.get('/kindle/', { params, responseType: 'blob', timeout: 15000 });
        if (preview.value) URL.revokeObjectURL(preview.value);
        preview.value = URL.createObjectURL(r.data);
        previewErr.value = false;
    } catch {
        if (preview.value) URL.revokeObjectURL(preview.value);
        preview.value = null;
        previewErr.value = true;
    }
}

async function triggerFast(mins: number) {
    modeBusy.value = true;
    try {
        const r = await axios.get('/kindle/mode', { params: { mode: 'fast', minutes: mins }, timeout: 8000 });
        mode.value = r.data;
        note.value =
            (r.data?.manual_window ?? 0) > 0
                ? `已挂上 ${mins} 分钟窗口，等设备下次拉配置才开始计时`
                : `已开始快刷 ${mins} 分钟`;
    } catch (e: any) {
        note.value = '触发失败：' + (e?.response?.status ?? e?.message ?? e);
    } finally {
        modeBusy.value = false;
        void load();
    }
}

async function cancelFast() {
    modeBusy.value = true;
    try {
        const r = await axios.get('/kindle/mode', { params: { mode: 'normal' }, timeout: 8000 });
        mode.value = r.data;
        note.value = '已回到普通节奏';
    } catch (e: any) {
        note.value = '取消失败：' + (e?.response?.status ?? e?.message ?? e);
    } finally {
        modeBusy.value = false;
        void load();
    }
}

async function applyCfg() {
    cfgBusy.value = true;
    cfgMsg.value = '';
    try {
        const body = new URLSearchParams();
        body.set('interval', String(formInterval.value));
        body.set('sleep', formSleep.value ? '1' : '0');
        if (formStyle.value !== '') body.set('style', formStyle.value);
        await axios.post('/kindle/cfg', body.toString(), {
            headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
            timeout: 8000,
        });
        cfgMsg.value = '已保存，设备下次唤醒生效';
        previewStyle.value = formStyle.value;
        await load();
        await refreshPreview();
    } catch (e: any) {
        cfgMsg.value = '保存失败：' + (e?.response?.status ?? e?.message ?? e);
    } finally {
        cfgBusy.value = false;
    }
}

async function onUpload(e: Event) {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    uploadBusy.value = true;
    uploadMsg.value = '';
    const fd = new FormData();
    fd.append('file', file);
    try {
        const r = await axios.post('/kindle/image', fd, { responseType: 'blob', timeout: 30000 });
        uploadMsg.value = `已覆盖 dashboard.png（服务端返回 ${r.data.size} 字节，600×800 16 级灰度）`;
        previewStyle.value = '3';
        await refreshPreview();
    } catch (err: any) {
        uploadMsg.value = '上传失败：' + (err?.response?.status ?? err?.message ?? err);
    } finally {
        uploadBusy.value = false;
        input.value = '';
    }
}

function setPreset(secs: number) {
    formInterval.value = secs;
}

onMounted(() => {
    void load();
    useIntervalFn(load, 5000);
    useIntervalFn(refreshPreview, 15000);
});
</script>

<template>
    <div class="mx-auto w-full max-w-5xl p-4 md:p-8 flex flex-col gap-4">
        <header class="flex flex-wrap items-baseline justify-between gap-3">
            <div>
                <h1 class="text-2xl font-semibold">Kindle 控制台</h1>
                <p class="text-sm opacity-60">设备状态 / 快刷模式 / 显示配置 / 推图</p>
            </div>
            <div class="flex items-center gap-2 text-sm">
                <span v-if="error" class="badge badge-error badge-sm">{{ error }}</span>
                <span v-else class="badge badge-success badge-sm">在线读数</span>
                <span class="opacity-50">每 5 秒刷新</span>
            </div>
        </header>

        <div v-if="note" class="alert alert-info py-2 text-sm">{{ note }}</div>

        <div class="grid gap-4 md:grid-cols-2">
            <!-- 设备状态 -->
            <section class="card bg-base-200">
                <div class="card-body gap-3">
                    <h2 class="card-title text-base">设备状态</h2>
                    <div class="grid grid-cols-2 gap-3">
                        <div class="rounded-box bg-base-300 p-3">
                            <div class="text-xs opacity-60">电量</div>
                            <div class="text-2xl font-semibold">
                                {{ status?.battery ?? '—' }}<span class="text-sm">%</span>
                            </div>
                        </div>
                        <div class="rounded-box bg-base-300 p-3">
                            <div class="text-xs opacity-60">上次唤醒</div>
                            <div class="text-lg font-medium">{{ ago(status?.last_seen) }}</div>
                            <div class="text-[11px] opacity-40">
                                {{ status?.last_seen ? hhmm(new Date(status.last_seen).getTime() / 1000) : '—' }}
                            </div>
                        </div>
                    </div>
                    <div class="text-sm space-y-1">
                        <div class="flex justify-between">
                            <span class="opacity-60">已生效</span>
                            <span class="font-mono text-right">
                                style={{ applied?.cfg?.style ?? '默认' }} ·
                                {{ dur(applied?.cfg?.interval) }} ·
                                {{ applied?.cfg?.sleep ? '休眠' : '不休眠' }}
                            </span>
                        </div>
                        <div class="flex justify-between">
                            <span class="opacity-60">待生效</span>
                            <span class="font-mono text-right" :class="cfg?.pending ? 'text-warning' : 'opacity-60'">
                                {{ cfg?.pending ? '有变更未应用' : '已同步' }}
                            </span>
                        </div>
                        <div class="flex justify-between">
                            <span class="opacity-60">当前下发</span>
                            <span class="font-mono text-right">
                                interval={{ dur(cfg?.interval) }} · sleep={{ cfg?.sleep ? 1 : 0 }}
                                <span v-if="cfg?.fast" class="badge badge-warning badge-xs ml-1">快刷</span>
                            </span>
                        </div>
                    </div>
                </div>
            </section>

            <!-- 快刷模式 -->
            <section class="card bg-base-200" :class="fasting ? 'ring-2 ring-warning' : ''">
                <div class="card-body gap-3">
                    <h2 class="card-title text-base">
                        快刷模式
                        <span v-if="fasting" class="badge badge-warning badge-sm">进行中</span>
                        <span v-else-if="waitingWindow" class="badge badge-info badge-sm">等设备唤醒</span>
                        <span v-else class="badge badge-ghost badge-sm">普通节奏</span>
                    </h2>
                    <p class="text-xs opacity-60">
                        快刷期间设备拿到的配置是 interval=15 秒 + 不进入休眠。设备睡着时服务器叫不醒它，
                        所以点下去会先挂着，等它下次来拉配置才开始倒计时。
                    </p>
                    <div class="flex flex-wrap items-center gap-2">
                        <button
                            class="btn btn-warning btn-sm"
                            :disabled="modeBusy"
                            @click="triggerFast(minutes)"
                        >
                            快刷 {{ minutes }} 分钟
                        </button>
                        <input
                            type="number"
                            min="1"
                            max="1440"
                            class="input input-sm input-bordered w-24"
                            v-model.number="minutes"
                        />
                        <span class="text-xs opacity-50">分钟</span>
                        <button class="btn btn-ghost btn-sm" :disabled="modeBusy" @click="cancelFast()">
                            停止快刷
                        </button>
                    </div>
                    <div class="text-sm space-y-1">
                        <div class="flex justify-between">
                            <span class="opacity-60">手动倒计时</span>
                            <span class="font-mono">
                                {{ fasting ? dur(mode?.manual_remaining) : '—' }}
                                <span v-if="waitingWindow" class="opacity-60">
                                    （待开始 {{ dur(mode?.manual_window) }}）
                                </span>
                            </span>
                        </div>
                        <div class="flex justify-between">
                            <span class="opacity-60">充电状态</span>
                            <span class="font-mono">
                                {{ mode?.charging ? '充电中' : '未充电' }}
                                <span v-if="mode?.charging_at" class="opacity-40">
                                    · {{ ago(new Date(mode.charging_at * 1000).toISOString()) }}
                                </span>
                            </span>
                        </div>
                        <div class="flex justify-between">
                            <span class="opacity-60">充满后保持</span>
                            <span class="font-mono">
                                {{ mode?.full_at ? dur(mode?.full_hold_remaining) : '—' }}
                            </span>
                        </div>
                    </div>
                    <p v-if="!mode?.charging" class="text-[11px] opacity-40">
                        充电自动模式要设备上报 <code>charging=1</code>，设备端脚本没加这一行就不会触发。
                    </p>
                </div>
            </section>

            <!-- 显示配置 -->
            <section class="card bg-base-200">
                <div class="card-body gap-3">
                    <h2 class="card-title text-base">显示配置</h2>
                    <label class="form-control">
                        <div class="label py-1"><span class="label-text text-xs opacity-60">样式</span></div>
                        <select class="select select-sm select-bordered" v-model="formStyle">
                            <option value="">默认（不指定，用服务端配置）</option>
                            <option value="0">0 · 数字日期</option>
                            <option value="1">1 · 农历大字</option>
                            <option value="2">2 · 农历 + 24h 温度</option>
                            <option value="3">3 · 外部图片（脚本推图）</option>
                        </select>
                    </label>
                    <label class="form-control">
                        <div class="label py-1">
                            <span class="label-text text-xs opacity-60">唤醒间隔（秒）</span>
                            <span class="label-text-alt text-xs opacity-50">{{ dur(formInterval) }}</span>
                        </div>
                        <input
                            type="number"
                            min="15"
                            class="input input-sm input-bordered"
                            v-model.number="formInterval"
                        />
                    </label>
                    <div class="flex flex-wrap gap-1">
                        <button
                            v-for="p in PRESETS"
                            :key="p.secs"
                            class="btn btn-xs"
                            :class="formInterval === p.secs ? 'btn-primary' : 'btn-ghost'"
                            @click="setPreset(p.secs)"
                        >
                            {{ p.label }}
                        </button>
                    </div>
                    <label class="label cursor-pointer justify-start gap-2 py-1">
                        <input type="checkbox" class="toggle toggle-sm" v-model="formSleep" />
                        <span class="text-xs opacity-70">休眠唤醒（关掉 = 持续刷新）</span>
                    </label>
                    <div class="flex items-center gap-2">
                        <button class="btn btn-primary btn-sm" :disabled="cfgBusy" @click="applyCfg()">
                            保存配置
                        </button>
                        <span v-if="cfgMsg" class="text-xs opacity-60">{{ cfgMsg }}</span>
                    </div>
                </div>
            </section>

            <!-- 推图 -->
            <section class="card bg-base-200">
                <div class="card-body gap-3">
                    <h2 class="card-title text-base">推送图片</h2>
                    <p class="text-xs opacity-60">
                        服务端会自动等比放大裁剪到 600×800 并量化成 16 级灰度，覆盖 dashboard.png。
                        要看到效果需把样式设成 3。
                    </p>
                    <input
                        type="file"
                        accept="image/*"
                        class="file-input file-input-sm file-input-bordered w-full"
                        :disabled="uploadBusy"
                        @change="onUpload"
                    />
                    <div v-if="uploadBusy" class="text-xs opacity-60">上传中…</div>
                    <div v-if="uploadMsg" class="text-xs">{{ uploadMsg }}</div>
                    <div class="divider my-1"></div>
                    <p class="text-[11px] opacity-40">
                        正常出图由宿主机的 cron 每小时跑 <code>kindle_chart.py</code> 完成，这里只是手动覆盖。
                    </p>
                </div>
            </section>
        </div>

        <!-- 预览 -->
        <section class="card bg-base-200">
            <div class="card-body gap-3">
                <div class="flex flex-wrap items-center justify-between gap-2">
                    <h2 class="card-title text-base">
                        当前屏幕预览
                        <span class="badge badge-ghost badge-sm">{{ styleLabel }}</span>
                    </h2>
                    <div class="flex items-center gap-2">
                        <select class="select select-xs select-bordered" v-model="previewStyle">
                            <option value="">跟随配置</option>
                            <option value="0">0</option>
                            <option value="1">1</option>
                            <option value="2">2</option>
                            <option value="3">3</option>
                        </select>
                        <button class="btn btn-xs" @click="refreshPreview()">刷新</button>
                    </div>
                </div>
                <div class="flex justify-center">
                    <img
                        v-if="preview"
                        :src="preview"
                        class="w-[300px] max-w-full rounded-box bg-white shadow-lg"
                        alt="kindle preview"
                    />
                    <div v-else class="rounded-box bg-base-300 w-[300px] h-[400px] flex items-center justify-center">
                        <span class="text-xs opacity-50">
                            {{ previewErr ? '出图失败（该样式可能缺数据）' : '加载中…' }}
                        </span>
                    </div>
                </div>
                <p class="text-[11px] opacity-40 text-center">
                    预览带 <code>preview=1</code>，不会写 last_seen / 电量，不干扰「设备是否唤醒」的判断。
                    每 15 秒自动刷新。
                </p>
            </div>
        </section>
    </div>
</template>

<style scoped lang="postcss"></style>
