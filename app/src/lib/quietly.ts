/** Фоновый запрос: не получилось — не беда и человеку об этом не говорим. */
export function quietly<T>(request: Promise<T>, then?: (value: T) => void) {
    request.then(then, () => {});
}
