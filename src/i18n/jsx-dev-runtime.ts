import { Fragment, jsx, jsxs } from "./jsx-runtime";

export { Fragment };
export type { JSX } from "react/jsx-runtime";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function jsxDEV(
  type: any,
  props: any,
  key?: any,
  isStaticChildren?: boolean,
): any {
  return isStaticChildren ? jsxs(type, props, key) : jsx(type, props, key);
}
