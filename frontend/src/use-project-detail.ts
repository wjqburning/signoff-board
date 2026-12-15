import { useEffect, useRef, useState } from "react";
import { errorMessage, type BoardHost, type ProjectSnapshot, type ProjectView } from "./contract";
import { useBoardRequest } from "./board-request";

export function useProjectDetail(host: BoardHost, setError: (message: string) => void, closeSelection: () => void) {
  const request = useBoardRequest(host);
  const projectView = useRef<ProjectView | undefined>(host.previousView?.projectView);
  const [currentProject, setCurrentProject] = useState(projectView.current);
  const [projectDetail, setProjectDetail] = useState<{ view: ProjectView; data: ProjectSnapshot } | null>(null);
  const projectTimer = useRef<number | undefined>(undefined);

  useEffect(() => () => window.clearTimeout(projectTimer.current), []);

  function leaveProject() {
    window.clearTimeout(projectTimer.current);
    request.invalidate();
    setProjectDetail(null);
  }

  function selectProject(view: ProjectView) {
    projectView.current = view;
    setCurrentProject(view);
  }

  function changeProjectView(view: ProjectView, delay = 0) {
    closeSelection();
    setError("");
    selectProject(view);
    request.invalidate(true);
    window.clearTimeout(projectTimer.current);
    projectTimer.current = window.setTimeout(() => {
      void loadProject(view).catch((cause: unknown) => setError(errorMessage(cause)));
    }, delay);
  }

  async function loadProject(view: ProjectView) {
    window.clearTimeout(projectTimer.current);
    try {
      await request.run(async commit => {
        const data = await host.tool("ui_project_snapshot", {
          project_id: view.id, filters: view.filters, before_task: view.tasks.at(-1), before_defect: view.defects.at(-1),
        });
        commit(() => setProjectDetail({ view, data }));
      });
    } catch (cause) {
      // Restore the filters and cursors that match the visible cards after a failed request.
      if (projectDetail && projectDetail.view.id === view.id) {
        selectProject(projectDetail.view);
      }
      throw cause;
    }
  }

  return {
    projectView, currentProject, projectDetail, selectProject, leaveProject,
    loadProject, changeProjectView, projectBusy: request.busy, projectEpoch: request.epoch,
  };
}
