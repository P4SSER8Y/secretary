<template>
    <div
        class="fixed inset-0 z-50 overflow-y-auto bg-black/70 p-3 sm:p-6"
        role="dialog"
        aria-modal="true"
        @click.self="close"
    >
        <div class="relative mx-auto w-full max-w-4xl rounded-xl bg-neutral-900 shadow-2xl">
            <button
                type="button"
                class="btn btn-ghost btn-sm btn-circle absolute right-2 top-2"
                aria-label="关闭"
                @click="close"
            >
                ✕
            </button>
            <div class="grid gap-5 p-4 sm:p-6 md:grid-cols-[220px_1fr]">
                <div class="mx-auto w-2/3 max-w-[220px] md:w-full">
                    <div class="aspect-[3/4] overflow-hidden rounded-lg bg-neutral-800">
                        <Poster :record="record" :alt="title" />
                    </div>
                </div>

                <div class="min-w-0">
                    <h2 class="text-2xl font-semibold leading-tight">{{ title }}</h2>
                    <p v-if="originalTitle" class="mt-1 text-sm text-neutral-400">{{ originalTitle }}</p>

                    <div class="mt-3 flex flex-wrap items-center gap-2 text-xs text-neutral-400">
                        <span v-if="info.year">{{ info.year }}</span>
                        <span class="badge badge-outline badge-sm">{{ typeLabel }}</span>
                        <span v-if="info.series">{{ info.series }}</span>
                        <span v-if="info.season">第 {{ info.season }} 季</span>
                        <span v-if="info.eposides">共 {{ info.eposides }} 集</span>
                    </div>

                    <div v-if="tags.length" class="mt-3 flex flex-wrap gap-1.5">
                        <span
                            v-for="tag in tags"
                            :key="tag"
                            class="rounded bg-neutral-800 px-1.5 py-0.5 text-xs text-neutral-300"
                        >
                            {{ tag }}
                        </span>
                    </div>

                    <div v-if="links.length" class="mt-3 flex flex-wrap gap-3 text-xs text-neutral-500">
                        <span v-for="link in links" :key="link">{{ link }}</span>
                    </div>

                    <div class="mt-5 space-y-4">
                        <div
                            v-for="(note, index) in notes"
                            :key="index"
                            class="border-t border-white/10 pt-3"
                        >
                            <div class="flex flex-wrap items-center gap-2 text-xs text-neutral-400">
                                <span
                                    v-if="note.status"
                                    class="rounded bg-neutral-800 px-1.5 py-0.5 text-neutral-300"
                                >
                                    {{ getStatusLabel(note.status) }}
                                </span>
                                <RatingStars
                                    v-if="note.rate !== undefined"
                                    :value="note.rate"
                                    class="text-sm"
                                />
                                <span v-if="formatDate(getNoteDate(note))">
                                    {{ formatDate(getNoteDate(note)) }}
                                </span>
                                <span v-if="note.where">{{ note.where }}</span>
                            </div>
                            <p
                                v-if="note.comment"
                                class="mt-2 whitespace-pre-wrap text-sm leading-6 text-neutral-200"
                            >
                                {{ note.comment }}
                            </p>
                            <div
                                v-if="note.eposides?.length"
                                class="mt-3 grid gap-x-6 gap-y-1 text-xs text-neutral-400 sm:grid-cols-2"
                            >
                                <div
                                    v-for="(episode, episodeIndex) in note.eposides"
                                    :key="episodeIndex"
                                    class="flex justify-between gap-2"
                                >
                                    <span>第 {{ episode.eposide }} 集</span>
                                    <span>{{ formatDate(parseDate(episode.timestamp)) }}</span>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from 'vue';
import Poster from './Poster.vue';
import RatingStars from './RatingStars.vue';
import type { Info, WatchRecord } from '../types';
import {
    formatDate,
    getNoteDate,
    getOriginalTitle,
    getStatusLabel,
    getTitle,
    parseDate,
} from '../utils';

const props = defineProps<{
    record: WatchRecord;
}>();

const emit = defineEmits<{
    (event: 'close'): void;
}>();

const info = computed<Info>(() => props.record.info ?? {});
const title = computed(() => getTitle(props.record));
const originalTitle = computed(() => getOriginalTitle(props.record));
const tags = computed(() => info.value.tags ?? []);
const links = computed(() => info.value.links ?? []);
const typeLabel = computed(() => (props.record.type === 'tv' ? '剧集' : '电影'));
const notes = computed(() => {
    const items = [...(props.record.notes ?? [])];
    items.sort((left, right) => {
        const leftDate = getNoteDate(left);
        const rightDate = getNoteDate(right);
        if (leftDate && rightDate) return rightDate.valueOf() - leftDate.valueOf();
        if (leftDate) return -1;
        if (rightDate) return 1;
        return 0;
    });
    return items;
});

function close() {
    emit('close');
}

function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') close();
}

onMounted(() => {
    window.addEventListener('keydown', onKeydown);
    document.body.style.overflow = 'hidden';
});

onBeforeUnmount(() => {
    window.removeEventListener('keydown', onKeydown);
    document.body.style.overflow = '';
});
</script>
