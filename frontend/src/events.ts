export interface AppEventMap {
    "ui:render": undefined;
    "ui:set-state": undefined;
    "account:render": undefined;
    "account:dropdown": undefined;
    "cloud:refresh": { refreshQuota?: boolean } | undefined;
    "console:reset": undefined;
    "launch:abort-auto": undefined;
}

type Handler<T> = (payload: T) => void;

class TypedEventBus {
    private listeners = new Map<keyof AppEventMap, Set<Handler<any>>>();

    on<K extends keyof AppEventMap>(event: K, handler: Handler<AppEventMap[K]>): () => void {
        let set = this.listeners.get(event);
        if (!set) {
            set = new Set();
            this.listeners.set(event, set);
        }
        set.add(handler);
        return () => {
            set?.delete(handler);
        };
    }

    emit<K extends keyof AppEventMap>(
        event: K,
        ...args: AppEventMap[K] extends undefined ? [] : [AppEventMap[K]]
    ): void {
        const set = this.listeners.get(event);
        if (!set) return;
        const payload = args[0] as AppEventMap[K];
        for (const fn of set) {
            try {
                fn(payload);
            } catch (err) {
                console.error(`[events] Error in listener for "${String(event)}":`, err);
            }
        }
    }
}

export const appEvents = new TypedEventBus();
