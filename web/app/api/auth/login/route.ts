import { NextRequest, NextResponse } from "next/server";

const encoder = new TextEncoder();
const toBase64Url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replace(/\+/g,"-").replace(/\//g,"_").replace(/=+$/,"");
const attempts = new Map<string,{count:number,reset:number}>();

export async function POST(request: NextRequest) {
  const expectedPassword = process.env.AEGIS_CONSOLE_PASSWORD;
  const secret = process.env.AEGIS_CONSOLE_SESSION_SECRET;
  if (!expectedPassword || !secret || secret.length < 32) {
    return NextResponse.json({error:"Console authentication is not configured."}, {status:503});
  }
  const clientIp = request.headers.get("x-forwarded-for")?.split(",")[0]?.trim() ?? "unknown";
  const now = Date.now();
  const current = attempts.get(clientIp);
  if (current && current.reset > now && current.count >= 10) {
    return NextResponse.json({error:"Too many sign-in attempts. Try again in 15 minutes."},{status:429});
  }
  if (current && current.reset <= now) attempts.delete(clientIp);
  let body: {password?:string};
  try { body = await request.json(); } catch { return NextResponse.json({error:"Invalid request."}, {status:400}); }
  if (typeof body.password !== "string" || body.password.length > 1024 || body.password !== expectedPassword) {
    const previous=attempts.get(clientIp);
    attempts.set(clientIp,{count:previous && previous.reset>now ? previous.count+1 : 1,reset:previous && previous.reset>now ? previous.reset : now+15*60*1000});
    return NextResponse.json({error:"Incorrect password."}, {status:401});
  }
  attempts.delete(clientIp);
  const payload = toBase64Url(encoder.encode(JSON.stringify({exp:Date.now()+8*60*60*1000})));
  const key = await crypto.subtle.importKey("raw", encoder.encode(secret), {name:"HMAC",hash:"SHA-256"}, false, ["sign"]);
  const sig = toBase64Url(new Uint8Array(await crypto.subtle.sign("HMAC",key,encoder.encode(payload))));
  const response = NextResponse.json({ok:true});
  response.cookies.set("aegis_console_session", payload+"."+sig, {
    httpOnly:true, secure:process.env.NODE_ENV==="production", sameSite:"strict",
    path:"/", maxAge:8*60*60,
  });
  return response;
}
