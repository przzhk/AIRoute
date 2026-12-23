// Те же кривые и сроки, что в styles/tokens.css, для движения, которое запускается из кода (WAAPI).
export const EASE_OUT = "cubic-bezier(.23,1,.32,1)";
export const EASE_IN_OUT = "cubic-bezier(.77,0,.175,1)";

/** Миллисекунды. Открытие медленнее закрытия: открытие человек разглядывает, закрытие уже решил. */
export const DUR = { quick: 160, open: 220, close: 160, page: 180, danger: 200, drain: 350, flood: 550 } as const;

/** Какая доля раскрыта сейчас, если нажали посреди движения: оттуда оно и развернётся. progress — доля прошедшего пути. */
export const revealed = (opening: boolean, from: number, progress: number) => (opening ? from + (1 - from) * progress : from * (1 - progress));

/** Просьба Windows убрать движение: остаются только смена цвета и проявление. */
export const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
