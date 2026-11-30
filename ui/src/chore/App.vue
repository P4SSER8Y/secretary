<script setup lang="ts">
import axios from 'axios';
import { computed, onMounted, reactive, ref } from 'vue';

const API = '/chore/api';

type Tab = 'tasks' | 'anniversaries';

interface TaskRule {
    type: string;
    n: number;
    weekday: number | null;
}

interface Task {
    id: string;
    title: string;
    enabled: boolean;
    rule: TaskRule;
    rule_text: string;
    anchor: string;
    last_done: string | null;
    history: string[];
    done_count: number;
    next_due: string | null;
    days_left: number | null;
    overdue: boolean;
    due_text: string | null;
}

interface Anniversary {
    id: string;
    title: string;
    calendar: string;
    month: number;
    day: number;
    leap: boolean;
    year: number | null;
    remind_days: number;
    unit: string;
    enabled: boolean;
    date_text: string;
    next_date: string | null;
    days_left: number | null;
}

interface BoardItem {
    kind: string;
    title: string;
    note: string;
}

const WEEKDAYS = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];

function todayStr(): string {
    const d = new Date();
    const m = `${d.getMonth() + 1}`.padStart(2, '0');
    const day = `${d.getDate()}`.padStart(2, '0');
    return `${d.getFullYear()}-${m}-${day}`;
}

const tab = ref<Tab>('tasks');
const tasks = ref<Task[]>([]);
const anniversaries = ref<Anniversary[]>([]);
const board = ref<BoardItem[]>([]);
const message = ref('');
const showTaskForm = ref(false);
const expanded = ref<Record<string, boolean>>({});
function toggleHistory(id: string) {
    expanded.value[id] = !expanded.value[id];
}
const showAnnForm = ref(false);

const taskForm = reactive({
    id: '',
    title: '',
    type: 'every_n_days',
    n: 3,
    weekday: 6,
    anchor: todayStr(),
    last_done: todayStr(),
});

const annForm = reactive({
    id: '',
    title: '',
    calendar: 'solar',
    month: 1,
    day: 1,
    leap: false,
    year: '',
    remind_days: 7,
    unit: 'years',
});

const taskFormTitle = computed(() => (taskForm.id ? '编辑待办' : '新增待办'));
const annFormTitle = computed(() => (annForm.id ? '编辑纪念日' : '新增纪念日'));

function toast(msg: string) {
    message.value = msg;
    window.setTimeout(() => {
        if (message.value === msg) message.value = '';
    }, 3000);
}

async function getJson(url: string): Promise<Record<string, unknown>> {
    const res = await axios.get(url);
    return res.data as Record<string, unknown>;
}

function formBody(data: Record<string, unknown>): URLSearchParams {
    const params = new URLSearchParams();
    Object.entries(data).forEach(([k, v]) => {
        if (v === null || v === undefined || v === '') return;
        params.append(k, String(v));
    });
    return params;
}

async function postForm(url: string, data: Record<string, unknown>) {
    return axios.post(url, formBody(data), {
        headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    });
}

async function loadTasks() {
    try {
        const data = await getJson(`${API}/tasks`);
        tasks.value = (data.tasks as Task[]) ?? [];
    } catch {
        toast('加载待办失败');
    }
}

async function loadAnniversaries() {
    try {
        const data = await getJson(`${API}/anniversaries`);
        anniversaries.value = (data.anniversaries as Anniversary[]) ?? [];
    } catch {
        toast('加载纪念日失败');
    }
}

async function loadBoard() {
    try {
        const data = await getJson(`${API}/board`);
        board.value = (data.items as BoardItem[]) ?? [];
    } catch {
        board.value = [];
    }
}

async function refreshAll() {
    await Promise.all([loadTasks(), loadAnniversaries(), loadBoard()]);
}

function resetTaskForm() {
    taskForm.id = '';
    taskForm.title = '';
    taskForm.type = 'every_n_days';
    taskForm.n = 3;
    taskForm.weekday = 6;
    taskForm.anchor = todayStr();
    taskForm.last_done = todayStr();
}

function editTask(task: Task) {
    taskForm.id = task.id;
    taskForm.title = task.title;
    taskForm.type = task.rule.type;
    taskForm.n = task.rule.n;
    taskForm.weekday = task.rule.weekday ?? 6;
    taskForm.anchor = task.anchor;
    taskForm.last_done = task.last_done ?? '';
    showTaskForm.value = true;
}

async function saveTask() {
    if (!taskForm.title.trim()) {
        toast('标题不能为空');
        return;
    }
    try {
        const payload = {
            title: taskForm.title,
            type: taskForm.type,
            n: taskForm.n,
            weekday: taskForm.type === 'first_weekday_after' ? taskForm.weekday : '',
            anchor: taskForm.anchor,
            last_done: taskForm.last_done,
        };
        if (taskForm.id) {
            await postForm(`${API}/tasks/${taskForm.id}`, payload);
        } else {
            await postForm(`${API}/tasks`, payload);
        }
        showTaskForm.value = false;
        resetTaskForm();
        await refreshAll();
        toast('已保存');
    } catch {
        toast('保存失败');
    }
}

async function completeTask(task: Task) {
    try {
        await postForm(`${API}/tasks/${task.id}/done`, {});
        await refreshAll();
    } catch {
        toast('操作失败');
    }
}

async function undoTask(task: Task) {
    try {
        await postForm(`${API}/tasks/${task.id}/undo`, {});
        await refreshAll();
    } catch {
        toast('撤销失败');
    }
}

async function toggleTask(task: Task) {
    try {
        await postForm(`${API}/tasks/${task.id}`, { enabled: (!task.enabled).toString() });
        await refreshAll();
    } catch {
        toast('操作失败');
    }
}

async function removeTask(task: Task) {
    if (!window.confirm(`删除待办「${task.title}」？`)) return;
    try {
        await axios.delete(`${API}/tasks/${task.id}`);
        await refreshAll();
    } catch {
        toast('删除失败');
    }
}

function resetAnnForm() {
    annForm.id = '';
    annForm.title = '';
    annForm.calendar = 'solar';
    annForm.month = 1;
    annForm.day = 1;
    annForm.leap = false;
    annForm.year = '';
    annForm.remind_days = 7;
    annForm.unit = 'years';
}

function editAnniversary(item: Anniversary) {
    annForm.id = item.id;
    annForm.title = item.title;
    annForm.calendar = item.calendar;
    annForm.month = item.month;
    annForm.day = item.day;
    annForm.leap = item.leap;
    annForm.year = item.year ? `${item.year}` : '';
    annForm.remind_days = item.remind_days;
    annForm.unit = item.unit;
    showAnnForm.value = true;
}

async function saveAnniversary() {
    if (!annForm.title.trim()) {
        toast('标题不能为空');
        return;
    }
    try {
        const payload = {
            title: annForm.title,
            calendar: annForm.calendar,
            month: annForm.month,
            day: annForm.day,
            leap: annForm.leap ? 'true' : 'false',
            year: annForm.year,
            remind_days: annForm.remind_days,
            unit: annForm.unit,
        };
        if (annForm.id) {
            await postForm(`${API}/anniversaries/${annForm.id}`, payload);
        } else {
            await postForm(`${API}/anniversaries`, payload);
        }
        showAnnForm.value = false;
        resetAnnForm();
        await refreshAll();
        toast('已保存');
    } catch {
        toast('保存失败');
    }
}

async function toggleAnniversary(item: Anniversary) {
    try {
        await postForm(`${API}/anniversaries/${item.id}`, {
            enabled: (!item.enabled).toString(),
        });
        await refreshAll();
    } catch {
        toast('操作失败');
    }
}

async function removeAnniversary(item: Anniversary) {
    if (!window.confirm(`删除纪念日「${item.title}」？`)) return;
    try {
        await axios.delete(`${API}/anniversaries/${item.id}`);
        await refreshAll();
    } catch {
        toast('删除失败');
    }
}

function daysLabel(days: number | null): string {
    if (days === null || days === undefined) return '—';
    if (days < 0) return `逾期${-days}天`;
    if (days === 0) return '今天';
    return `${days}天后`;
}

onMounted(refreshAll);
</script>

<template>
    <div class="min-h-dvh bg-neutral-900 text-neutral-100">
        <div class="mx-auto w-full max-w-2xl px-4 pb-28 pt-4">
            <header class="flex items-center justify-between">
                <h1 class="text-2xl font-bold tracking-wide">家务 · 纪念日</h1>
                <a href="/" class="btn btn-ghost btn-sm">首页</a>
            </header>

            <p v-if="message" class="mt-3 rounded-lg bg-red-900/60 px-3 py-2 text-sm text-red-200">
                {{ message }}
            </p>

            <div class="mt-4 flex gap-2">
                <button
                    class="btn btn-sm flex-1"
                    :class="tab === 'tasks' ? 'btn-primary' : 'btn-ghost'"
                    @click="tab = 'tasks'"
                >
                    待办
                </button>
                <button
                    class="btn btn-sm flex-1"
                    :class="tab === 'anniversaries' ? 'btn-primary' : 'btn-ghost'"
                    @click="tab = 'anniversaries'"
                >
                    纪念日
                </button>
            </div>

            <!-- Kindle 上会显示的条目预览 -->
            <section class="mt-4 rounded-xl bg-neutral-800/70 p-3">
                <div class="mb-2 text-xs uppercase tracking-wider text-neutral-400">
                    Kindle 上显示（{{ board.length }}/6）
                </div>
                <ul class="space-y-1 text-sm">
                    <li v-for="(item, i) in board" :key="i" class="flex justify-between gap-3">
                        <span :class="item.kind === 'anniversary' ? 'font-bold' : ''">
                            {{ item.kind === 'anniversary' ? '★' : '□' }} {{ item.title }}
                        </span>
                        <span :class="item.note === '今天' || item.note.startsWith('逾期') ? 'text-neutral-100' : 'text-neutral-400'">
                            {{ item.note }}
                        </span>
                    </li>
                    <li v-if="board.length === 0" class="text-neutral-500">暂无</li>
                </ul>
            </section>

            <!-- 待办 -->
            <section v-if="tab === 'tasks'" class="mt-4 space-y-2">
                <div
                    v-for="task in tasks"
                    :key="task.id"
                    class="rounded-xl bg-neutral-800/70 p-3"
                    :class="!task.enabled ? 'opacity-50' : ''"
                >
                    <div class="flex items-center gap-3">
                        <input
                            type="checkbox"
                            class="checkbox checkbox-sm"
                            :checked="false"
                            @change="completeTask(task)"
                        />
                        <div class="min-w-0 flex-1">
                            <div class="truncate font-medium">{{ task.title }}</div>
                            <div class="mt-1 flex flex-wrap items-center gap-2 text-xs text-neutral-400">
                                <span class="rounded bg-neutral-700 px-1.5 py-0.5">{{ task.rule_text }}</span>
                                <span :class="task.overdue ? 'text-red-300' : ''">
                                    {{ task.due_text ?? '—' }}
                                </span>
                                <span v-if="task.next_due" class="text-neutral-500">{{ task.next_due }}</span>
                            </div>
                            <div class="mt-1 flex flex-wrap items-center gap-2 text-xs">
                                <span v-if="task.last_done" class="text-neutral-500">
                                    上次完成 {{ task.last_done }}
                                </span>
                                <button
                                    v-if="task.done_count"
                                    class="text-neutral-400 underline decoration-dotted underline-offset-2"
                                    @click="toggleHistory(task.id)"
                                >
                                    已完成 {{ task.done_count }} 次
                                </button>
                            </div>
                        </div>
                    </div>
                    <div
                        v-if="expanded[task.id] && task.history?.length"
                        class="mt-2 space-y-1 rounded-lg bg-neutral-900/60 p-2 text-xs text-neutral-400"
                    >
                        <div v-for="(d, i) in task.history" :key="d + i" class="flex justify-between">
                            <span>{{ d }}</span>
                            <span class="text-neutral-600">{{ i === 0 ? '最近' : '' }}</span>
                        </div>
                    </div>
                    <div class="mt-2 flex justify-end gap-2 text-xs">
                        <button class="btn btn-ghost btn-xs" @click="undoTask(task)">撤销</button>
                        <button class="btn btn-ghost btn-xs" @click="editTask(task)">编辑</button>
                        <button class="btn btn-ghost btn-xs" @click="toggleTask(task)">
                            {{ task.enabled ? '停用' : '启用' }}
                        </button>
                        <button class="btn btn-ghost btn-xs text-red-300" @click="removeTask(task)">
                            删除
                        </button>
                    </div>
                </div>
                <p v-if="tasks.length === 0" class="py-6 text-center text-sm text-neutral-500">
                    还没有待办
                </p>
            </section>

            <!-- 纪念日 -->
            <section v-if="tab === 'anniversaries'" class="mt-4 space-y-2">
                <div
                    v-for="item in anniversaries"
                    :key="item.id"
                    class="rounded-xl bg-neutral-800/70 p-3"
                    :class="!item.enabled ? 'opacity-50' : ''"
                >
                    <div class="flex items-center gap-3">
                        <span class="text-lg">★</span>
                        <div class="min-w-0 flex-1">
                            <div class="truncate font-bold">{{ item.title }}</div>
                            <div class="mt-1 flex flex-wrap items-center gap-2 text-xs text-neutral-400">
                                <span class="rounded bg-neutral-700 px-1.5 py-0.5">{{ item.date_text }}</span>
                                <span>{{ daysLabel(item.days_left) }}</span>
                                <span v-if="item.next_date" class="text-neutral-500">{{ item.next_date }}</span>
                                <span class="text-neutral-500">提前{{ item.remind_days }}天</span>
                            </div>
                        </div>
                    </div>
                    <div class="mt-2 flex justify-end gap-2 text-xs">
                        <button class="btn btn-ghost btn-xs" @click="editAnniversary(item)">编辑</button>
                        <button class="btn btn-ghost btn-xs" @click="toggleAnniversary(item)">
                            {{ item.enabled ? '停用' : '启用' }}
                        </button>
                        <button class="btn btn-ghost btn-xs text-red-300" @click="removeAnniversary(item)">
                            删除
                        </button>
                    </div>
                </div>
                <p v-if="anniversaries.length === 0" class="py-6 text-center text-sm text-neutral-500">
                    还没有纪念日
                </p>
            </section>
        </div>

        <!-- 底部操作 -->
        <div class="fixed inset-x-0 bottom-0 border-t border-neutral-800 bg-neutral-900/95 px-4 py-3">
            <div class="mx-auto w-full max-w-2xl">
                <button
                    v-if="tab === 'tasks'"
                    class="btn btn-primary w-full"
                    @click="showTaskForm = true"
                >
                    新增待办
                </button>
                <button v-else class="btn btn-primary w-full" @click="showAnnForm = true">
                    新增纪念日
                </button>
            </div>
        </div>

        <!-- 待办表单 -->
        <div
            v-if="showTaskForm"
            class="fixed inset-0 z-20 flex items-end bg-black/60 sm:items-center sm:justify-center"
            @click.self="showTaskForm = false"
        >
            <div class="w-full rounded-t-2xl bg-neutral-800 p-4 sm:max-w-lg sm:rounded-2xl">
                <h2 class="mb-3 text-lg font-bold">{{ taskFormTitle }}</h2>
                <label class="mb-2 block text-sm">
                    <span class="text-neutral-400">标题</span>
                    <input v-model="taskForm.title" class="input input-bordered mt-1 w-full" placeholder="拖地" />
                </label>
                <label class="mb-2 block text-sm">
                    <span class="text-neutral-400">循环</span>
                    <select v-model="taskForm.type" class="select select-bordered mt-1 w-full">
                        <option value="every_n_days">每 N 天</option>
                        <option value="first_weekday_after">N 天后的第一个周X</option>
                    </select>
                </label>
                <div class="mb-2 flex gap-2">
                    <label class="block flex-1 text-sm">
                        <span class="text-neutral-400">N 天</span>
                        <input v-model.number="taskForm.n" type="number" min="1" class="input input-bordered mt-1 w-full" />
                    </label>
                    <label v-if="taskForm.type === 'first_weekday_after'" class="block flex-1 text-sm">
                        <span class="text-neutral-400">周几</span>
                        <select v-model.number="taskForm.weekday" class="select select-bordered mt-1 w-full">
                            <option v-for="(name, i) in WEEKDAYS" :key="name" :value="i + 1">{{ name }}</option>
                        </select>
                    </label>
                </div>
                <label class="mb-4 block text-sm">
                    <span class="text-neutral-400">上次完成</span>
                    <span class="ml-1 text-xs text-neutral-500">留空 = 从没做过</span>
                    <input v-model="taskForm.last_done" type="date" class="input input-bordered mt-1 w-full" />
                </label>
                <label class="mb-4 block text-sm">
                    <span class="text-neutral-400">首次到期日</span>
                    <span class="ml-1 text-xs text-neutral-500">仅在上次完成为空时用</span>
                    <input v-model="taskForm.anchor" type="date" class="input input-bordered mt-1 w-full" />
                </label>
                <div class="flex gap-2">
                    <button class="btn btn-ghost flex-1" @click="showTaskForm = false">取消</button>
                    <button class="btn btn-primary flex-1" @click="saveTask">保存</button>
                </div>
            </div>
        </div>

        <!-- 纪念日表单 -->
        <div
            v-if="showAnnForm"
            class="fixed inset-0 z-20 flex items-end bg-black/60 sm:items-center sm:justify-center"
            @click.self="showAnnForm = false"
        >
            <div class="w-full rounded-t-2xl bg-neutral-800 p-4 sm:max-w-lg sm:rounded-2xl">
                <h2 class="mb-3 text-lg font-bold">{{ annFormTitle }}</h2>
                <label class="mb-2 block text-sm">
                    <span class="text-neutral-400">标题</span>
                    <input v-model="annForm.title" class="input input-bordered mt-1 w-full" placeholder="妈妈生日" />
                </label>
                <label class="mb-2 block text-sm">
                    <span class="text-neutral-400">历法</span>
                    <select v-model="annForm.calendar" class="select select-bordered mt-1 w-full">
                        <option value="solar">公历</option>
                        <option value="lunar">农历</option>
                    </select>
                </label>
                <div class="mb-2 flex gap-2">
                    <label class="block flex-1 text-sm">
                        <span class="text-neutral-400">月</span>
                        <input v-model.number="annForm.month" type="number" min="1" max="12" class="input input-bordered mt-1 w-full" />
                    </label>
                    <label class="block flex-1 text-sm">
                        <span class="text-neutral-400">日</span>
                        <input v-model.number="annForm.day" type="number" min="1" max="30" class="input input-bordered mt-1 w-full" />
                    </label>
                </div>
                <label v-if="annForm.calendar === 'lunar'" class="mb-2 flex items-center gap-2 text-sm">
                    <input v-model="annForm.leap" type="checkbox" class="checkbox checkbox-sm" />
                    <span class="text-neutral-400">闰月</span>
                </label>
                <div class="mb-2 flex gap-2">
                    <label class="block flex-1 text-sm">
                        <span class="text-neutral-400">起始年份（可空）</span>
                        <input v-model="annForm.year" class="input input-bordered mt-1 w-full" placeholder="1962" />
                    </label>
                    <label class="block flex-1 text-sm">
                        <span class="text-neutral-400">提前提醒（天）</span>
                        <input v-model.number="annForm.remind_days" type="number" min="0" max="60" class="input input-bordered mt-1 w-full" />
                    </label>
                </div>
                <label class="mb-4 block text-sm">
                    <span class="text-neutral-400">计数单位</span>
                    <select v-model="annForm.unit" class="select select-bordered mt-1 w-full">
                        <option value="years">周年</option>
                        <option value="age">岁</option>
                    </select>
                </label>
                <div class="flex gap-2">
                    <button class="btn btn-ghost flex-1" @click="showAnnForm = false">取消</button>
                    <button class="btn btn-primary flex-1" @click="saveAnniversary">保存</button>
                </div>
            </div>
        </div>
    </div>
</template>
