/** Settings › Connectors. */
export const connectorsPath = "/settings/connectors";

/** One service's page in Settings › Connectors. */
export const connectorPath = (service: string) =>
  `${connectorsPath}/${encodeURIComponent(service)}`;
