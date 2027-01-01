import { NextRequest, NextResponse } from "next/server";

export const dynamic = "force-dynamic";

async function proxy(request: NextRequest, context: {params:Promise<{path:string[]}>}) {
  const origin = process.env.AEGIS_API_ORIGIN;
  const token = process.env.AEGIS_READ_TOKEN;
  if (!origin || !token) return NextResponse.json({error:"API proxy is not configured."},{status:503});
  const {path} = await context.params;
  const target = new URL("/api/v1/"+path.map(encodeURIComponent).join("/"), origin);
  target.search = request.nextUrl.search;
  try {
    const upstream = await fetch(target, {method:"GET",headers:{Authorization:"Bearer "+token,Accept:"application/json"},cache:"no-store",signal:AbortSignal.timeout(10_000)});
    return new NextResponse(await upstream.text(), {status:upstream.status,headers:{"content-type":upstream.headers.get("content-type") ?? "application/json","cache-control":"no-store"}});
  } catch {
    return NextResponse.json({error:"The AEGIS API is unavailable."},{status:502});
  }
}

export const GET = proxy;
