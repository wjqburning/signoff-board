import { useEffect, useRef, useState, type PointerEvent, type MouseEvent } from "react";
import { lanes, type PlanningAction, type Status, type TaskSummary } from "./contract";

export type DropTarget = { target: Status; before: number | null; atGroupEnd: boolean };
type Drag = {
  id: number; task: TaskSummary; board: HTMLElement; card: HTMLElement;
  x: number; y: number; moved: boolean;
};

function destination({ board, task, x, y }: Drag): DropTarget | null {
  const lane = document.elementFromPoint(x, y)?.closest<HTMLElement>(".lane");
  if (!lane || !board.contains(lane)) return null;
  const target = lanes.find(([status]) => status === lane.dataset.status)?.[0];
  if (!target) return null;
  const cards = Array.from(lane.querySelectorAll<HTMLElement>("[data-task-id]"));
  const grid = cards.length > 1 && cards[0].offsetTop === cards[1].offsetTop;
  const index = cards.findIndex(card => {
    const bounds = card.getBoundingClientRect();
    if (grid && bounds.top <= y && y <= bounds.bottom) return x < bounds.left + bounds.width / 2;
    return y < bounds.top + bounds.height / 2;
  });
  const anchor = cards[index];
  // The marker sits on the next group, but ordering is scoped to the source priority.
  const atGroupEnd = target === "ready" && index > 0 &&
    cards[index - 1].dataset.priority === task.priority && anchor.dataset.priority !== task.priority;
  return { target, before: anchor ? Number(anchor.dataset.taskId) : null, atGroupEnd };
}

// WKWebView can start a native drag without delivering either drop or dragend.
// Capture the pointer on the card so ordinary clicks and keyboard activation still work.
export function useBoardDrag(findTask: (id: number) => TaskSummary | undefined,
  move: (action: Extract<PlanningAction, { kind: "move" }>) => void) {
  const dragging = useRef<Drag | null>(null);
  const suppressClick = useRef(false);
  const frame = useRef(0);
  const [drop, setDrop] = useState<DropTarget | null>(null);

  function reset() {
    cancelAnimationFrame(frame.current);
    dragging.current?.card.removeAttribute("data-dragging");
    dragging.current = null;
    setDrop(null);
  }

  useEffect(() => {
    function cancel() {
      if (dragging.current) reset();
    }
    function escape(event: KeyboardEvent) {
      if (event.key === "Escape") cancel();
    }
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", escape);
      cancelAnimationFrame(frame.current);
      dragging.current = null;
    };
  }, []);

  function update() {
    const drag = dragging.current;
    if (!drag?.moved) return;
    const next = destination(drag);
    setDrop(old => old?.target === next?.target && old?.before === next?.before ? old : next);
    const delta = drag.y < 36 ? -10 : drag.y > window.innerHeight - 36 ? 10 : 0;
    if (delta) {
      const top = window.scrollY;
      window.scrollBy(0, delta);
      if (top !== window.scrollY) frame.current = requestAnimationFrame(update);
    }
  }

  return { drop, dragging, handlers: {
    onPointerDown(event: PointerEvent<HTMLElement>) {
      if (!event.isPrimary || event.button !== 0 || !(event.target instanceof Element)) return;
      suppressClick.current = false;
      const card = event.target.closest<HTMLElement>("[data-movable]");
      if (!card || event.pointerType === "touch") return;
      const task = findTask(Number(card.dataset.taskId));
      if (!task) return;
      card.setPointerCapture(event.pointerId);
      dragging.current = { task, card, board: event.currentTarget, id: event.pointerId,
        x: event.clientX, y: event.clientY, moved: false };
    },
    onPointerMove(event: PointerEvent<HTMLElement>) {
      const drag = dragging.current;
      if (!drag || drag.id !== event.pointerId) return;
      if (!drag.moved && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5) return;
      if (!drag.moved) {
        drag.moved = true;
        suppressClick.current = true;
        drag.card.dataset.dragging = "true";
      }
      drag.x = event.clientX;
      drag.y = event.clientY;
      cancelAnimationFrame(frame.current);
      frame.current = requestAnimationFrame(update);
    },
    onPointerUp(event: PointerEvent<HTMLElement>) {
      const drag = dragging.current;
      if (!drag || drag.id !== event.pointerId) return;
      reset();
      if (!drag.moved) return;
      const next = destination({ ...drag, x: event.clientX, y: event.clientY });
      if (!next || next.before === drag.task.id) return;
      move({ kind: "move", task_id: drag.task.id, expected_revision: drag.task.edit_revision,
        target: next.target, before_id: next.atGroupEnd ? null : next.before });
    },
    onLostPointerCapture(event: PointerEvent<HTMLElement>) {
      if (dragging.current?.id === event.pointerId) reset();
    },
    onClickCapture(event: MouseEvent<HTMLElement>) {
      if (suppressClick.current && event.detail > 0) {
        event.preventDefault();
        event.stopPropagation();
      }
    },
  } };
}
