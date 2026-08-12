import type { Metadata } from "next";
import { cookies } from "next/headers";
import { Archivo, JetBrains_Mono, Spline_Sans_Mono } from "next/font/google";

import { THEME_COOKIE, isTheme } from "@/lib/theme";
import "./globals.css";

// The website's third face, Anybody, is deliberately absent. It exists there
// only to drive a `wdth`-axis headline, and a headline is not something a
// console has. Archivo carries the interface; Spline Sans Mono carries every
// machine-generated value, which is what makes this read as the same product.
const archivo = Archivo({
  variable: "--font-archivo",
  subsets: ["latin"],
  weight: "variable",
  display: "swap",
});

const splineMono = Spline_Sans_Mono({
  variable: "--font-spline-mono",
  subsets: ["latin"],
  weight: "variable",
  display: "swap",
});

// A third face, for the terminal views only (OFL 1.1). Spline Sans Mono is a
// table face — it is tuned to sit quietly beside sans-serif columns. The
// terminal is the one surface where the reader is scanning raw output for a
// long stretch, and telling l from 1 and O from 0 in a stack trace is the
// whole job there. Nothing outside `.rq-terminal` uses it.
const jetbrainsMono = JetBrains_Mono({
  variable: "--font-jetbrains-mono",
  subsets: ["latin"],
  weight: "variable",
  display: "swap",
});

export const metadata: Metadata = {
  title: {
    default: "Raqeebah",
    template: "%s · Raqeebah",
  },
  description:
    "The register for your services' logs, job runs and administrative history — hash-chained on arrival and verifiable on demand.",
  robots: { index: false, follow: false },
};

/**
 * The saved theme is read here, on the server, and rendered straight into the
 * HTML.
 *
 * The more familiar approach — an inline script in <head> that sets
 * `data-theme` before first paint — does not work in this stack: React
 * reconciles the <html> element's attributes during hydration and removes the
 * one the script added, so a reader who chose light silently gets the system
 * scheme back. Rendering the attribute server-side means React owns it, which
 * is flash-free and cannot be undone by hydration.
 *
 * With no cookie set, no attribute is rendered and the CSS falls through to
 * `prefers-color-scheme`, which is the right default.
 */
export default async function RootLayout({ children }: LayoutProps<"/">) {
  const theme = (await cookies()).get(THEME_COOKIE)?.value;

  return (
    <html
      lang="en"
      data-theme={isTheme(theme) ? theme : undefined}
      className={`${archivo.variable} ${splineMono.variable} ${jetbrainsMono.variable} h-full antialiased`}
    >
      <body className="min-h-full bg-paper text-ink">{children}</body>
    </html>
  );
}
