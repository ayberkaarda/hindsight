import type { ReactNode } from "react";
import type { RequestError } from "../api/client.ts";
import { useText } from "../i18n/index.ts";
import { failure } from "./names.ts";
import { PageHeader } from "./PageHeader.tsx";

const record = "hindsight record --output wordcount.hsr --dir texts wordcount.wasm vol1.txt";

function Command({ children }: { children: string }) {
  return (
    // Long commands scroll, so the keyboard needs a way in.
    <pre className="command font-mono" tabIndex={0}>
      {children}
    </pre>
  );
}

function Statement({ title, body, tag, children }: { title: string; body: string; tag?: string; children?: ReactNode }) {
  return (
    <>
      <PageHeader />
      <main className="px-(--side) pt-[74px] pb-10 pl-[150px] narrow:pl-(--side)">
        {tag && <p className="mb-2.5 inline-block bg-bad-ground px-[9px] py-[3px] text-small font-bold">{tag}</p>}
        <h1 className="max-w-[900px] text-page font-bold">{title}</h1>
        <p className="mt-2 max-w-[720px] text-lead wrap-anywhere">{body}</p>
        {children && <section className="mt-8 max-w-[760px]">{children}</section>}
      </main>
    </>
  );
}

export function Empty() {
  const { t } = useText();
  return (
    <Statement title={t("empty.title")} body={t("empty.body")}>
      <h2 className="pb-2">{t("empty.record")}</h2>
      <Command>{record}</Command>
      <p className="mt-2 text-small text-quiet">{t("empty.recordNote")}</p>
      <h2 className="pt-[26px] pb-2">{t("empty.open")}</h2>
      <Command>hindsight serve wordcount.hsr</Command>
      <p className="mt-2 text-small text-quiet">{t("empty.openNote")}</p>
    </Statement>
  );
}

/** The file cannot be shown at all. */
export function Failure({ error }: { error: RequestError }) {
  const { code, details } = error;
  const text = useText();
  const { t } = text;
  if (code !== "format_version" && code !== "engine_version") {
    return <Statement tag={t("failure.tag")} title={t("failure.title")} body={failure(text, error)} />;
  }
  const { found = "?", supported = "?" } = details;
  const title = Number(found) > Number(supported) ? "failure.newer" : "failure.older";
  return (
    <Statement tag={t("failure.tag")} title={t(title)} body={t("failure.unchanged")}>
      <h2 className="pb-1.5">{t(code === "format_version" ? "failure.format" : "failure.engine")}</h2>
      <dl className="facts">
        <div>
          <dt>{t("failure.found")}</dt>
          <dd className="font-mono">{t("failure.version", { version: found })}</dd>
        </div>
        <div>
          <dt>{t("failure.supported")}</dt>
          <dd className="font-mono">{t("failure.version", { version: supported })}</dd>
        </div>
      </dl>
      <h2 className="pt-7 pb-2">{t("failure.next")}</h2>
      <p className="pb-2.5 leading-[22px]">{t("failure.advice")}</p>
      <Command>{record}</Command>
    </Statement>
  );
}

export function Loading() {
  const { t } = useText();
  return (
    <>
      <PageHeader />
      <main className="pt-[74px]" aria-busy="true">
        <div className="px-(--side) pl-[150px] narrow:pl-(--side)" role="status">
          <h1 className="max-w-[900px] text-page font-bold">{t("loading.title")}</h1>
          <p className="mt-2 max-w-[720px] text-lead">{t("loading.body")}</p>
        </div>
        <div className="timed mt-[34px]" aria-hidden="true">
          <div className="label justify-start! pt-[3px] whitespace-normal!">
            <b className="text-ink">{t("loading.segments")}</b>
            <span className="mt-[3px] narrow:hidden">{t("loading.hint")}</span>
          </div>
          <div className="plot h-20 border-t-2 border-bone">
            <div className="hatched h-[60px] border border-t-0 border-rule" />
          </div>
        </div>
      </main>
    </>
  );
}
