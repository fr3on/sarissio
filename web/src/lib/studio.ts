import { useCallback, useEffect, useState } from "react"
import { call } from "./api"

export type Service = { state: string; boot: boolean; since: string; restarts: string }
export type Settings = { seqs: number; context: number; cache: string; guess: number; split: string; spare: boolean; room: number; headroom: number; model: string; second: string; threshold: number; listen: string; timeout: number; keepalive: number; auth: boolean; https: boolean; share: number; tp: number }
export type Request = {
  ago: number
  messages: number
  context: number
  thoughts: number
  repeats: number
  first: number | null
  total: number
  ok: boolean
}
export type Active = { agent?: string; seconds: number; messages: number; context: number; writing: boolean; removed?: number }
export type Model = { file: string; bytes: number; note: string; from: string; vision: boolean; reasoning: boolean; task: string; base: string; path: string; modified: number; arch?: Arch | null }
/** As the model file records it; 0 where it does not say. */
export type Arch = { family: string; layers: number; width: number; heads: number; experts: number; used: number; context: number; attention_every: number; streams: number; draft_layers: number; drafter_layers: number; lookup_layer: number }
/** Why a Radiance model cannot be loaded on an NVIDIA server. */
export const AMD_ONLY = "Not supported on NVIDIA. This model is for Radiance, which runs on AMD cards only."

/** An NVIDIA server on which no engine has been set up or is answering. */
export const noEngine = (status: Status) => !!status.external && !!status.nvidia_only && status.services.engine.state !== "active"

export type Status = {
  gpu: { used: number; total: number; busy: number; temp: number; watts: number } | null
  cards?: number
  /** Each card with 8 GB or more; older servers do not send it. */
  gpus?: Card[]
  /** The graphics driver in use, with its version. */
  driver?: string | null
  nvidia_only?: boolean
  /** Why the model server keeps dying, when it does. */
  crash?: string | null
  /** Where SGLang is in starting, until it says it is ready. */
  boot?: { seconds: number; weights: boolean; compiling: boolean; built: number } | null
  host?: { cpu: number | null; used: number; total: number } | null
  engine: {
    running: number
    waiting: number
    vram?: Record<string, number>
    kv_tokens_used: number
    kv_tokens_total: number
    prefix_hit_rate: number
    decode_tps: number
    prefill_tps: number
    total_requests: number
    version: string
    uptime_s: number
  } | null
  gateway: { active: Active[]; recent: Request[]; decisions?: { running: number; total: number; ago: number | null }; watched?: { ago: number; command: string; score: number | null; secrets: boolean; flagged: boolean }[] } | null
  settings: Settings
  /** The model engine is run outside Sarissio, so it cannot be set from here. */
  external?: boolean
  /** SGLang is the engine: models are folders, and fewer settings apply. */
  sglang?: boolean
  /** SGLang: the longest request the loaded model takes, in tokens. */
  limit?: number | null
  models: Model[]
  /** Seconds the last load took, by "model|second model"; older servers do not send it. */
  loads?: Record<string, number>
  disk: { total: number; free: number } | null
  versions: { gateway: string }
  services: { engine: Service; gateway: Service }
  address: string
  password: boolean
}
export type Card = { vendor: "amd" | "nvidia"; name: string | null; used: number | null; total: number; busy: number | null; temp: number | null; watts: number | null; fan?: number | null }
/** `cpu` and `mem` are only in what this tab has watched: the server does not record them. */
export type Sample = { at: number; busy: number; speed: number; read: number; context: number; watts?: number | null; cpu?: number | null; mem?: number | null }

export const remote = <T,>(action: string, args: unknown = {}) => call<T>("studio", { action, args })

/** The server's state, asked again 2 s after each answer; keeps five minutes for the charts. */
export function useStatus() {
  const [status, setStatus] = useState<Status | null>(null)
  const [error, setError] = useState("")
  const [samples, setSamples] = useState<Sample[]>([])

  // The charts start from what the server recorded, not empty.
  useEffect(() => {
    remote<{ samples: Sample[] }>("history", { minutes: 5 }).then((r) => {
      if (!r.error) setSamples((live) => [...r.samples.map((s) => ({ ...s, at: s.at * 1000 })).filter((s) => !live.length || s.at < live[0].at), ...live])
    })
  }, [])

  const load = useCallback(async () => {
    const reply = await remote<Status>("status")
    setError(reply.error ?? "")
    if (reply.error) return
    setStatus(reply)
    const e = reply.engine
    const sample = {
      at: Date.now(),
      busy: reply.gpu?.busy ?? 0,
      watts: reply.gpus?.length ? reply.gpus.reduce((sum, c) => sum + (c.watts ?? 0), 0) : (reply.gpu?.watts ?? null),
      cpu: reply.host?.cpu ?? null,
      mem: reply.host?.used ?? null,
      speed: e?.running ? e.decode_tps : 0,
      read: e?.running ? e.prefill_tps : 0,
      context: e?.kv_tokens_total ? (100 * e.kv_tokens_used) / e.kv_tokens_total : 0,
    }
    setSamples((list) => [...list.filter((s) => sample.at - s.at < 300_000), sample])
  }, [])

  useEffect(() => {
    let timer: number
    let stopped = false
    const loop = async () => {
      await load()
      if (!stopped) timer = window.setTimeout(loop, 2000)
    }
    loop()
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  }, [load])

  return { status, error, samples, reload: load }
}
