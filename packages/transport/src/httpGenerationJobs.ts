import { jsonHeaders, type TokenProvider } from "./httpAuth";

export type GenerationJobStatus = "queued" | "running" | "succeeded" | "failed" | "canceled";

export interface HostedGenerationJob {
  jobId: string;
  subject: string;
  mapId: string | null;
  parentMapId: string | null;
  parentRevision: string | null;
  kind: string;
  status: GenerationJobStatus;
  stageThrough: number;
  targetThrough: number;
  publishedMapId: string | null;
  publishedRevision: string | null;
  executionArn: string | null;
  request: Record<string, unknown>;
  error: string | null;
  attempt: number;
}

export interface HostedGenerationJobsClient {
  create(request: Record<string, unknown>, signal?: AbortSignal): Promise<HostedGenerationJob>;
  list(signal?: AbortSignal): Promise<HostedGenerationJob[]>;
  get(jobId: string, signal?: AbortSignal): Promise<HostedGenerationJob>;
  cancel(jobId: string, signal?: AbortSignal): Promise<HostedGenerationJob>;
}

async function readErrorMessage(response: Response, fallback: string): Promise<string> {
  try {
    const body = (await response.json()) as { message?: string };
    return body.message ?? fallback;
  } catch {
    return fallback;
  }
}

export function httpGenerationJobs(
  baseUrl: string,
  getAccessToken?: TokenProvider
): HostedGenerationJobsClient {
  const root = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`;
  const urlFor = (path: string) => new URL(path, root);
  return {
    async create(request, signal) {
      const response = await fetch(urlFor("api/jobs"), {
        method: "POST",
        signal,
        headers: await jsonHeaders(getAccessToken, true),
        body: JSON.stringify(request),
      });
      if (!response.ok) {
        throw new Error(
          await readErrorMessage(response, `Start generation job failed (${response.status}).`)
        );
      }
      return (await response.json()) as HostedGenerationJob;
    },
    async list(signal) {
      const response = await fetch(urlFor("api/jobs"), {
        method: "GET",
        signal,
        headers: await jsonHeaders(getAccessToken),
      });
      if (!response.ok) {
        throw new Error(
          await readErrorMessage(response, `List generation jobs failed (${response.status}).`)
        );
      }
      const payload = (await response.json()) as { jobs: HostedGenerationJob[] };
      return payload.jobs;
    },
    async get(jobId, signal) {
      const response = await fetch(urlFor(`api/jobs/${encodeURIComponent(jobId)}`), {
        method: "GET",
        signal,
        headers: await jsonHeaders(getAccessToken),
      });
      if (!response.ok) {
        throw new Error(
          await readErrorMessage(response, `Read generation job failed (${response.status}).`)
        );
      }
      return (await response.json()) as HostedGenerationJob;
    },
    async cancel(jobId, signal) {
      const response = await fetch(urlFor(`api/jobs/${encodeURIComponent(jobId)}/cancel`), {
        method: "POST",
        signal,
        headers: await jsonHeaders(getAccessToken),
      });
      if (!response.ok) {
        throw new Error(
          await readErrorMessage(response, `Cancel generation job failed (${response.status}).`)
        );
      }
      return (await response.json()) as HostedGenerationJob;
    },
  };
}
