import type { MapRef } from "@atlas/map";
import type { HostedGenerationJob } from "@atlas/transport";

interface Props {
  jobs: HostedGenerationJob[];
  onOpen(reference: MapRef): void;
  onCancel(jobId: string): void;
}

function jobLabel(job: HostedGenerationJob): string {
  const name = typeof job.request.name === "string" ? job.request.name : job.kind;
  if (job.status === "queued") return `${name} — queued`;
  if (job.status === "running") {
    const progress =
      job.targetThrough > 0 ? `stage ${job.stageThrough}/${job.targetThrough}` : "starting";
    return `${name} — generating (${progress})`;
  }
  if (job.status === "succeeded") return `${name} — ready`;
  if (job.status === "canceled") return `${name} — canceled`;
  return `${name} — failed${job.error ? `: ${job.error}` : ""}`;
}

export function HostedJobsBanner({ jobs, onOpen, onCancel }: Props) {
  const visible = jobs.slice(0, 4);
  if (!visible.length) return null;
  return (
    <aside className="hosted-jobs-banner" aria-label="Generation jobs">
      {visible.map((job) => (
        <div key={job.jobId} className={`hosted-job-row hosted-job-${job.status}`}>
          <span>{jobLabel(job)}</span>
          <span className="hosted-job-actions">
            {job.publishedMapId && job.publishedRevision && (
              <button
                type="button"
                onClick={() =>
                  onOpen({ mapId: job.publishedMapId!, revision: job.publishedRevision! })
                }
              >
                Open map
              </button>
            )}
            {(job.status === "queued" || job.status === "running") && (
              <button type="button" onClick={() => onCancel(job.jobId)}>
                Cancel
              </button>
            )}
          </span>
        </div>
      ))}
    </aside>
  );
}
