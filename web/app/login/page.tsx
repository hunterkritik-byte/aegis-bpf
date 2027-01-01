"use client";

import { FormEvent, useState } from "react";

export default function LoginPage() {
  const [password,setPassword]=useState("");
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  async function submit(event:FormEvent) {
    event.preventDefault(); setBusy(true); setError("");
    try {
      const response=await fetch("/api/auth/login",{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify({password})});
      const body=await response.json();
      if(!response.ok) throw new Error(body.error ?? "Sign in failed");
      const params=new URLSearchParams(window.location.search);
      const next=params.get("next");
      window.location.assign(next && next.startsWith("/") && !next.startsWith("//") ? next : "/");
    } catch(cause) { setError(cause instanceof Error ? cause.message : "Sign in failed"); }
    finally { setBusy(false); }
  }
  return <main className="login-page"><form className="login-card" onSubmit={submit}>
    <div className="login-mark">◈ AEGIS / BPF</div><label>RESTRICTED TELEMETRY CONSOLE</label>
    <h1>Sign in</h1><p>Enter the console access password provided by your AEGIS administrator.</p>
    <input aria-label="Console password" type="password" autoComplete="current-password" value={password} onChange={e=>setPassword(e.target.value)} required maxLength={1024}/>
    {error && <div className="login-error" role="alert">{error}</div>}
    <button disabled={busy}>{busy ? "Checking…" : "Open console →"}</button>
    <small>Session expires after 8 hours.</small>
  </form></main>;
}
