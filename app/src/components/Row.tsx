import { useId, useState, type ReactNode } from "react";
import { useDisclosure } from "../lib/useDisclosure";
import { I, Ico } from "./Ico";

type Props = {
    title: ReactNode;
    desc?: ReactNode;
    lead?: ReactNode;
    className?: string;
    /** То, чем строка управляет: переключатель, кнопка. Нажатие по нему строку не раскрывает. */
    children?: ReactNode;
    /** Если задано, строка раскрывается по нажатию и показывает это под собой. */
    details?: ReactNode;
    /** Раскрыта ли строка; без него строка помнит это сама. */
    open?: boolean;
    onOpenChange?: (open: boolean) => void;
    defaultOpen?: boolean;
};

/** Строка панели: значок, название с пояснением и то, чем строка управляет. */
export function Row(props: Props) {
    return props.details === undefined ? <Plain {...props} /> : <Disclosure {...props} />;
}

function Text({ title, desc }: Pick<Props, "title" | "desc">) {
    return (
        <>
            <span className="t">{title}</span>
            {desc !== undefined && desc !== false && <span className="d">{desc}</span>}
        </>
    );
}

function Plain({ title, desc, lead, className, children }: Props) {
    return (
        <div className={className === undefined ? "row" : `row ${className}`}>
            {lead}
            <div className="grow"><Text title={title} desc={desc} /></div>
            {children}
        </div>
    );
}

function Disclosure({ title, desc, lead, className, children, details, open: given, onOpenChange, defaultOpen = false }: Props) {
    const [own, setOwn] = useState(defaultOpen);
    const open = given ?? own;
    const id = useId();
    const { ref, mounted } = useDisclosure(open);
    const toggle = () => {
        setOwn(!open);
        onOpenChange?.(!open);
    };
    return (
        <div className={["disc", open ? "open" : "", className].filter(Boolean).join(" ")}>
            <div className="row disc-head">
                {lead}
                {/* вся строка нажимается: кнопка растянута на неё псевдоэлементом, управление лежит выше */}
                <button type="button" className="grow disc-btn" aria-expanded={open} aria-controls={mounted ? id : undefined} onClick={toggle}>
                    <Text title={title} desc={desc} />
                </button>
                {children}
                <Ico d={I.down} className="disc-mark" />
            </div>
            {mounted && <div className="disc-body" id={id} ref={ref}>{details}</div>}
        </div>
    );
}
