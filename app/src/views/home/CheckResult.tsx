import { I, Ico } from "../../components/Ico";
import type { CheckItem } from "../../ipc/types";
import { useClock } from "../../store/clock";

/** Итог проверки под шапкой связи: что вышло и как давно. */
export function CheckResult({ checks, checkedAt, onOpen }: { checks: CheckItem[]; checkedAt: number | null; onOpen: () => void }) {
    const ago = useClock(() => (checkedAt ? Math.round((Date.now() - checkedAt) / 60000) : null));
    const failed = checks.filter((c) => c.status === "fail").length;
    return (
        <button className={`check-res ${failed ? "bad" : "good"}`} onClick={onOpen}>
            <Ico d={failed ? I.alert : I.check} />
            {failed ? `Есть проблемы: ${failed}` : "Всё работает"}
            {ago != null && `, ${ago ? `${ago} мин назад` : "только что"}`}
            <span className="more">Подробнее</span>
        </button>
    );
}
