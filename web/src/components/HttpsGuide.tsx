import { useState, type ReactNode } from "react"
import { Code } from "@/components/Code"
import { Seg } from "@/components/bits"

const FILE = "~/Downloads/sarissio-ca.pem"
const TRUST = {
  mac: `sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain ${FILE}`,
  linux: `# Fedora
sudo cp ${FILE} /etc/pki/ca-trust/source/anchors/
sudo update-ca-trust
# Ubuntu, Debian
sudo cp ${FILE} /usr/local/share/ca-certificates/sarissio-ca.crt
sudo update-ca-certificates`,
  windows: `certutil -user -addstore Root %USERPROFILE%\\Downloads\\sarissio-ca.pem`,
}
type System = keyof typeof TRUST

/** What each computer does once, so that it trusts this server's certificate. */
export function HttpsGuide() {
  const [system, setSystem] = useState<System>(/Win/.test(navigator.userAgent) ? "windows" : /Mac/.test(navigator.userAgent) ? "mac" : "linux")
  const step = (n: number, title: string, help: string, body?: ReactNode) => (
    <div className="flex gap-3">
      <span className="w-[20px] h-[20px] shrink-0 rounded-full grid place-items-center mono text-[10.5px] font-semibold" style={{ background: "var(--ink)", color: "var(--bg-canvas)" }}>{n}</span>
      <div className="flex-1 min-w-0">
        <div className="text-[13px] font-semibold">{title}</div>
        <div className="text-[12px]" style={{ color: "var(--ink-mut)" }}>{help}</div>
        {body && <div className="mt-2 flex flex-col items-start gap-2 [&>div]:self-stretch">{body}</div>}
      </div>
    </div>
  )
  return (
    <div className="px-4 py-4 b-t flex flex-col gap-4">
      {step(1, "Download the certificate", "Once on each computer that uses this server.", <a className="btn btn-sm btn-primary" href="/ca.pem" download="sarissio-ca.pem">Get certificate</a>)}
      {step(2, "Trust it", "Run this where you downloaded it.", <>
        <Seg value={system} onChange={setSystem} options={[["mac", "Mac"], ["linux", "Linux"], ["windows", "Windows"]]} />
        <div><Code text={TRUST[system]} /></div>
      </>)}
      {step(3, "Restart your browser", "The “Not Secure” warning goes away. Firefox keeps its own list: add the file in its certificate settings.")}
      {step(4, "Point your agents at it", "Claude Code and opencode need one more line in the terminal.", <div><Code text={"export NODE_EXTRA_CA_CERTS=$HOME/Downloads/sarissio-ca.pem"} /></div>)}
      <div className="text-[12px]" style={{ color: "var(--warn)" }}>Chat sync set up before HTTPS needs connecting again with the https:// address.</div>
    </div>
  )
}
