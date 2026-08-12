import type { Metadata } from "next";

import { Badge } from "@/components/ui/badge";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Copyable } from "@/components/data/copyable";
import { EmptyState } from "@/components/data/empty-state";
import { Timestamp } from "@/components/data/timestamp";
import { RegisterServiceDialog } from "./register-service";
import { RevokeServiceDialog } from "./revoke-service";
import { getProject, listServices } from "@/lib/api/resources";
import { currentUser, can } from "@/lib/session";
import { shortId } from "@/lib/format";

export const metadata: Metadata = { title: "Services" };

export default async function ServicesPage({
  params,
}: PageProps<"/p/[projectId]/services">) {
  const { projectId } = await params;

  const [project, services, user] = await Promise.all([
    getProject(projectId),
    listServices(projectId),
    currentUser(),
  ]);

  const manage = can.manageApiKeys(user.role);

  return (
    <main className="mx-auto w-full max-w-5xl flex-1 px-4 py-6">
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-rule pb-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Services</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Each holds its own API key and its own hash chain.
          </p>
        </div>
        {manage ? <RegisterServiceDialog projectName={project.name} /> : null}
      </div>

      {services.length === 0 ? (
        <EmptyState
          className="mt-6"
          title="No services yet"
          description={
            manage
              ? "Register one to get an API key and start sending events."
              : "Nothing has been registered in this project."
          }
        />
      ) : (
        <div className="mt-6 overflow-x-auto border border-rule">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Process</TableHead>
                <TableHead className="w-56">Service id</TableHead>
                <TableHead className="w-28">State</TableHead>
                <TableHead className="w-44">Registered</TableHead>
                {manage ? <TableHead className="w-28" /> : null}
              </TableRow>
            </TableHeader>
            <TableBody>
              {services.map((service) => (
                <TableRow key={service.id} className="hover:bg-surface">
                  <TableCell className="text-sm">
                    {service.process_name}
                  </TableCell>

                  <TableCell>
                    <Copyable
                      value={service.id}
                      display={shortId(service.id, 18)}
                      label="service id"
                      className="text-xs text-muted-foreground"
                    />
                  </TableCell>

                  <TableCell>
                    {service.revoked ? (
                      <Badge variant="danger">revoked</Badge>
                    ) : (
                      <Badge variant="success">active</Badge>
                    )}
                  </TableCell>

                  <TableCell className="text-xs text-muted-foreground">
                    <Timestamp value={service.created_at} />
                  </TableCell>

                  {manage ? (
                    <TableCell>
                      {service.revoked ? null : (
                        <RevokeServiceDialog
                          serviceId={service.id}
                          processName={service.process_name}
                        />
                      )}
                    </TableCell>
                  ) : null}
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      )}

      <p className="mt-4 max-w-2xl text-xs text-muted-foreground">
        Revoking ends a service&rsquo;s credential immediately. Its events and
        its chain are untouched and still verify — a revoked service&rsquo;s
        history remains evidence.
      </p>
    </main>
  );
}
