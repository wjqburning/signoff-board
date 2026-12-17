import type { useI18n } from "./i18n";

type Translate = ReturnType<typeof useI18n>["t"];

// Keep the renderer's cells, links and event handlers. Only the order and
// visibility of existing rows change, independently for each table.
export function enhanceTables(root: HTMLElement, locale: string, t: Translate) {
  const collator = new Intl.Collator(locale, { numeric: true, sensitivity: "base" });
  for (const table of root.querySelectorAll("table")) {
    const headers = Array.from(table.tHead?.rows[0]?.cells ?? []);
    const body = table.tBodies[0];
    if (!headers.length || !body?.rows.length) continue;

    const rows = Array.from(body.rows, row => {
      const cells = Array.from(row.cells, cell => cell.textContent.trim());
      return { row, cells, search: cells.join(" ").toLocaleLowerCase(locale) };
    });
    const panel = document.createElement("div");
    panel.className = "md-table";
    const tools = document.createElement("div");
    tools.className = "md-table-tools";
    const filter = document.createElement("input");
    filter.type = "search";
    filter.placeholder = t("Filter table");
    filter.setAttribute("aria-label", filter.placeholder);
    const count = document.createElement("output");
    count.setAttribute("aria-live", "polite");
    const reset = document.createElement("button");
    reset.type = "button";
    reset.className = "compact-button";
    reset.textContent = t("Reset table");
    tools.append(filter, count, reset);
    table.replaceWith(panel);
    panel.append(tools, table);

    let column = -1;
    let ascending = true;
    function updateFilter() {
      const query = filter.value.trim().toLocaleLowerCase(locale);
      let visible = 0;
      for (const item of rows) {
        item.row.hidden = !item.search.includes(query);
        if (!item.row.hidden) visible++;
      }
      count.textContent = t("{shown} of {total} rows", { shown: visible, total: rows.length });
      reset.disabled = column === -1 && !filter.value;
    }

    function sort(index: number, ascendingOrder = true) {
      column = index;
      ascending = ascendingOrder;
      for (const cell of headers) cell.removeAttribute("aria-sort");
      const ordered = rows.slice();
      if (column >= 0) {
        headers[column].setAttribute("aria-sort", ascending ? "ascending" : "descending");
        const numeric = rows.every(({ cells }) => !cells[column] || Number.isFinite(Number(cells[column])));
        ordered.sort((a, b) => {
          const left = a.cells[column] ?? "";
          const right = b.cells[column] ?? "";
          if (!left || !right) return Number(!left) - Number(!right);
          return (ascending ? 1 : -1) * (numeric ? Number(left) - Number(right) : collator.compare(left, right));
        });
      }
      const fragment = document.createDocumentFragment();
      for (const item of ordered) fragment.append(item.row);
      body.append(fragment);
      updateFilter();
    }
    for (const cell of headers) {
      const sortButton = document.createElement("button");
      sortButton.type = "button";
      sortButton.className = "md-sort";
      sortButton.title = t("Sort by {column}", { column: cell.textContent.trim() || cell.cellIndex + 1 });
      sortButton.setAttribute("aria-label", sortButton.title);
      sortButton.onclick = () => {
        if (column !== cell.cellIndex) sort(cell.cellIndex);
        else if (ascending) sort(column, false);
        else sort(-1);
      };
      // Header links and footnote controls must stay independently operable.
      if (!cell.querySelector("a, button, input")) sortButton.append(...cell.childNodes);
      cell.append(sortButton);
    }
    // A preview may be inside an editor. Filtering must not autosave or submit it.
    filter.oninput = event => { event.stopPropagation(); updateFilter(); };
    filter.onkeydown = event => { if (event.key === "Enter") event.preventDefault(); };
    reset.onclick = () => { filter.value = ""; sort(-1); filter.focus(); };
    updateFilter();
  }
}
