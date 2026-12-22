import type { ReactNode } from "react";

/** Строка панели: значок, название с пояснением и то, чем строка управляет. */
export function Row({ title, desc, lead, className, children }: { title: ReactNode; desc?: ReactNode; lead?: ReactNode; className?: string; children?: ReactNode }) {
    return (
        <div className={className === undefined ? "row" : `row ${className}`}>
            {lead}
            <div className="grow">
                <div className="t">{title}</div>
                {desc !== undefined && desc !== false && <div className="d">{desc}</div>}
            </div>
            {children}
        </div>
    );
}
