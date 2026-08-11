import type { Metadata } from "next";
import { Anybody, Archivo, Spline_Sans_Mono } from "next/font/google";

import "./globals.css";

// Anybody and Archivo come from the same foundry and are drawn to sit together;
// Anybody's `wdth` axis is what makes the headline kinetic. Spline Sans Mono
// carries the console — commands, sequence numbers and chain hashes.
const anybody = Anybody({
  variable: "--font-anybody",
  subsets: ["latin"],
  weight: "variable",
  axes: ["wdth"],
  display: "swap",
});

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

const TITLE = "Raqeebah — every line, kept complete and provably unchanged";
const DESCRIPTION =
  "Self-hosted log monitoring in Rust. Every line your services write is hash-chained on arrival, checkpointed and searchable, in one register you run yourself.";

export const metadata: Metadata = {
  metadataBase: new URL("https://raqeebah.syedsannan.com"),
  title: TITLE,
  description: DESCRIPTION,
  applicationName: "Raqeebah",
  authors: [{ name: "Syed Muhammad Sannan" }],
  openGraph: {
    title: TITLE,
    description: DESCRIPTION,
    url: "https://raqeebah.syedsannan.com",
    siteName: "Raqeebah",
    type: "website",
  },
  twitter: { card: "summary_large_image", title: TITLE, description: DESCRIPTION },
};

/**
 * Restores a saved theme before the first paint. This has to be an inline
 * script in <head> — deferring it into a component is exactly what produces the
 * flash of the wrong theme on load.
 */
const THEME_SCRIPT = `try{var t=localStorage.getItem("theme");if(t==="dark"||t==="light")document.documentElement.setAttribute("data-theme",t)}catch(e){}`;

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html
      lang="en"
      suppressHydrationWarning
      className={`${anybody.variable} ${archivo.variable} ${splineMono.variable} h-full antialiased`}
    >
      <head>
        <script dangerouslySetInnerHTML={{ __html: THEME_SCRIPT }} />
      </head>
      <body className="min-h-full">{children}</body>
    </html>
  );
}
