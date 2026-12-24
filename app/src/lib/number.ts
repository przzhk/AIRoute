/** Целое число из поля ввода. null, если это не число; inRange — не пришлось ли подгонять к границам. */
export function parseBounded(text: string, min: number, max: number): { value: number; inRange: boolean } | null {
    const t = text.trim();
    if (!/^\d+$/.test(t)) return null;
    const n = Number(t);
    return { value: Math.min(max, Math.max(min, n)), inRange: n >= min && n <= max };
}
