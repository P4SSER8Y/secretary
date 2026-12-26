<template>
    <span
        class="inline-flex items-center gap-0.5 leading-none"
        role="img"
        :aria-label="`评分 ${filled} / ${max}`"
    >
        <span
            v-for="index in max"
            :key="index"
            aria-hidden="true"
            :class="index <= filled ? 'text-amber-300' : 'text-neutral-500'"
        >
            {{ index <= filled ? '★' : '☆' }}
        </span>
    </span>
</template>

<script setup lang="ts">
import { computed } from 'vue';

const props = withDefaults(
    defineProps<{
        value?: number;
        max?: number;
    }>(),
    {
        value: 0,
        max: 5,
    }
);

const filled = computed(() => Math.max(0, Math.min(props.max, Math.round(props.value ?? 0))));
</script>
