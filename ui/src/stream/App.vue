<template>
    <div class="min-h-dvh bg-neutral-900 text-neutral-100">
        <div class="mx-auto w-full max-w-7xl px-4 pb-16 pt-4">
            <header class="border-b border-white/10 pb-3">
                <div class="flex items-center gap-3">
                    <h1 class="text-xl font-semibold tracking-wide">How Time Flies</h1>
                    <span class="text-xs text-neutral-500">{{ visible.length }}</span>
                    <div class="ml-auto flex items-center gap-2">
                        <span
                            v-if="syncMessage"
                            class="text-xs"
                            :class="syncMessage === '同步失败' ? 'text-rose-300' : 'text-emerald-300'"
                        >
                            {{ syncMessage }}
                        </span>
                        <button
                            type="button"
                            class="btn btn-ghost btn-sm"
                            :disabled="syncing"
                            @click="sync"
                        >
                            <span v-if="syncing" class="loading loading-spinner loading-xs"></span>
                            <span>{{ syncing ? '同步中' : '同步' }}</span>
                        </button>
                        <a href="/" class="btn btn-ghost btn-sm">首页</a>
                    </div>
                </div>

                <div class="mt-3 flex flex-wrap items-center gap-2">
                    <input
                        v-model="query"
                        class="input input-bordered input-sm min-w-[12rem] flex-1 bg-neutral-800/70"
                        placeholder="搜索"
                        aria-label="搜索"
                    />
                    <select
                        v-model="typeFilter"
                        class="select select-bordered select-sm bg-neutral-800/70"
                        aria-label="类型"
                    >
                        <option value="all">全部</option>
                        <option value="movie">电影</option>
                        <option value="tv">剧集</option>
                    </select>
                    <select
                        v-model="yearFilter"
                        class="select select-bordered select-sm bg-neutral-800/70"
                        aria-label="年份"
                    >
                        <option value="all">全部年份</option>
                        <option v-for="year in yearOptions" :key="year" :value="String(year)">
                            {{ year }}
                        </option>
                    </select>
                    <select
                        v-model="statusFilter"
                        class="select select-bordered select-sm bg-neutral-800/70"
                        aria-label="状态"
                    >
                        <option value="all">全部状态</option>
                        <option value="ing">在看</option>
                        <option value="done">看过</option>
                        <option value="suspended">搁置</option>
                        <option value="abandoned">弃剧</option>
                    </select>
                    <div class="flex items-center gap-1">
                        <button
                            type="button"
                            class="btn btn-sm"
                            :class="view === 'wall' ? 'btn-primary' : 'btn-ghost'"
                            @click="view = 'wall'"
                        >
                            海报
                        </button>
                        <button
                            type="button"
                            class="btn btn-sm"
                            :class="view === 'timeline' ? 'btn-primary' : 'btn-ghost'"
                            @click="view = 'timeline'"
                        >
                            时间线
                        </button>
                    </div>
                </div>
            </header>

            <p
                v-if="error"
                class="mt-4 rounded-lg bg-red-900/60 px-3 py-2 text-sm text-red-200"
            >
                {{ error }}
            </p>

            <div
                v-if="loading"
                class="mt-4 grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6"
            >
                <div
                    v-for="index in 12"
                    :key="index"
                    class="aspect-[3/4] animate-pulse rounded-lg bg-neutral-800"
                ></div>
            </div>

            <p v-else-if="visible.length === 0" class="mt-16 text-center text-sm text-neutral-500">
                暂无记录
            </p>

            <div
                v-else-if="view === 'wall'"
                class="mt-4 grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6"
            >
                <RecordCard
                    v-for="(record, index) in visible"
                    :key="recordKey(record, index)"
                    :record="record"
                    @select="openRecord"
                />
            </div>

            <section v-else class="mt-4 space-y-8">
                <div v-for="group in timeline" :key="group.month">
                    <div class="mb-3 flex items-center gap-2">
                        <h2 class="text-lg font-semibold">{{ group.month }}</h2>
                        <span class="text-xs text-neutral-500">{{ group.records.length }}</span>
                    </div>
                    <div
                        class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6"
                    >
                        <RecordCard
                            v-for="(record, index) in group.records"
                            :key="`${group.month}-${recordKey(record, index)}`"
                            :record="record"
                            @select="openRecord"
                        />
                    </div>
                </div>
            </section>

            <RecordDetail v-if="selected" :record="selected" @close="selected = null" />
        </div>
    </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import RecordCard from './components/RecordCard.vue';
import RecordDetail from './components/RecordDetail.vue';
import type { WatchRecord } from './types';
import { buildTimeline, getStatus, getTitle, searchText, sortRecords } from './utils';

type TypeFilter = 'all' | 'movie' | 'tv';
type ViewMode = 'wall' | 'timeline';

interface SyncResponse {
    ok?: boolean;
    error?: string;
}

const records = ref<WatchRecord[]>([]);
const loading = ref(true);
const error = ref('');
const syncing = ref(false);
const syncMessage = ref('');
const query = ref('');
const typeFilter = ref<TypeFilter>('all');
const yearFilter = ref('all');
const statusFilter = ref('all');
const view = ref<ViewMode>('wall');
const selected = ref<WatchRecord | null>(null);

async function fetchRecords() {
    try {
        const response = await fetch('/stream/api/records');
        if (!response.ok) throw new Error('load failed');
        const data: unknown = await response.json();
        records.value = Array.isArray(data) ? (data as WatchRecord[]) : [];
        error.value = '';
    } catch {
        error.value = '加载失败';
    }
}

onMounted(async () => {
    await fetchRecords();
    loading.value = false;
});

const yearOptions = computed(() => {
    const years = new Set<number>();
    for (const record of records.value) {
        const year = record.info?.year;
        if (year) years.add(year);
    }
    return Array.from(years).sort((left, right) => right - left);
});

const visible = computed(() => {
    const terms = query.value
        .trim()
        .toLocaleLowerCase()
        .split(/\s+/)
        .filter(Boolean);
    const filtered = records.value.filter((record) => {
        if (typeFilter.value !== 'all' && record.type !== typeFilter.value) return false;
        if (yearFilter.value !== 'all' && String(record.info?.year ?? '') !== yearFilter.value) {
            return false;
        }
        if (statusFilter.value !== 'all' && getStatus(record) !== statusFilter.value) return false;
        if (terms.length > 0) {
            const text = searchText(record);
            if (!terms.every((term) => text.includes(term))) return false;
        }
        return true;
    });
    return sortRecords(filtered);
});

const timeline = computed(() => buildTimeline(visible.value));

function recordKey(record: WatchRecord, index: number): string {
    return `${record.info?.year ?? ''}-${getTitle(record)}-${index}`;
}

function openRecord(record: WatchRecord) {
    selected.value = record;
}

async function sync() {
    if (syncing.value) return;
    syncing.value = true;
    syncMessage.value = '';
    try {
        const response = await fetch('/stream/api/sync', { method: 'POST' });
        const data = (await response.json().catch(() => null)) as SyncResponse | null;
        if (!response.ok || !data?.ok) throw new Error(data?.error ?? 'sync failed');
        await fetchRecords();
        syncMessage.value = '已同步';
        window.setTimeout(() => {
            if (syncMessage.value === '已同步') syncMessage.value = '';
        }, 2500);
    } catch {
        syncMessage.value = '同步失败';
    } finally {
        syncing.value = false;
    }
}
</script>
