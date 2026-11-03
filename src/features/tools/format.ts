import type { EnumOption, Param } from "@/lib/ipc";

type Scalar = boolean | number | string | null;

export function formatDefault(value: Param["default"]): string | null {
  if (value === null) return null;
  const one = (v: Scalar) => (v === null ? "" : String(v));
  return Array.isArray(value) ? value.map(one).join(", ") : one(value);
}

export function optionValue(option: EnumOption): string {
  return typeof option === "string" ? option : option.value;
}

export function optionLabel(option: EnumOption): string {
  return typeof option === "string" ? option : option.label;
}

/** `string`, `string[]` for multiple, `client`, `enum`… */
export function formatType(param: Param): string {
  return param.multiple ? `${param.type}[]` : param.type;
}
