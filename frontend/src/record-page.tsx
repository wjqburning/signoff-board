import { createContext, useContext, useEffect, useRef, useState, type ComponentProps } from "react";
import type { BoardHost, ProjectOverview } from "./contract";
import type { PromptContext } from "./contracts/prompts";
import { useI18n } from "./i18n";
import { CloseIcon, PromptIcon, SidebarIcon } from "./icons";
import { AppPage } from "./page";
import { PromptLibrary, type PromptView } from "./prompt-library";

export interface RecordList {
  rows: { id: number; title: string }[];
  select: (id: number) => void;
}

interface Workspace {
  host: BoardHost;
  projects: ProjectOverview[];
  disabled: boolean;
  expanded: boolean;
  setExpanded: (expanded: boolean) => void;
  list?: RecordList;
}

export const RecordWorkspace = createContext<Workspace | null>(null);

function RecordPrompts({ workspace, context, close }: {
  workspace: Workspace; context: PromptContext; close: () => void;
}) {
  const { t } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
  const [view, setView] = useState<PromptView>({ kind: "list" });
  const [pending, setPending] = useState(false);
  useEffect(() => { dialog.current?.showModal(); }, []);
  return <dialog ref={dialog} className="record-prompts" aria-label={t("Use prompt")}
    onKeyDown={event => event.stopPropagation()} onClose={close}>
    <button type="button" className="icon-button" aria-label={t("Close")} onClick={() => dialog.current?.close()}>
      <CloseIcon />
    </button>
    <PromptLibrary picker tool={workspace.host.tool} openLink={workspace.host.openLink} projects={workspace.projects}
      context={context} view={view} setView={next => { setView(next); dialog.current?.scrollTo(0, 0); }}
      version={0} pending={pending} setPending={setPending} />
  </dialog>;
}

export function RecordPage({ record, list, actions, ...page }: ComponentProps<typeof AppPage> & {
  record?: PromptContext; list?: RecordList;
}) {
  const workspace = useContext(RecordWorkspace);
  const { t } = useI18n();
  const [prompts, setPrompts] = useState<string>();
  if (!workspace || !record) return <AppPage {...page} actions={actions} />;
  const id = record.task_id ?? record.defect_id ?? record.project_id;
  const key = JSON.stringify(record);
  const source = list ?? workspace.list;
  const split = source?.rows.some(row => row.id === id);
  const { disabled, expanded, setExpanded } = workspace;
  return <div className="record-workspace">
    <div className="record-layout" data-panel={split && !expanded}>
      {split && source && !expanded && <nav className="record-index" aria-label={t("Current list")}>
        {source.rows.map(row => <button type="button" key={row.id} disabled={disabled} aria-current={row.id === id}
          onClick={() => { if (row.id !== id) source.select(row.id); }}>
          <span className="card-id">#{row.id}</span>{row.id === id ? page.title : row.title}
        </button>)}
      </nav>}
      <AppPage {...page} actions={<>
        {split && <button type="button" className="record-toggle" onClick={() => setExpanded(!expanded)}>
          <SidebarIcon />{t(expanded ? "Show list" : "Full page")}
        </button>}
        <button type="button" className="record-use" aria-haspopup="dialog" disabled={disabled}
          onClick={() => setPrompts(key)}><PromptIcon />{t("Use prompt")}</button>
        {actions}
      </>} />
    </div>
    {prompts === key && <RecordPrompts key={key} workspace={workspace} context={record} close={() => setPrompts(undefined)} />}
  </div>;
}
