export * from "../types";

export { isMockMode, isTauri, normalizeImportDriver } from "../platform";
export { getImportDriverCapability } from "./core";

import { queryApi } from "./query";
import { metadataApi } from "./metadata";
import { redisApi } from "./redis";
import { elasticsearchApi } from "./elasticsearch";
import { mongodbApi } from "./mongodb";
import { aiApi } from "./ai";
import { connectionsApi } from "./connections";
import { jdbcApi } from "./jdbc";
import { systemApi } from "./system";

export const api = {
  ...queryApi,
  ...metadataApi,
  ...redisApi,
  ...elasticsearchApi,
  ...mongodbApi,
  ...aiApi,
  ...connectionsApi,
  ...systemApi,
  ...jdbcApi,
};
