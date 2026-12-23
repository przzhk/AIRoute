import { useState } from "react";
import { Button } from "../../components/Button";
import { Panel } from "../../components/Panel";
import { ProgressLine } from "../../components/ProgressLine";
import { Row } from "../../components/Row";
import { api } from "../../ipc/api";
import type { State, UpdateCheck } from "../../ipc/types";
import { installUpdate, toastError } from "../../lib/run";
import { fmtWhen } from "../../lib/when";
import { clearProgress, useUpdate } from "../../store/update";

export function Updates({ st }: { st: State }) {
    // программа могла найти версию сама, ещё до открытия этой страницы
    const { found, percent } = useUpdate();
    const [checked, setChecked] = useState<UpdateCheck | null>(null);
    const [checking, setChecking] = useState(false);
    const [installing, setInstalling] = useState(false);
    const version = found?.version ?? (checked?.available ? checked.version : undefined);
    const notes = found?.notes ?? (checked?.available ? checked.notes : undefined);
    const loading = installing || percent !== null;

    const check = async () => {
        setChecking(true);
        try { setChecked(await api.checkUpdate()); }
        catch (e) { toastError(e); }
        setChecking(false);
    };
    const install = () => {
        setInstalling(true);
        installUpdate(() => {
            setInstalling(false);
            clearProgress();
        });
    };
    const when = st.lastUpdateCheck ? fmtWhen(st.lastUpdateCheck, Date.now()) : "ещё не было";

    return (
        <Panel className="updates">
            <Row title={`Установлена версия ${st.version}`} desc={<>Последняя проверка: {when}.{checked && !version && " Новее нет."}</>}>
                <Button busy={checking} disabled={loading} onClick={check}>Проверить</Button>
            </Row>
            {version && (
                <div className="update">
                    <div className="update-head">
                        <h3>Есть версия {version}</h3>
                        {!loading && <Button variant="primary" onClick={install}>Обновить</Button>}
                    </div>
                    {notes && <p className="notes">{notes}</p>}
                    {loading && (
                        <>
                            <p role="status">
                                {percent === null ? "Готовим загрузку…" : percent >= 100 ? "Устанавливаем, AIRoute перезапустится сам." : <>Скачиваем <span className="num-val">{Math.round(percent)} %</span></>}
                            </p>
                            <ProgressLine percent={percent} label="Загрузка обновления" />
                        </>
                    )}
                </div>
            )}
            <p className="source">Новые версии берутся с GitHub и устанавливаются, только если подписаны автором.</p>
        </Panel>
    );
}
