import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import type { State } from "../ipc/types";
import { useAppIcons, useInstalled } from "../store/native";
import { AppsStep } from "./AppsStep";
import { PowerStep } from "./PowerStep";
import { ProxyStep } from "./ProxyStep";

const STEPS = ["Прокси", "Программы", "Включение"];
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

/** Три станции на одной линии: пройденные нажимаются, чтобы вернуться. */
function Path({ step, finished, go }: { step: number; finished: boolean; go: (n: number) => void }) {
    return (
        <nav className="path" aria-label="Шаги настройки">
            <span className="path-line" aria-hidden="true"><i style={{ transform: `scaleX(${step / (STEPS.length - 1)})` }} /></span>
            <ol>
                {STEPS.map((name, i) => (
                    <li key={name} className={`${i < step || finished ? "past" : ""} ${i === step ? "now" : ""}`} aria-current={i === step ? "step" : undefined}>
                        <button type="button" disabled={i >= step} onClick={() => go(i)}><span className="node" />{name}</button>
                    </li>
                ))}
            </ol>
        </nav>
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
    // Фокус на заголовок нового шага, на последнем на выключатель; при открытии мастера не трогаем.
    const mounted = useRef(false);
    useEffect(() => {
        if (!mounted.current) { mounted.current = true; return; }
        let frame = 0, left = 30;
        // выключатель появляется на кадр-другой позже: сначала измеряется поле
        const aim = () => {
            const target = box.current?.querySelector<HTMLElement>(`[data-step="${step}"] h1[tabindex], [data-step="${step}"] .setup-field [role=switch]`);
            if (target) target.focus({ preventScroll: true });
            else if (left--) frame = requestAnimationFrame(aim);
        };
        aim();
        return () => cancelAnimationFrame(frame);
    }, [step]);
    const shift = still ? 0 : 24;
    const slide = {
        from: (d: number) => ({ opacity: 0, x: d * shift }),
        here: { opacity: 1, x: 0, transition: { duration: 0.22, ease: EASE } },
        gone: (d: number) => ({ opacity: 0, x: d * -shift, transition: { duration: 0.14, ease: EASE } }),
    };
    const p = { st, next, back };
    const last = step === STEPS.length - 1;

    return (
        <div className="setup">
            <header className="setup-head">
                <Path step={step} finished={last && st.on && st.link.phase === "online"} go={go} />
                {!last && <button type="button" className="link quiet" onClick={onClose}>{st.setupDone ? "Закрыть настройку" : "Пропустить настройку"}</button>}
            </header>
            <div className="setup-stage" ref={box}>
                <AnimatePresence mode="popLayout" initial={false} custom={dir}>
                    <motion.div key={step} data-step={step} className="setup-slide" custom={dir} variants={slide} initial="from" animate="here" exit="gone">
                        {step === 0 ? <ProxyStep {...p} />
                            : step === 1 ? <AppsStep {...p} />
                            : <PowerStep st={st} back={back} fix={() => go(0)} choose={() => go(1)} done={onClose} />}
                    </motion.div>
                </AnimatePresence>
            </div>
        </div>
    );
}
