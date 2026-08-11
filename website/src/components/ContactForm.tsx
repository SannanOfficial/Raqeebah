"use client";

import { useState } from "react";

/** Posts to /api/contact. Copy follows the interface-writing rules: the
 *  button says what happens, and the success state says it happened. */

type Errors = Partial<Record<"name" | "email" | "message", string>>;
type Status = "idle" | "sending" | "sent";

export default function ContactForm() {
  const [status, setStatus] = useState<Status>("idle");
  const [errors, setErrors] = useState<Errors>({});
  const [notice, setNotice] = useState("");

  async function onSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = Object.fromEntries(new FormData(form));

    setStatus("sending");
    setErrors({});
    setNotice("");

    try {
      const response = await fetch("/api/contact", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(data),
      });
      const result = await response.json();

      if (!response.ok) {
        setStatus("idle");
        setErrors(result.errors ?? {});
        setNotice(result.error ?? "The message couldn't be sent. Try again.");
        return;
      }

      form.reset();
      setStatus("sent");
    } catch {
      setStatus("idle");
      setNotice("The message couldn't be sent. Check your connection and try again.");
    }
  }

  if (status === "sent") {
    return (
      <div aria-live="polite" className="border-2 border-flood px-5 py-6">
        <p className="rq-tab rq-plate-tab">Message sent</p>
        <p className="rq-note mt-2">It reaches Syed directly. Replies come from the same address.</p>
        <button type="button" onClick={() => setStatus("idle")} className="rq-btn mt-4">
          write another
        </button>
      </div>
    );
  }

  return (
    <form onSubmit={onSubmit} noValidate className="max-w-2xl">
      <div className="grid gap-5 sm:grid-cols-2">
        <Field label="Name" name="name" error={errors.name}>
          <input id="name" name="name" type="text" autoComplete="name" maxLength={100} className="rq-input" />
        </Field>
        <Field label="Email" name="email" error={errors.email}>
          <input id="email" name="email" type="email" autoComplete="email" maxLength={200} className="rq-input" />
        </Field>
      </div>

      <div className="mt-5">
        <Field label="Message" name="message" error={errors.message}>
          <textarea id="message" name="message" rows={5} maxLength={5000} className="rq-input resize-y" />
        </Field>
      </div>

      <div className="mt-6 flex flex-wrap items-center gap-4">
        <button type="submit" disabled={status === "sending"} className="rq-btn">
          {status === "sending" ? "sending…" : "send message"}
        </button>
        {notice && (
          <p aria-live="polite" className="rq-note">
            {notice}
          </p>
        )}
      </div>
    </form>
  );
}

function Field({
  label,
  name,
  error,
  children,
}: {
  label: string;
  name: string;
  error?: string;
  children: React.ReactNode;
}) {
  return (
    <div>
      <label htmlFor={name} className="rq-tab mb-2 block" style={{ color: "var(--rq-muted)" }}>
        {label}
      </label>
      {children}
      {error && <p className="rq-note mt-2">{error}</p>}
    </div>
  );
}
