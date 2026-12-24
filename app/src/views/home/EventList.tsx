import type { LinkEvent } from "../../ipc/types";

const time = new Intl.DateTimeFormat("ru-RU", { hour: "2-digit", minute: "2-digit" });
const day = new Intl.DateTimeFormat("ru-RU", { day: "numeric", month: "short" });

/** Время события; у тех, что старше суток, вместо него дата. */
const when = (ts: number) => (Date.now() - ts < 24 * 3600_000 ? time.format(ts) : day.format(ts));

export const EventList = ({ events }: { events: LinkEvent[] }) => (
    <ul className="events">
        {events.map((e) => (
            <li key={`${e.ts} ${e.kind} ${e.text}`} data-kind={e.kind}>
                <time dateTime={new Date(e.ts).toISOString()}>{when(e.ts)}</time>
                <span title={e.text}>{e.text}</span>
            </li>
        ))}
    </ul>
);
