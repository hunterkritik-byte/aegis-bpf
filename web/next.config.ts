import type { NextConfig } from "next";

const apiOrigin = process.env.AEGIS_API_ORIGIN ?? "http://127.0.0.1:8080";

const nextConfig: NextConfig = {
  poweredByHeader: false,
  reactStrictMode: true,
  async rewrites() {
    return [{ source: "/api/v1/:path*", destination: `${apiOrigin}/api/v1/:path*` }];
  },
};

export default nextConfig;
