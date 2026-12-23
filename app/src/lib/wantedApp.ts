// Станция на схеме ведёт в «Программы»: главная запоминает, какую программу открыть, раздел забирает при появлении.
let wanted: string | null = null;

/** id программы (claude, chatgpt, antigravity, cursor) или rest для остальных адресов. */
export const wantApp = (id: string) => { wanted = id; };

export const takeWantedApp = () => {
    const id = wanted;
    wanted = null;
    return id;
};
