import { useCallback, useEffect, useMemo, useRef } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { httpGenerationJobs, type HostedGenerationJob, type TokenProvider } from "@atlas/transport";
import type { GeologyStart, MapRef } from "@atlas/map";

export interface HostedJobsController {
  jobs: HostedGenerationJob[];
  submit(start: GeologyStart, name: string): Promise<HostedGenerationJob>;
  cancel(jobId: string): Promise<void>;
}

function buildJobPayload(start: GeologyStart, name: string): Record<string, unknown> {
  const payload: Record<string, unknown> = { ...start, name };
  delete payload.action;
  delete payload.publishAs;
  delete payload.allStages;
  if (start.allStages === false) payload.targetThrough = 0;
  return payload;
}

function detectNewRevision(
  jobs: HostedGenerationJob[],
  seen: Map<string, string>,
  openedRef: MapRef | null
): MapRef | null {
  for (const job of jobs) {
    if (!job.publishedMapId || !job.publishedRevision) continue;
    const prev = seen.get(job.jobId);
    seen.set(job.jobId, job.publishedRevision);
    if (
      prev &&
      prev !== job.publishedRevision &&
      openedRef?.mapId === job.publishedMapId &&
      openedRef.revision !== job.publishedRevision
    ) {
      return { mapId: job.publishedMapId, revision: job.publishedRevision };
    }
  }
  return null;
}

export function useHostedJobs(
  apiBaseUrl: string | null,
  getAccessToken: TokenProvider | undefined,
  openedRef: MapRef | null,
  onNewRevision: (reference: MapRef) => void,
  onError: (error: unknown) => void
): HostedJobsController | null {
  const cache = useQueryClient();
  const client = useMemo(
    () => (apiBaseUrl ? httpGenerationJobs(apiBaseUrl, getAccessToken) : null),
    [apiBaseUrl, getAccessToken]
  );
  const seenRevisions = useRef<Map<string, string>>(new Map());

  const query = useQuery({
    queryKey: ["hosted-jobs", apiBaseUrl],
    enabled: client !== null,
    queryFn: ({ signal }) => client!.list(signal),
    refetchInterval: (q) => {
      const list = q.state.data ?? [];
      return list.some((j) => j.status === "queued" || j.status === "running") ? 3000 : false;
    },
  });

  useEffect(() => {
    if (query.error) onError(query.error);
  }, [query.error, onError]);

  useEffect(() => {
    if (!query.data) return;
    const updated = detectNewRevision(query.data, seenRevisions.current, openedRef);
    if (updated) onNewRevision(updated);
  }, [query.data, openedRef, onNewRevision]);

  const submit = useCallback(
    async (start: GeologyStart, name: string) => {
      if (!client) throw new Error("Hosted generation jobs are not enabled.");
      const job = await client.create(buildJobPayload(start, name));
      cache.setQueryData<HostedGenerationJob[]>(["hosted-jobs", apiBaseUrl], (prev = []) => [
        job,
        ...prev.filter((item) => item.jobId !== job.jobId),
      ]);
      return job;
    },
    [apiBaseUrl, cache, client]
  );

  const cancel = useCallback(
    async (jobId: string) => {
      if (!client) return;
      const updated = await client.cancel(jobId);
      cache.setQueryData<HostedGenerationJob[]>(["hosted-jobs", apiBaseUrl], (prev = []) =>
        prev.map((j) => (j.jobId === jobId ? updated : j))
      );
    },
    [apiBaseUrl, cache, client]
  );

  if (!client) return null;
  return { jobs: query.data ?? [], submit, cancel };
}
