import type { Action } from "../bindings/Action.ts";
import type { InternalsView } from "../bindings/InternalsView.ts";
import type { JumpRequest } from "../bindings/JumpRequest.ts";
import type { JumpView } from "../bindings/JumpView.ts";
import type { MemoryView } from "../bindings/MemoryView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { ProfileView } from "../bindings/ProfileView.ts";
import type { Progress } from "../bindings/Progress.ts";
import type { SourceView } from "../bindings/SourceView.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import type { z } from "zod";
import { request } from "./client.ts";
import * as shapes from "./shapes.ts";

const mostKept = 3000;

/** The questions to the server. A recording never changes, so answers are kept. */
export class Reader {
  private readonly kept = new Map<string, unknown>();

  constructor(private readonly token: string) {}

  private async cached<T>(path: string, shape: z.ZodType<T>, signal?: AbortSignal): Promise<T> {
    if (this.kept.has(path)) return this.kept.get(path) as T;
    const answer = await request(this.token, path, shape, { signal });
    const oldest = this.kept.keys().next();
    if (this.kept.size >= mostKept && !oldest.done) this.kept.delete(oldest.value);
    this.kept.set(path, answer);
    return answer;
  }

  overview(signal?: AbortSignal): Promise<Overview> {
    return request(this.token, "recording", shapes.overviewShape, { signal });
  }

  profile(end: number, parts: number, signal?: AbortSignal): Promise<ProfileView> {
    return this.cached(`profile?start=0&end=${String(end)}&parts=${String(parts)}`, shapes.profileShape, signal);
  }

  source(file: number, signal?: AbortSignal): Promise<SourceView> {
    return this.cached(`source/${String(file)}`, shapes.sourceShape, signal);
  }

  state(tick: number, signal?: AbortSignal): Promise<StateView> {
    return this.cached(`state?tick=${String(tick)}`, shapes.stateShape, signal);
  }

  variables(tick: number, frame: number, signal?: AbortSignal): Promise<VariableView[]> {
    return this.cached(`variables?tick=${String(tick)}&frame=${String(frame)}`, shapes.variablesShape, signal);
  }

  internals(tick: number, frame: number, signal?: AbortSignal): Promise<InternalsView> {
    const path = `internals?tick=${String(tick)}&frame=${String(frame)}`;
    return request(this.token, path, shapes.internalsShape, { signal });
  }

  memory(tick: number, start: number, length: number, signal?: AbortSignal): Promise<MemoryView> {
    const range = `start=${String(start)}&length=${String(length)}`;
    return this.cached(`memory?tick=${String(tick)}&${range}`, shapes.memoryShape, signal);
  }

  jump(id: string, tick: number, action: Action, signal: AbortSignal): Promise<JumpView> {
    const body: JumpRequest = { id, tick, action };
    return request(this.token, "jump", shapes.jumpShape, { signal, body });
  }

  progress(id: string, signal: AbortSignal): Promise<Progress> {
    return request(this.token, `progress/${id}`, shapes.progressShape, { signal });
  }
}
