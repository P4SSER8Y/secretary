export interface Episode {
    eposide?: string | number;
    timestamp?: string;
}

export interface Note {
    status?: string;
    rate?: number;
    timestamp?: string;
    where?: string;
    comment?: string;
    eposides?: Episode[];
}

export interface Info {
    year?: number;
    title?: string;
    localTitle?: string;
    poster?: string[];
    tags?: string[];
    links?: string[];
    series?: string;
    season?: number;
    eposides?: number;
    seasons?: number;
}

export interface WatchRecord {
    type?: string;
    info?: Info;
    notes?: Note[];
    _template?: string;
}

export interface TimelineGroup {
    month: string;
    records: WatchRecord[];
}
