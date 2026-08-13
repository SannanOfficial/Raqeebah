import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  typedRoutes: true,

  experimental: {
    // Without this, dev serves cached fetch results across HMR *even for
    // requests marked no-store*. On an audit tool that means editing a
    // component and seeing yesterday's events, which reads as a data bug
    // rather than a caching one.
    serverComponentsHmrCache: false,

    serverActions: {
      // Server Actions reject a request whose Origin does not match its Host.
      // Behind a reverse proxy the forwarded host differs, so every mutation
      // fails until the real origin is listed here.
      allowedOrigins: process.env.RQ_ALLOWED_ORIGINS?.split(",").filter(Boolean),
    },
  },

  async headers() {
    return [
      {
        // Ahead of the catch-all, and different from it: an event stream must
        // not be compressed or buffered on the way out. `no-store` would also
        // be wrong here — it is `no-cache` plus `no-transform` that keeps a
        // proxy from holding frames back until a buffer fills.
        source: "/api/stream",
        headers: [
          { key: "Cache-Control", value: "no-cache, no-transform" },
          { key: "X-Accel-Buffering", value: "no" },
        ],
      },
      {
        // Nothing here is cacheable by a shared cache: every response is
        // scoped to one session, and a stale verification result is worse
        // than none.
        source: "/:path*",
        headers: [{ key: "Cache-Control", value: "no-store" }],
      },
    ];
  },
};

export default nextConfig;
