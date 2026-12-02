import { useEffect, useState } from "react";
import { errorMessage, PAGE_SIZE } from "../api";

export function useRequest<T>(load: (signal: AbortSignal) => Promise<T>) {
  const [attempt, retry] = useState(0);
  const [result, setResult] = useState<{
    load: typeof load;
    attempt: number;
    data?: T;
    error?: string;
  }>();
  useEffect(() => {
    const controller = new AbortController();
    load(controller.signal).then(
      (data) => {
        if (!controller.signal.aborted) setResult({ load, attempt, data });
      },
      (err) => {
        if (!controller.signal.aborted)
          setResult({ load, attempt, error: errorMessage(err) });
      },
    );
    return () => controller.abort();
  }, [load, attempt]);
  const current =
    result?.load === load && result.attempt === attempt ? result : undefined;
  return {
    data: current?.data,
    error: current?.error,
    retry: () => retry((previous) => previous + 1),
  };
}

export function RequestStatus({
  error,
  retry,
}: {
  error?: string;
  retry: () => void;
}) {
  return error ? (
    <div role="alert" className="notice error">
      {error}{" "}
      <button type="button" onClick={retry}>
        Retry
      </button>
    </div>
  ) : (
    <p role="status">Loading…</p>
  );
}

export function Pager({
  page,
  count,
  onPage,
  label,
}: {
  page: number;
  count: number;
  onPage: (page: number) => void;
  label: string;
}) {
  if (count <= PAGE_SIZE) return null;
  return (
    <nav className="pager" aria-label={label}>
      <button
        type="button"
        disabled={page === 0}
        onClick={() => onPage(page - 1)}
      >
        Previous
      </button>
      <span>
        {page * PAGE_SIZE + 1}–{Math.min((page + 1) * PAGE_SIZE, count)} of{" "}
        {count}
      </span>
      <button
        type="button"
        disabled={(page + 1) * PAGE_SIZE >= count}
        onClick={() => onPage(page + 1)}
      >
        Next
      </button>
    </nav>
  );
}
