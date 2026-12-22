import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import type { State } from "../ipc/types";
import { useAppIcons, useInstalled } from "../store/native";
import { AppsStep } from "./AppsStep";
import { PowerStep } from "./PowerStep";
import { PrefsStep } from "./PrefsStep";
import { ProxyStep } from "./ProxyStep";

const STEPS = ["Прокси", "Программы", "Настройки", "Включение"];
const EASE = [0.23, 1, 0.32, 1] as const;

/** Номер шага и направление перехода: 1 вперёд, -1 назад. */
function useSteps() {
    const [[step, dir], setStep] = useState<[number, number]>([0, 1]);
    const go = (n: number) => setStep(([s]) => [n, n > s ? 1 : -1]);
    // «Продолжить» ждёт ответа программы. Если за это время нажали «Назад», вперёд уже не идём.
    const next = () => setStep((current) => (current[0] === step ? [step + 1, 1] : current));
    const back = () => go(step - 1);
    return { step, dir, go, next, back };
}

/** Путь слева: пройденные шаги нажимаются, чтобы вернуться. */
function Path({ step, finished, go }: { step: number; finished: boolean; go: (n: number) => void }) {
    return (
        <ol>
            <span className="track" aria-hidden="true"><i style={{ transform: `scaleY(${step / (STEPS.length - 1)})` }} /></span>
            {STEPS.map((name, i) => (
                <li key={name} className={`${i < step || finished ? "past" : ""} ${i === step ? "now" : ""}`} aria-current={i === step ? "step" : undefined}>
                    <button type="button" disabled={i >= step} onClick={() => go(i)}><span className="node" />{name}</button>
                </li>
            ))}
        </ol>
    );
}

/** Мастер первой настройки. Открывается сам, пока нет прокси, и снова из настроек. */
export default function Setup({ st, onClose }: { st: State; onClose: () => void }) {
    const { step, dir, go, next, back } = useSteps();
    const box = useRef<HTMLDivElement>(null);
    const still = useReducedMotion();
    // Загружаем заранее, чтобы галочки на втором шаге не менялись на глазах.
    useAppIcons();
    useInstalled();
    // Фокус на заголовок нового шага, но не при открытии мастера.
    const mounted = useRef(false);
    useEffect(() => {
        if (!mounted.current) { mounted.current = true; return; }
        box.current?.querySelector<HTMLElement>(`[data-step="${step}"] h1`)?.focus({ preventScroll: true });
    }, [step]);
    const shift = still ? 0 : 28;
    const slide = {
        from: (d: number) => ({ opacity: 0, x: d * shift }),
        here: { opacity: 1, x: 0, transition: { duration: 0.3, ease: EASE } },
        gone: (d: number) => ({ opacity: 0, x: d * -shift, transition: { duration: 0.16, ease: EASE } }),
    };
    const p = { st, next, back };

    return (
        <div className="setup">
            <aside>
                <Path step={step} finished={step === STEPS.length - 1 && st.on} go={go} />
                {step < STEPS.length - 1 && (
                    <button type="button" className="link quiet" onClick={onClose}>{st.setupDone ? "Закрыть настройку" : "Пропустить настройку"}</button>
                )}
            </aside>
            <div className="setup-stage" ref={box}>
                <AnimatePresence mode="popLayout" initial={false} custom={dir}>
                    <motion.div key={step} data-step={step} className="setup-slide" custom={dir} variants={slide} initial="from" animate="here" exit="gone">
                        {step === 0 ? <ProxyStep {...p} />
                            : step === 1 ? <AppsStep {...p} />
                            : step === 2 ? <PrefsStep {...p} />
                            : <PowerStep st={st} back={back} fix={() => go(0)} done={onClose} />}
                    </motion.div>
                </AnimatePresence>
            </div>
        </div>
    );
}
