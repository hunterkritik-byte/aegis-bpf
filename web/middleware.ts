import { NextRequest, NextResponse } from "next/server";

const COOKIE = "aegis_console_session";
const encoder = new TextEncoder();
const toBase64Url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replace(/\+/g,"-").replace(/\//g,"_").replace(/=+$/,"");

async function signature(value: string, secret: string) {
  const key = await crypto.subtle.importKey("raw", encoder.encode(secret), {name:"HMAC",hash:"SHA-256"}, false, ["sign"]);
  return toBase64Url(new Uint8Array(await crypto.subtle.sign("HMAC", key, encoder.encode(value))));
}

export async function middleware(request: NextRequest) {
  const path = request.nextUrl.pathname;
  if (path === "/login" || path.startsWith("/api/auth/")) return NextResponse.next();
  const secret = process.env.AEGIS_CONSOLE_SESSION_SECRET;
  if (!secret || secret.length < 32) {
    return new NextResponse("Console authentication is not configured. Set AEGIS_CONSOLE_SESSION_SECRET.", {status:503});
  }
  const token = request.cookies.get(COOKIE)?.value ?? "";
  const [payload, supplied] = token.split(".");
  let valid = false;
  if (payload && supplied) {
    try {
      const expected = await signature(payload, secret);
      const decoded = JSON.parse(atob(payload.replace(/-/g,"+").replace(/_/g,"/"))) as {exp:number};
      valid = expected === supplied && Number.isFinite(decoded.exp) && decoded.exp > Date.now();
    } catch { valid = false; }
  }
  if (valid) return NextResponse.next();
  if (path.startsWith("/api/")) return NextResponse.json({error:"authentication_required"}, {status:401});
  const login = new URL("/login", request.url);
  login.searchParams.set("next", path);
  return NextResponse.redirect(login);
}

export const config = { matcher: ["/((?!_next/static|_next/image|favicon.ico).*)"] };
