import { useState, type ReactNode } from "react";
import type { Overview } from "../bindings/Overview.ts";
import type { StateView } from "../bindings/StateView.ts";
import { fileName, hex, readable } from "../format.ts";
import { useText, type Text } from "../i18n/index.ts";
import { useLeaving } from "./buttons.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { byteCount, placeName, reason } from "./names.ts";
import { PageHeader } from "./PageHeader.tsx";
import { FileBanner } from "./Screen.tsx";
import { Timeline } from "./Timeline.tsx";
import { NoteBanner } from "./TitleBar.tsx";

function ending(text: Text, overview: Overview, last: StateView | null): { title: string; body: string } {
  const { t, number } = text;
  const { outcome, damage, segments } = overview;
  if (damage) {
    return {
      title: t("about.damaged", { count: segments.length }),
      body: t("about.damagedBody", { offset: number(damage.offset), reason: readable(damage.reason) }),
    };
  }
  switch (outcome?.kind) {
    case "trapped": {
      const access = outcome.trap === "memoryOutOfBounds" ? last?.access : null;
      const values = access && {
        bytes: byteCount(text, access.length),
        address: hex(access.start),
        end: hex(overview.memory),
      };
      return {
        title: last ? t("about.trapped", { place: placeName(text, last.frames[0]) }) : t("about.trappedOnly"),
        body: values
          ? t(access.write ? "about.trapWrite" : "about.trapRead", values)
          : t("about.trapBody", { reason: reason(text, overview, last) }),
      };
    }
    case "exited":
      return { title: t("about.exited", { code: String(outcome.code) }), body: t("about.body") };
    case "stopped":
      return { title: t("about.stopped"), body: t("about.body") };
    default:
      return { title: t("about.returned"), body: t("about.body") };
  }
}

const mostNames = 4;

/** Names from the recording. Of a long list the first ones, and a button that shows how many are missing. */
function Names({ all }: { all: readonly string[] }) {
  const { t } = useText();
  const [open, setOpen] = useState(false);
  // One more name takes no more room than the button.
  const short = !open && all.length > mostNames + 1;
  const shown = short ? all.slice(0, mostNames) : all;
  return (
    <>
      {shown.map((name, index) => (
        <span key={index} className="font-mono">
          {index > 0 && " "}
          {readable(name)}
        </span>
      ))}
      {short && (
        <>
          {" "}
          <button
            type="button"
            className="link"
            onClick={() => {
              setOpen(true);
            }}
          >
            {t("about.more", { count: all.length - mostNames })}
          </button>
        </>
      )}
    </>
  );
}

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function Facts({ last }: { last: StateView | null }) {
  const text = useText();
  const { t, number } = text;
  const overview = useDebuggerState((state) => state.overview);
  const { outcome, segments, end } = overview;
  const mono = (value: ReactNode) => <span className="font-mono">{value}</span>;
  return (
    <section>
      <h2 className="pb-1.5">{t("about.recording")}</h2>
      <dl className="facts">
        <Fact name={t("about.program")}>
          {mono(fileName(overview.name))}, {t(overview.symbols ? "about.withSymbols" : "about.withoutSymbols")}
        </Fact>
        <Fact name={t("about.ending")}>
          {!outcome ? (
            t("about.unknown")
          ) : outcome.kind === "stopped" ? (
            t("about.stopped")
          ) : (
            <>
              {outcome.kind === "trapped" && <b className="text-bad">{t("about.trap")}: </b>}
              {reason(text, overview, last)}
              {last?.frames[0] && `, ${placeName(text, last.frames[0])}`}
            </>
          )}
        </Fact>
        <Fact name={t("about.length")}>{mono(t("about.ticks", { ticks: end }))}</Fact>
        <Fact name={t("about.segments")}>
          {t("about.segmentsValue", { count: segments.length, ticks: segments[0] ? segments[0].end - segments[0].start : 0 })}
        </Fact>
        <Fact name={t("about.events")}>{mono(number(overview.events))}</Fact>
        <Fact name={t("about.memory")}>
          {t("about.memoryValue", {
            size: number(overview.memory / 2 ** 20, { maximumFractionDigits: 1 }),
            pages: Math.ceil(overview.memory / 4096),
          })}
        </Fact>
        <Fact name={t("about.file")}>
          {t("about.fileValue", {
            size: number(overview.fileSize / 1e6, { maximumSignificantDigits: 3 }),
            format: overview.format,
          })}
        </Fact>
      </dl>
    </section>
  );
}

function PrivateData() {
  const { t } = useText();
  const overview = useDebuggerState((state) => state.overview);
  const profile = useDebuggerState((state) => state.profile);
  const failed = useDebuggerState((state) => state.profileFailed);
  const opened = profile && [...new Set(profile.opened.map(({ path }) => path))];
  const names = (all: readonly string[], more: string | null, none: string) =>
    all.length === 0 ? (
      none
    ) : (
      <>
        <Names all={all} />
        {more && `, ${more}`}
      </>
    );
  return (
    <section>
      <h2>{t("about.private")}</h2>
      <p className="pt-1 pb-2.5 text-small">{t("about.privateBody")}</p>
      <dl className="facts">
        <Fact name={t("about.files")}>
          {opened ? names(opened, t("about.filesValue"), t("about.none")) : t(failed ? "about.filesFailed" : "about.filesWait")}
        </Fact>
        <Fact name={t("about.folders")}>{names(overview.directories, null, t("about.none"))}</Fact>
        <Fact name={t("about.command")}>
          <Names all={[overview.name.replace(/\.wasm$/, ""), ...overview.arguments]} />
        </Fact>
        <Fact name={t("about.environment")}>
          {names(overview.environment, t("about.environmentValue"), t("about.environmentNone"))}
        </Fact>
        <Fact name={t("about.input")}>{t("about.inputValue")}</Fact>
      </dl>
    </section>
  );
}

/** The first page: what this recording is, and what is in it. */
export function About() {
  const text = useText();
  const { t } = text;
  const debug = useDebugger();
  const overview = useDebuggerState((state) => state.overview);
  const moment = useDebuggerState((state) => state.ending);
  const ready = moment !== null || overview.damage !== null;
  const { title, body } = ending(text, overview, moment);
  const leaving = useLeaving<HTMLElement>();
  const go = (tick: number) => () => {
    debug.show("debug");
    debug.move(tick);
  };
  const trapped = overview.outcome?.kind === "trapped";
  return (
    <>
      <PageHeader />
      <main ref={leaving} className="pb-10">
        <FileBanner />
        <NoteBanner />
        <div className="min-h-[166px] pt-9 narrow:pt-6 px-(--side) pl-[150px] narrow:pl-(--side)">
          <p className="font-mono text-small wrap-anywhere text-quiet">{t("about.opened", { name: fileName(overview.name) })}</p>
          {/* The page has a heading from the beginning. Only the place of a crash follows. */}
          <h1 tabIndex={-1} className="mt-1.5 max-w-[900px] text-page font-bold wrap-anywhere">{title}</h1>
          {ready && <p className="mt-2 max-w-[720px] text-lead wrap-anywhere">{body}</p>}
          <div className="mt-[18px] flex flex-wrap gap-2">
            <button type="button" className="button button-main" onClick={go(overview.end)}>
              {t(trapped ? "about.toCrash" : overview.damage ? "about.toLast" : "about.toEnd")}
            </button>
            <button type="button" className="button" onClick={go(0)}>
              {t("about.toStart")}
            </button>
          </div>
        </div>
        <div className="mt-8">
          <Timeline still />
        </div>
        <div className="mt-7 grid grid-cols-2 gap-x-14 gap-y-8 px-(--side) pl-[150px] narrow:grid-cols-1 narrow:pl-(--side)">
          <Facts last={moment} />
          <PrivateData />
        </div>
      </main>
    </>
  );
}
