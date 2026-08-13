import type { Metadata } from "next";

import { EmptyState } from "@/components/data/empty-state";
import { ErrorPanel } from "@/components/data/error-panel";
import {
  findSimilar,
  getCapabilities,
  listServices,
  tryGetEvent,
} from "@/lib/api/resources";
import { one } from "@/lib/query/filters";
import { currentUser, can } from "@/lib/session";
import { SimilarSearch } from "./similar-search";
import { SimilarResults } from "./similar-results";
import { SimilarityNote } from "./similarity-note";

export const metadata: Metadata = { title: "Similarity search" };

export default async function SimilarPage({
  params,
  searchParams,
}: PageProps<"/p/[projectId]/similar">) {
  const { projectId } = await params;
  const query = await searchParams;

  const like = one(query.like);
  const text = one(query.text);

  const [capabilities, services, user] = await Promise.all([
    getCapabilities(),
    listServices(projectId),
    currentUser(),
  ]);

  // The route is reachable by a pasted link even when the tab is hidden, so it
  // has to answer for itself rather than assume the nav did the gating.
  if (!capabilities.ok || !capabilities.data.vector) {
    return (
      <main className="mx-auto max-w-5xl px-4 py-8">
        <h1 className="text-lg font-semibold tracking-tight">
          Similarity search
        </h1>
        <div className="mt-6">
          <ErrorPanel
            code="feature_unavailable"
            message="Similarity search is not enabled on this server."
          />
        </div>
      </main>
    );
  }

  // A seed event is shown above the results, so the reader can see what the
  // matches are being compared against rather than trusting an opaque id.
  const seed = like ? await tryGetEvent(projectId, like) : null;

  const results =
    like || text
      ? await findSimilar({
          project_id: projectId,
          like_event_id: like,
          text: text,
          limit: 25,
        })
      : null;

  return (
    <main className="mx-auto max-w-5xl px-4 py-8">
      <div className="flex items-center gap-2">
        <h1 className="text-lg font-semibold tracking-tight">
          Similarity search
        </h1>
        <SimilarityNote />
      </div>

      <div className="mt-6">
        <SimilarSearch
          projectId={projectId}
          text={text ?? ""}
          seedId={like ?? null}
        />
      </div>

      {results && !results.ok ? (
        <div className="mt-6">
          <ErrorPanel code={results.code} message={results.message} />
        </div>
      ) : null}

      {results?.ok ? (
        <SimilarResults
          projectId={projectId}
          response={results.data}
          services={services}
          seed={seed?.ok ? seed.data : null}
          canTombstone={can.tombstoneEvent(user.role)}
        />
      ) : null}

      {!results ? (
        <div className="mt-6">
          <EmptyState
            title="Nothing to compare against yet"
            description="Search for a phrase, or open an event and choose Find similar."
          />
        </div>
      ) : null}
    </main>
  );
}
