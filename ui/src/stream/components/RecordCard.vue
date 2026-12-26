<template>
    <button
        type="button"
        class="group flex w-full flex-col overflow-hidden rounded-lg bg-neutral-800/70 text-left transition hover:bg-neutral-800"
        @click="emit('select', record)"
    >
        <div class="relative aspect-[3/4] overflow-hidden bg-neutral-800">
            <Poster
                :record="record"
                :alt="title"
                class="transition duration-300 group-hover:scale-[1.03]"
            />
            <span class="absolute left-2 top-2 rounded bg-black/60 px-1.5 py-0.5 text-[10px] text-neutral-200">
                {{ typeLabel }}
            </span>
            <div
                v-if="latestNote"
                class="absolute right-2 top-2 rounded bg-black/60 px-1.5 py-0.5"
            >
                <RatingStars :value="rating" class="text-xs" />
            </div>
            <span
                v-if="statusLabel"
                class="absolute bottom-2 left-2 rounded bg-rose-600/85 px-1.5 py-0.5 text-[10px] text-white"
            >
                {{ statusLabel }}
            </span>
        </div>
        <div class="min-w-0 space-y-1 p-2">
            <div class="line-clamp-2 text-sm font-medium leading-5">{{ title }}</div>
            <div class="flex min-w-0 items-center gap-2 text-[11px] text-neutral-400">
                <span v-if="record.info?.year">{{ record.info.year }}</span>
                <span v-if="originalTitle" class="truncate">{{ originalTitle }}</span>
            </div>
            <div v-if="date" class="text-[11px] text-neutral-500">{{ date }}</div>
        </div>
    </button>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import Poster from './Poster.vue';
import RatingStars from './RatingStars.vue';
import type { WatchRecord } from '../types';
import {
    formatDate,
    getLatestNote,
    getOriginalTitle,
    getRecordDate,
    getStatus,
    getStatusLabel,
    getTitle,
} from '../utils';

const props = defineProps<{
    record: WatchRecord;
}>();

const emit = defineEmits<{
    (event: 'select', record: WatchRecord): void;
}>();

const title = computed(() => getTitle(props.record));
const originalTitle = computed(() => getOriginalTitle(props.record));
const latestNote = computed(() => getLatestNote(props.record));
const rating = computed(() => latestNote.value?.rate ?? 0);
const status = computed(() => getStatus(props.record));
const statusLabel = computed(() => (status.value === 'done' ? '' : getStatusLabel(status.value)));
const typeLabel = computed(() => (props.record.type === 'tv' ? '剧' : '影'));
const date = computed(() => formatDate(getRecordDate(props.record)));
</script>
