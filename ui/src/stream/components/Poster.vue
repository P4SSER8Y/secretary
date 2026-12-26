<template>
    <img
        v-if="src"
        :src="src"
        :alt="alt"
        class="h-full w-full object-cover"
        loading="lazy"
        decoding="async"
        @error="next"
    />
    <div v-else class="flex h-full w-full items-center justify-center bg-neutral-800 text-xs text-neutral-500">
        无海报
    </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { WatchRecord } from '../types';
import { posterUrl } from '../utils';

const props = defineProps<{
    record: WatchRecord;
    alt?: string;
}>();

const index = ref(0);
const posters = computed(() => props.record.info?.poster ?? []);
const src = computed(() => posterUrl(posters.value[index.value]));

function next() {
    if (index.value + 1 < posters.value.length) index.value += 1;
    else index.value = posters.value.length;
}

watch(
    () => props.record,
    () => {
        index.value = 0;
    }
);
</script>
