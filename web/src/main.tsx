import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { Gate } from "./Gate"
import { Crash } from "@/components/Crash"
import "./index.css"

const root = document.getElementById("root")!
createRoot(root).render(
  <StrictMode>
    <Crash>
      <Gate name={root.dataset.name ?? ""} />
    </Crash>
  </StrictMode>,
)
