// The realtime client (ADR 0008 phase 4): a small Echo-shaped API over the
// application's own WebSocket protocol — no Pusher/Reverb client and no new
// dependency. One same-origin connection to `/broadcasting/ws` (the session
// cookie authenticates it) is shared by every subscription; a logical
// channel name goes on the wire as a private channel (`users` subscribes to
// `private-users`), events arrive as `{type: 'event', channel, event, data}`
// frames, and a dropped connection reconnects with capped exponential
// backoff and resubscribes everything still listened to.

type Handler = (data: never) => void;

interface EventFrame {
    type: 'event';
    channel: string;
    event: string;
    data: unknown;
}

const FIRST_RETRY_MS = 1_000;
const MAX_RETRY_MS = 30_000;
const PING_MS = 30_000;

/** Handlers by wire channel, then by event name. */
const subscriptions = new Map<string, Map<string, Set<Handler>>>();

let socket: WebSocket | null = null;
let retryMs = FIRST_RETRY_MS;
let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
let pingTimer: ReturnType<typeof setInterval> | null = null;

function send(frame: Record<string, string>): void {
    if (socket?.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify(frame));
    }
}

function connect(): void {
    if (
        subscriptions.size === 0 ||
        socket?.readyState === WebSocket.OPEN ||
        socket?.readyState === WebSocket.CONNECTING
    ) {
        return;
    }
    const scheme = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const connection = new WebSocket(`${scheme}//${window.location.host}/broadcasting/ws`);
    socket = connection;

    connection.addEventListener('open', () => {
        retryMs = FIRST_RETRY_MS;
        for (const channel of subscriptions.keys()) {
            send({ type: 'subscribe', channel });
        }
        pingTimer = setInterval(() => send({ type: 'ping' }), PING_MS);
    });

    connection.addEventListener('message', (message: MessageEvent) => {
        if (typeof message.data !== 'string') {
            return;
        }
        let frame: Partial<EventFrame>;
        try {
            frame = JSON.parse(message.data) as Partial<EventFrame>;
        } catch {
            return;
        }
        if (frame.type !== 'event' || typeof frame.channel !== 'string' || typeof frame.event !== 'string') {
            return;
        }
        const handlers = subscriptions.get(frame.channel)?.get(frame.event);
        for (const handler of handlers ? [...handlers] : []) {
            (handler as (data: unknown) => void)(frame.data);
        }
    });

    connection.addEventListener('close', () => {
        if (socket !== connection) {
            return;
        }
        socket = null;
        if (pingTimer) {
            clearInterval(pingTimer);
            pingTimer = null;
        }
        if (subscriptions.size === 0 || reconnectTimer) {
            return;
        }
        reconnectTimer = setTimeout(() => {
            reconnectTimer = null;
            connect();
        }, retryMs);
        retryMs = Math.min(retryMs * 2, MAX_RETRY_MS);
    });
}

/** A private channel to listen on, Echo-style: `realtime.private('users')`. */
export interface RealtimeChannel {
    /**
     * Listen for `event` on this channel; returns the function that cancels
     * this one subscription (the channel itself is left, and the connection
     * closed, when its last listener goes).
     */
    listen<T>(event: string, handler: (data: T) => void): () => void;
}

function privateChannel(name: string): RealtimeChannel {
    const channel = name.startsWith('private-') ? name : `private-${name}`;
    return {
        listen<T>(event: string, handler: (data: T) => void): () => void {
            let events = subscriptions.get(channel);
            if (!events) {
                events = new Map();
                subscriptions.set(channel, events);
                send({ type: 'subscribe', channel });
            }
            let handlers = events.get(event);
            if (!handlers) {
                handlers = new Set();
                events.set(event, handlers);
            }
            handlers.add(handler as Handler);
            connect();

            let listening = true;
            return () => {
                if (!listening) {
                    return;
                }
                listening = false;
                handlers.delete(handler as Handler);
                if (handlers.size > 0) {
                    return;
                }
                events.delete(event);
                if (events.size > 0) {
                    return;
                }
                subscriptions.delete(channel);
                send({ type: 'unsubscribe', channel });
                if (subscriptions.size === 0) {
                    if (reconnectTimer) {
                        clearTimeout(reconnectTimer);
                        reconnectTimer = null;
                    }
                    retryMs = FIRST_RETRY_MS;
                    socket?.close();
                }
            };
        },
    };
}

export const realtime = {
    private: privateChannel,
};
