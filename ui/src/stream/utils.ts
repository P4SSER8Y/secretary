import dayjs, { Dayjs } from 'dayjs';
import type { Note, TimelineGroup, WatchRecord } from './types';

const STATUS_LABELS: Record<string, string> = {
    done: '看过',
    ing: '在看',
    abandoned: '弃剧',
    suspended: '搁置',
};

export function parseDate(value?: string): Dayjs | null {
    if (!value) return null;
    const parsed = dayjs(value);
    if (parsed.isValid()) return parsed;
    const fallback = dayjs(value.trim().replace(' ', 'T'));
    return fallback.isValid() ? fallback : null;
}

function maxDate(dates: Dayjs[]): Dayjs | null {
    return dates.reduce<Dayjs | null>((latest, date) => {
        if (!latest || date.isAfter(latest)) return date;
        return latest;
    }, null);
}

function episodeDates(note: Note): Dayjs[] {
    return (note.eposides ?? [])
        .map((episode) => parseDate(episode.timestamp))
        .filter((date): date is Dayjs => date !== null);
}

export function getNoteDate(note: Note): Dayjs | null {
    const dates = episodeDates(note);
    if (dates.length > 0) return maxDate(dates);
    return parseDate(note.timestamp);
}

export function getRecordDate(record: WatchRecord): Dayjs | null {
    return maxDate(
        (record.notes ?? [])
            .map((note) => getNoteDate(note))
            .filter((date): date is Dayjs => date !== null)
    );
}

export function getLatestNote(record: WatchRecord): Note | null {
    let latest: Note | null = null;
    let latestDate: Dayjs | null = null;
    for (const note of record.notes ?? []) {
        const date = getNoteDate(note);
        if (!latest) {
            latest = note;
            latestDate = date;
            continue;
        }
        if (date && (!latestDate || date.isAfter(latestDate))) {
            latest = note;
            latestDate = date;
        }
    }
    return latest;
}

export function getStatus(record: WatchRecord): string {
    return getLatestNote(record)?.status ?? 'done';
}

export function getStatusLabel(status: string): string {
    return STATUS_LABELS[status] ?? status;
}

export function getTitle(record: WatchRecord): string {
    return record.info?.localTitle || record.info?.title || '?';
}

export function getOriginalTitle(record: WatchRecord): string {
    const localTitle = record.info?.localTitle;
    const title = record.info?.title;
    if (localTitle && title && localTitle !== title) return title;
    return '';
}

export function formatDate(date: Dayjs | null): string {
    return date ? date.format('YYYY-MM-DD') : '';
}

export function posterUrl(name?: string): string | null {
    if (!name) return null;
    if (/^https?:\/\//i.test(name)) return name;
    return `/stream/api/media/${encodeURIComponent(name)}`;
}

export function searchText(record: WatchRecord): string {
    const info = record.info;
    const fields: Array<string | number | undefined> = [
        info?.title,
        info?.localTitle,
        info?.series,
        info?.year,
        record.type === 'tv' ? '剧集' : '电影',
        getStatusLabel(getStatus(record)),
        ...(info?.tags ?? []),
        ...(info?.links ?? []),
    ];
    return fields.filter((field) => field !== undefined).join(' ').toLocaleLowerCase();
}

export function sortRecords(records: WatchRecord[]): WatchRecord[] {
    return [...records].sort((left, right) => {
        const leftDate = getRecordDate(left);
        const rightDate = getRecordDate(right);
        if (leftDate && rightDate) return rightDate.valueOf() - leftDate.valueOf();
        if (leftDate) return -1;
        if (rightDate) return 1;
        const leftYear = left.info?.year ?? 0;
        const rightYear = right.info?.year ?? 0;
        if (leftYear !== rightYear) return rightYear - leftYear;
        return getTitle(left).localeCompare(getTitle(right));
    });
}

export function buildTimeline(records: WatchRecord[]): TimelineGroup[] {
    const months = new Map<string, Set<WatchRecord>>();

    for (const record of records) {
        const recordMonths = new Set<string>();
        for (const note of record.notes ?? []) {
            const episodeTimestamps = (note.eposides ?? [])
                .map((episode) => episode.timestamp)
                .filter((timestamp): timestamp is string => Boolean(timestamp));
            let dates = episodeTimestamps
                .map((timestamp) => parseDate(timestamp))
                .filter((date): date is Dayjs => date !== null);
            if (dates.length === 0) {
                const date = parseDate(note.timestamp);
                dates = date ? [date] : [];
            }
            for (const date of dates) recordMonths.add(date.format('YYYY-MM'));
        }
        for (const month of recordMonths) {
            const group = months.get(month) ?? new Set<WatchRecord>();
            group.add(record);
            months.set(month, group);
        }
    }

    return Array.from(months.entries())
        .map(([month, group]) => ({
            month,
            records: sortRecords(Array.from(group)),
        }))
        .sort((left, right) => right.month.localeCompare(left.month));
}
