/// <reference types="vite/client" />
// собирает flags-plugin.ts
declare module "virtual:flags" {
    const flags: Record<string, string>;
    export default flags;
}
