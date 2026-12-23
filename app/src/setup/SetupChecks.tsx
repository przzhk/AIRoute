import { CheckList } from "../components/CheckList";
import { I, Ico } from "../components/Ico";
import type { CheckItem } from "../ipc/types";
import { countryName } from "../lib/format";

/** Итог проверки на последнем шаге: раскрыт сам, только если есть замечания. */
export function SetupChecks({ checks }: { checks: CheckItem[] }) {
    const failed = checks.some((c) => c.status === "fail");
    const problem = failed || checks.some((c) => c.status !== "ok");
    const country = checks.find((c) => c.id === "country" && c.status === "ok")?.text.slice(0, 2);
    const title = failed ? "Проверка нашла проблему"
        : problem ? "Работает, но есть замечания"
        : `Проверка пройдена${country ? `, страна: ${countryName(country)}` : ""}`;
    return (
        <details className="panel setup-checks" open={checks.some((c) => c.status !== "ok")}>
            <summary><Ico d={problem ? I.alert : I.check} className={failed ? "bad" : problem ? "warn" : "good"} />{title}<span className="more">Подробнее</span></summary>
            <CheckList items={checks} />
        </details>
    );
}
