// Главный выключатель один для главной и мини-окна. Включение сразу; выключение при открытых программах
// сначала говорит, что они пойдут напрямую.
import { useState } from "react";
import { api } from "../../ipc/api";
import type { State } from "../../ipc/types";
import { listText } from "../../lib/format";
import { ROUTE, isRouted } from "../../lib/routing";
import { run, toastError } from "../../lib/run";
import { Button } from "../Button";
import { Sheet } from "../Sheet";
import { exposed } from "./stations";

export function usePower(st: State) {
    const [asking, setAsking] = useState(false);
    const [closing, setClosing] = useState(false);
    const flip = () => run(api.set("togglePower", null));
    const names = exposed(st);
    const toggle = () => { if (st.guard.protect && names.length) setAsking(true); else flip(); };

    const plain = () => { setAsking(false); flip(); };
    const closeAndFlip = async () => {
        setClosing(true);
        try {
            await api.closeApps(st.apps.filter((a) => a.running && isRouted(st, ROUTE[a.id])).map((a) => a.id));
            setAsking(false);
            await flip();
        } catch (e) {
            // не закрылись: выключать нельзя, иначе они выйдут в сеть напрямую
            toastError(e);
        }
        setClosing(false);
    };

    const sheet = (
        <Sheet open={asking} onClose={() => setAsking(false)} title="Выключить AIRoute?">
            <p>{names.length
                ? `${listText(names)} ${names.length > 1 ? "сейчас открыты и дальше пойдут" : "сейчас открыт и дальше пойдёт"} в сеть напрямую, с вашим обычным адресом.`
                : "Программы дальше пойдут в сеть напрямую, с вашим обычным адресом."}</p>
            <div className="btns end wrap">
                <Button variant="ghost" onClick={() => setAsking(false)}>Отмена</Button>
                <Button onClick={plain}>Выключить</Button>
                <Button variant="primary" busy={closing} onClick={closeAndFlip}>Закрыть программы и выключить</Button>
            </div>
        </Sheet>
    );
    return { toggle, sheet };
}
