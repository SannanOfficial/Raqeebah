import Link from "next/link";

import DocsPage from "@/components/docs/DocsPage";
import {
  Aside,
  Mono,
  P,
  Ref,
  Refs,
  Scroll,
  Section,
} from "@/components/Prose";
import { docMetadata } from "@/lib/docs";

export const metadata = docMetadata("access");

const CAPABILITIES: [string, boolean, boolean, boolean][] = [
  ["View events", true, true, true],
  ["Verify a chain", true, true, true],
  ["Create and delete projects", false, true, true],
  ["Register and revoke services", false, true, true],
  ["Delete a service", false, true, true],
  ["Manage users and memberships", false, true, true],
  ["Promote or demote an admin", false, false, true],
  ["Redact an event", false, false, true],
];

export default function Page() {
  return (
    <DocsPage slug="access">
      <Section id="two" title="Two credentials that never meet">
        <P>
          People sign in and get a session cookie. Services hold an API key and
          can do exactly one thing with it. Neither can be used in place of the
          other, and that separation is the point.
        </P>
        <Refs>
          <Ref name="A session" meta="raqeebah_session cookie">
            Email and password, verified with Argon2. The cookie is{" "}
            <Mono>HttpOnly</Mono> and <Mono>SameSite=Lax</Mono>, and{" "}
            <Mono>Secure</Mono> when the server is told it is behind TLS. Valid
            for 30 days by default. This is what the dashboard uses to read
            events.
          </Ref>
          <Ref name="A service key" meta="rqb_… + HMAC">
            Can send events for its own service, and nothing else. It cannot
            read an event, list a project, or see another service. It is shown
            once, at registration, and stored only as a hash.
          </Ref>
        </Refs>
        <Aside>
          A machine running <Mono>raqeebah run</Mono> holds a service key and
          never a password. If that machine is compromised, what the attacker
          gains is the ability to write events as one service — not to read your
          register.
        </Aside>
      </Section>

      <Section id="setup" title="Setting people up">
        <Refs>
          <Ref name="1" meta="create the project">
            Projects are the unit of access. An admin creates one.
          </Ref>
          <Ref name="2" meta="add users">
            An admin creates the account and picks a role. Passwords are at
            least 12 characters.
          </Ref>
          <Ref name="3" meta="grant membership">
            A viewer sees only the projects they are a member of. Admins and
            superadmins see all projects, so membership does not apply to them.
          </Ref>
          <Ref name="4" meta="register a service">
            One per process you want watched. Registration shows the API key
            once, and beside it the exact <Mono>raqeebah init service</Mono>{" "}
            command to run on the machine that process lives on.
          </Ref>
        </Refs>
      </Section>

      <Section id="roles" title="Who may do what">
        <Scroll>
          <table className="w-full border-collapse text-left">
            <thead>
              <tr className="border-b-[3px] border-ink">
                <th className="rq-tab py-3 pr-6">Capability</th>
                <th className="rq-tab py-3 pr-6">Viewer</th>
                <th className="rq-tab py-3 pr-6">Admin</th>
                <th className="rq-tab py-3">Superadmin</th>
              </tr>
            </thead>
            <tbody>
              {CAPABILITIES.map(([what, viewer, admin, superadmin]) => (
                <tr key={what} className="border-b border-rule">
                  <td className="rq-note py-3 pr-6">{what}</td>
                  <td className="rq-mono py-3 pr-6">{viewer ? "yes" : "—"}</td>
                  <td className="rq-mono py-3 pr-6">{admin ? "yes" : "—"}</td>
                  <td className="rq-mono py-3">{superadmin ? "yes" : "—"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Scroll>
        <P>
          Viewing events is scoped by project membership for a viewer, and
          unscoped for the two administrative roles. Two things are superadmin
          only, and both are irreversible in their own way: changing who else is
          an admin, and{" "}
          <Link href="/docs/integrity" className="rq-link underline">
            redacting an event
          </Link>
          .
        </P>
      </Section>

      <Section id="revoking" title="Taking access away">
        <Refs>
          <Ref name="Revoke a service" meta="POST /services/{id}/revoke">
            Its key stops being accepted immediately. Its events stay, and its
            chain still verifies — revocation is about the future, not the
            record.
          </Ref>
          <Ref name="Delete a session" meta="DELETE /users/{id}/sessions">
            Signs that user out everywhere at once. The live event stream
            re-checks authorisation every 30 seconds, so a revoked session stops
            receiving rather than streaming on until it happens to disconnect.
          </Ref>
          <Ref name="Delete a user">
            Their audit entries survive. The audit log deliberately holds no
            foreign key to the users table, precisely so that deleting an
            account cannot quietly erase the record of what it did.
          </Ref>
          <Ref name="--reset-superadmin <email>" meta="on the server">
            The way back in when the last superadmin password is lost. Prompts
            for a new one and exits without binding a port.
          </Ref>
        </Refs>
      </Section>

      <Section id="login" title="Why signing in is rate limited">
        <P>
          Password verification is deliberately expensive — that is what makes a
          stolen password database hard to use. Which means an unmetered login
          endpoint is a way to make the server burn its own CPU on request.
        </P>
        <Refs>
          <Ref name="LOGIN_ATTEMPTS_PER_MINUTE" meta="10, per account">
            The ordinary brute-force bound.
          </Ref>
          <Ref name="LOGIN_GLOBAL_ATTEMPTS_PER_SECOND" meta="20, across all accounts">
            Catches someone cycling through addresses, which a per-account limit
            never sees.
          </Ref>
          <Ref name="LOGIN_MAX_CONCURRENT" meta="4">
            Verifications at once. Capped at half the connection pool, because
            verification holds a pool connection while it hashes.
          </Ref>
        </Refs>
        <P>
          Past any of them the answer is <Mono>429</Mono> with a{" "}
          <Mono>Retry-After</Mono>, decided before the password is checked and
          before anything is written to the audit log — so a flood cannot fill
          the record with its own noise. Login bodies are capped at 4 KiB.
        </P>
      </Section>
    </DocsPage>
  );
}
