declare const declared: number;
export declare const exportedDeclared: string;
namespace NS {
  export const inNamespace = 1;
}
declare global {
  const inGlobal: number;
}
if (cond) {
  const inIf = 1;
}
const top = 1;
export default top;
export { top as alias };
