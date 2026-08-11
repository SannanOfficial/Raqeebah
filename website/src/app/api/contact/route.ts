import { NextResponse } from "next/server";

/**
 * Contact submissions. Sends through Resend's HTTP API directly — it is a single
 * endpoint, so the SDK would only add a dependency.
 *
 * Required environment:
 *   RESEND_API_KEY    — https://resend.com/api-keys
 *   CONTACT_TO_EMAIL  — where submissions land
 *   CONTACT_FROM_EMAIL — a verified sender on your Resend domain (optional;
 *                        defaults to onboarding@resend.dev for local testing)
 */

const LIMITS = { name: 100, email: 200, message: 5000 } as const;

type Field = keyof typeof LIMITS;

function readField(body: Record<string, unknown>, field: Field): string {
  const value = body[field];
  return typeof value === "string" ? value.trim() : "";
}

function validate(body: Record<string, unknown>) {
  const name = readField(body, "name");
  const email = readField(body, "email");
  const message = readField(body, "message");
  const errors: Partial<Record<Field, string>> = {};

  if (!name) errors.name = "Enter your name.";
  else if (name.length > LIMITS.name) errors.name = `Keep this under ${LIMITS.name} characters.`;

  if (!email) errors.email = "Enter an email address.";
  else if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email) || email.length > LIMITS.email)
    errors.email = "Enter a valid email address.";

  if (!message) errors.message = "Enter a message.";
  else if (message.length > LIMITS.message)
    errors.message = `Keep this under ${LIMITS.message} characters.`;

  return { name, email, message, errors };
}

export async function POST(request: Request) {
  let body: Record<string, unknown>;
  try {
    body = (await request.json()) as Record<string, unknown>;
  } catch {
    return NextResponse.json({ error: "Send a JSON body." }, { status: 400 });
  }

  const { name, email, message, errors } = validate(body);
  if (Object.keys(errors).length > 0) {
    return NextResponse.json({ error: "Check the fields below.", errors }, { status: 400 });
  }

  const apiKey = process.env.RESEND_API_KEY;
  const to = process.env.CONTACT_TO_EMAIL;
  if (!apiKey || !to) {
    // Fail closed rather than silently dropping a message on the floor.
    console.error("Contact form is not configured: set RESEND_API_KEY and CONTACT_TO_EMAIL.");
    return NextResponse.json(
      { error: "The contact form isn't set up yet. Email the address below instead." },
      { status: 503 },
    );
  }

  const response = await fetch("https://api.resend.com/emails", {
    method: "POST",
    headers: {
      Authorization: `Bearer ${apiKey}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      from: process.env.CONTACT_FROM_EMAIL ?? "Raqeebah <onboarding@resend.dev>",
      to: [to],
      reply_to: email,
      subject: `Raqeebah — message from ${name}`,
      text: `From: ${name} <${email}>\n\n${message}\n`,
    }),
  }).catch(() => null);

  if (!response || !response.ok) {
    // Log the provider's reason; never return it — it can carry key or account detail.
    console.error("Resend rejected the message:", response ? await response.text() : "network error");
    return NextResponse.json(
      { error: "The message couldn't be sent. Try again, or email the address below." },
      { status: 502 },
    );
  }

  return NextResponse.json({ ok: true });
}
