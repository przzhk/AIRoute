// Схема для последнего шага настройки: то же поле без слов о состоянии (они у самого шага) и без переходов.
import type { State } from "../../ipc/types";
import { Field } from "./Field";

export function SetupScheme({ st, onToggle }: { st: State; onToggle: () => void }) {
    return <Field st={st} onToggle={onToggle} quiet className="compact" />;
}
