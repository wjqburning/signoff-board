import { type TimelineDetail } from "./task-timeline";
import { type PlanControls } from "./cards";
import {
  type QueueKind, type ActivitySource, type DetailView, type OpenLink, type ReviewDraft, type Tool,
} from "./contract";

export type DetailPage = ActivitySource | "history";

export interface DetailProps {
  plan: PlanControls;
  today: string;
  tool: Tool;
  openLink: OpenLink;
  report: (message: string) => void;
  detail: TimelineDetail;
  transferEventId?: number;
  view: DetailView;
  paging: DetailPage | null;
  onViewChanged: (change: Partial<DetailView>) => void;
  onLoadPage: (kind: DetailPage) => void;
  reviewDraft?: ReviewDraft;
  saveReviewDraft: (draft: ReviewDraft) => void;
  queueKind?: QueueKind;
  back: { label: string; onClick: () => void };
  onEdit: () => void;
  onAddSubtask: () => void;
  editorHasDraft: boolean;
  onOpenTask: (id: number) => void;
  onOpenWatch?: (id: number) => void;
  onOpenDefect: (id: number) => void;
  actionPending: boolean;
  onActionPendingChange: (pending: boolean) => void;
  onTaskLeftList: (id: number) => Promise<void>;
  onTaskChanged: (resolved?: QueueKind) => Promise<void>;
}
