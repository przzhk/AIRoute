import type { LinkEvent } from "../../ipc/types";

const time = new Intl.DateTimeFormat("ru-RU", { hour: "2-digit", minute: "2-digit" });
const day = new Intl.DateTimeFormat("ru-RU", { day: "numeric", month: "short" });

/** Время события; у вчерашних и более ранних вместо него дата. */
const when = (ts: number) => (new Date(ts).toDateString() === new Date().toDateString() ? time.format(ts) : day.format(ts));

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
