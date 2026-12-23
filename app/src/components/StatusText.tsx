import type { ReactNode } from "react";

const TONE = { good: "st-on", warn: "st-direct", danger: "st-fail", idle: "st-idle" } as const;
export type Tone = keyof typeof TONE;

/** Состояние словом и цветом вместе: цвет никогда не говорит один. */
export const StatusText = ({ tone, children }: { tone: Tone; children: ReactNode }) => <span className={`st ${TONE[tone]}`}>{children}</span>;
